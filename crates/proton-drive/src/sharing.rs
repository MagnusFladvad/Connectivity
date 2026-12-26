//! Sharing with people and by link, and what others share with this account.
//!
//! The flows follow Proton's Drive SDK, `internal/sharing/sharingManagement.ts`
//! and `sharingAccess.ts`.

use proton_api::{
    ApiError, CreateShare, InvitationEmail, InvitationKind, LinkId, LinkType,
    NewExternalInvitation, NewInvitation, PublicLinkSettings, Role, ShareId, SharedWithMe,
};
use proton_crypto::{LINK_PASSWORD_LENGTH, PrivateKey, SessionKey, Verification};

use crate::drive::{self, Drive};
use crate::{DriveError, Listing};

/// Proton's code for an item that is shared already.
const ALREADY_SHARED: i64 = 2500;
/// The state of an outside invitation once the person has a Proton account.
const HAS_ACCOUNT_NOW: u8 = 2;
/// Flag of a public link: its address has a random password.
const RANDOM_PASSWORD: u8 = 2;
/// Flag of a public link: the owner also chose a password.
const CHOSEN_PASSWORD: u8 = 1;

/// How far someone's access has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// They accepted and can open the item.
    Member,
    /// They were invited and haven't accepted. Proton doesn't tell the owner if
    /// they declined.
    Invited,
    /// They were invited but have no Proton account yet.
    NeedsAccount,
    /// They made a Proton account after the invitation, so it can be completed
    /// now ([`Drive::complete_invitation`]).
    HasAccountNow,
}

/// Someone an item is shared with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// The membership or invitation.
    pub id: String,
    /// Their address.
    pub email: String,
    /// What they may do.
    pub role: Role,
    /// How far their access has come.
    pub access: Access,
    /// Who invited them.
    pub invited_by: String,
}

impl Person {
    fn invitation(&self) -> Option<InvitationKind> {
        match self.access {
            Access::Member => None,
            Access::Invited => Some(InvitationKind::Proton),
            Access::NeedsAccount | Access::HasAccountNow => Some(InvitationKind::External),
        }
    }
}

/// What the email of an invitation says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Letter<'a> {
    /// A message from the inviter.
    pub message: Option<&'a str>,
    /// Whether it has the item's name.
    pub names_item: bool,
}

/// A public link, ready to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedLink {
    /// The whole address, with the random password that opens it.
    pub url: String,
    /// What visitors may do.
    pub role: Role,
    /// The password the owner chose, which visitors must type.
    pub password: Option<String>,
    /// When it stops working (Unix time).
    pub expires: Option<i64>,
    /// How often it was opened.
    pub opened: u64,
}

/// What a public link should be like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSettings {
    /// What visitors may do: [`Role::Viewer`] or [`Role::Editor`].
    pub role: Role,
    /// A password visitors must type, if any.
    pub password: Option<String>,
    /// When it stops working (Unix time), if ever.
    pub expires: Option<i64>,
}

/// Who an item is shared with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sharing {
    /// People, those with access first.
    pub people: Vec<Person>,
    /// The public link, if there is one.
    pub link: Option<SharedLink>,
}

/// An invitation to this account.
#[derive(Clone, Debug)]
pub struct ReceivedInvitation {
    /// Its ID.
    pub id: String,
    /// The item's name.
    pub name: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// Who invited.
    pub invited_by: String,
    /// Whether the invitation's signature proves that.
    pub verification: Verification,
    /// What this account may do once it accepts.
    pub role: Role,
    /// When it was sent (Unix time).
    pub sent: i64,
}

/// Someone's public link that this account saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedLink {
    /// Names it, for [`Drive::remove_saved_link`].
    pub token: String,
    /// The item's name.
    pub name: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// The whole address.
    pub url: String,
    /// The password to type, if its owner chose one.
    pub password: Option<String>,
    /// When it was saved (Unix time).
    pub saved: i64,
}

/// A link's password as the address has it, and what comes after it.
fn split_password(whole: &str, flags: u8) -> (&str, Option<&str>) {
    // Links from before random passwords have only one the owner chose.
    if flags & RANDOM_PASSWORD == 0 {
        return if flags & CHOSEN_PASSWORD == 0 {
            (whole, None)
        } else {
            ("", Some(whole))
        };
    }
    let (random, chosen) = whole
        .split_at_checked(LINK_PASSWORD_LENGTH)
        .unwrap_or((whole, ""));
    (random, Some(chosen).filter(|chosen| !chosen.is_empty()))
}

fn link_address(public_url: &str, random_password: &str) -> String {
    if random_password.is_empty() {
        public_url.to_owned()
    } else {
        format!("{public_url}#{random_password}")
    }
}

impl Drive {
    /// The item's share, if it is shared. Asks Proton, as others may have
    /// changed it.
    async fn share_of(&self, item: &LinkId) -> Result<Option<ShareId>, DriveError> {
        // Loads its keys too, which everything here needs.
        let listing = self.load_nodes(std::slice::from_ref(item)).await?;
        if let Some((_, error)) = listing.undecryptable.into_iter().next() {
            return Err(error);
        }
        let details = listing
            .details
            .into_iter()
            .next()
            .ok_or_else(|| DriveError::NotFound(item.clone()))?;
        Ok(details.sharing.map(|sharing| sharing.share_id))
    }

    /// Opens the session key that everyone the item is shared with gets.
    async fn share_session(
        &self,
        item: &LinkId,
        share: &ShareId,
    ) -> Result<SessionKey, DriveError> {
        let passphrase = self.api().share(share).await?.passphrase;
        let mut keys: Vec<PrivateKey> = vec![self.link_keys(item).await?.keys.key.clone()];
        // Old shares are encrypted to the owner's address only.
        if let Some(address) = self.book().own_address(&self.signer().email) {
            keys.extend(address.keys.iter().cloned());
        }
        drive::blocking(move || Ok(proton_crypto::share_session_key(&passphrase, &keys)?)).await
    }

    /// The item's share and its session key; starts sharing it if it isn't.
    async fn ensure_shared(&self, item: &LinkId) -> Result<(ShareId, SessionKey), DriveError> {
        if let Some(share) = self.share_of(item).await? {
            let session = self.share_session(item, &share).await?;
            return Ok((share, session));
        }
        let keys = self.link_keys(item).await?;
        let parent = keys.parent.clone().ok_or(DriveError::IsRoot)?;
        let parent_key = self.link_keys(&parent).await?.keys.key.clone();
        let signer = self.signer().key.clone();
        let new = drive::blocking(move || {
            let name = proton_crypto::name_session_key(&keys.encrypted_name, &parent_key)?;
            let passphrase = &keys.keys.passphrase_session_key;
            let node_key = &keys.keys.key;
            Ok(proton_crypto::generate_share(
                node_key, passphrase, &name, &signer,
            )?)
        })
        .await?;
        let request = CreateShare {
            root_link_id: item.clone(),
            address_id: self.signer().id.clone(),
            name: "New Share".to_owned(),
            share_key: new.armored_key,
            share_passphrase: new.armored_passphrase,
            share_passphrase_signature: new.armored_passphrase_signature,
            passphrase_key_packet: new.passphrase_key_packet,
            name_key_packet: new.name_key_packet,
        };
        match self.api().create_share(self.volume_id(), &request).await {
            Ok(share) => Ok((share, new.session_key)),
            // Shared from another device in the meantime: use that share.
            Err(ApiError::Api { code, .. }) if code == ALREADY_SHARED => {
                let share = self
                    .share_of(item)
                    .await?
                    .ok_or_else(|| DriveError::NotFound(item.clone()))?;
                let session = self.share_session(item, &share).await?;
                Ok((share, session))
            }
            Err(error) => Err(error.into()),
        }
    }

    async fn people(&self, share: &ShareId) -> Result<Vec<Person>, DriveError> {
        let members = self.api().members(share).await?;
        let invited = self.api().invitations(share).await?;
        let outside = self.api().external_invitations(share).await?;
        let members = members.into_iter().map(|member| Person {
            id: member.member_id,
            email: member.email,
            role: member.permissions,
            access: Access::Member,
            invited_by: member.inviter_email,
        });
        let invited = invited.into_iter().map(|invitation| Person {
            id: invitation.invitation_id,
            email: invitation.invitee_email,
            role: invitation.permissions,
            access: Access::Invited,
            invited_by: invitation.inviter_email,
        });
        let outside = outside.into_iter().map(|invitation| Person {
            id: invitation.external_invitation_id,
            email: invitation.invitee_email,
            role: invitation.permissions,
            access: if invitation.state == HAS_ACCOUNT_NOW {
                Access::HasAccountNow
            } else {
                Access::NeedsAccount
            },
            invited_by: invitation.inviter_email,
        });
        Ok(members.chain(invited).chain(outside).collect())
    }

    /// The share's link as shown, its ID, and its random password.
    async fn link_of(
        &self,
        share: &ShareId,
    ) -> Result<Option<(String, String, SharedLink)>, DriveError> {
        let Some(link) = self.api().public_link(share).await? else {
            return Ok(None);
        };
        let keys = self
            .book()
            .own_address(&link.creator_email)
            .ok_or(DriveError::NoSigningKey)?
            .keys
            .clone();
        drive::blocking(move || {
            let whole = proton_crypto::decrypt_link_password(&link.password, &keys)?;
            let whole = String::from_utf8_lossy(whole.as_bytes()).into_owned();
            let (random, chosen) = split_password(&whole, link.flags);
            let shown = SharedLink {
                url: link_address(&link.public_url, random),
                role: link.permissions,
                password: chosen.map(str::to_owned),
                expires: link.expiration_time,
                opened: link.num_accesses,
            };
            Ok(Some((link.share_url_id, random.to_owned(), shown)))
        })
        .await
    }

    /// Who an item is shared with, and its public link. Calls: 1 if it isn't
    /// shared, else 5.
    pub async fn sharing(&self, item: &LinkId) -> Result<Sharing, DriveError> {
        let Some(share) = self.share_of(item).await? else {
            return Ok(Sharing::default());
        };
        Ok(Sharing {
            people: self.people(&share).await?,
            link: self.link_of(&share).await?.map(|(_, _, link)| link),
        })
    }

    /// Invites someone to an item. Proton sends them `letter` by email, and can
    /// read it; the item's name is only in it if the letter says so.
    /// Calls: 6 or 7.
    pub async fn invite(
        &self,
        item: &LinkId,
        email: &str,
        role: Role,
        letter: Letter<'_>,
    ) -> Result<(), DriveError> {
        let key = self.api().sharing_key(email).await?;
        let (share, session) = self.ensure_shared(item).await?;
        let people = self.people(&share).await?;
        if people.iter().any(|p| p.email.eq_ignore_ascii_case(email)) {
            return Err(DriveError::AlreadyInvited(email.to_owned()));
        }
        let details = InvitationEmail {
            message: letter.message.map(str::to_owned),
            item_name: if letter.names_item {
                Some(self.link_keys(item).await?.name.clone())
            } else {
                None
            },
        };
        if let Some(key) = key {
            return self
                .invite_proton(&share, session, email, role, key.public_key, None, &details)
                .await;
        }
        let signer = self.signer().key.clone();
        let invitee = email.to_owned();
        let signature = drive::blocking(move || {
            Ok(proton_crypto::sign_external_invitation(
                &session, &invitee, &signer,
            )?)
        })
        .await?;
        let invitation = NewExternalInvitation {
            inviter_address_id: self.signer().id.clone(),
            invitee_email: email.to_owned(),
            permissions: role,
            external_invitation_signature: signature,
        };
        self.api()
            .invite_external(&share, &invitation, &details)
            .await?;
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one call's fields, used in two places"
    )]
    async fn invite_proton(
        &self,
        share: &ShareId,
        session: SessionKey,
        email: &str,
        role: Role,
        public_key: String,
        replaces: Option<String>,
        details: &InvitationEmail,
    ) -> Result<(), DriveError> {
        let signer = self.signer().key.clone();
        let packet = drive::blocking(move || {
            let key = proton_crypto::import_public_key(&public_key)?;
            Ok(proton_crypto::encrypt_invitation(&session, &key, &signer)?)
        })
        .await?;
        let invitation = NewInvitation {
            inviter_email: self.signer().email.clone(),
            invitee_email: email.to_owned(),
            permissions: role,
            key_packet: packet.key_packet,
            key_packet_signature: packet.signature,
            external_invitation_id: replaces,
        };
        self.api().invite(share, &invitation, details).await?;
        Ok(())
    }

    /// Hands the key to someone who made a Proton account after they were
    /// invited. The first invitation must have been made by this account.
    /// Calls: 5.
    pub async fn complete_invitation(
        &self,
        item: &LinkId,
        person: &Person,
    ) -> Result<(), DriveError> {
        let (share, session) = self.ensure_shared(item).await?;
        let stored = self.api().external_invitations(&share).await?;
        let invitation = stored
            .into_iter()
            .find(|stored| stored.external_invitation_id == person.id)
            .ok_or_else(|| DriveError::Integrity("the invitation is gone".to_owned()))?;
        // Without this check Proton could add anyone to the item.
        let own = self
            .book()
            .own_address(&invitation.inviter_email)
            .ok_or(DriveError::NoSigningKey)?;
        let verified = proton_crypto::verify_external_invitation(
            &session,
            &invitation.invitee_email,
            &invitation.external_invitation_signature,
            &own.public_keys(),
        );
        if !verified.is_valid() {
            return Err(DriveError::Integrity(
                "the invitation's signature".to_owned(),
            ));
        }
        let key = self
            .api()
            .sharing_key(&invitation.invitee_email)
            .await?
            .ok_or(DriveError::NoSigningKey)?;
        self.invite_proton(
            &share,
            session,
            &invitation.invitee_email,
            invitation.permissions,
            key.public_key,
            Some(invitation.external_invitation_id),
            &InvitationEmail::default(),
        )
        .await
    }

    async fn existing_share(&self, item: &LinkId) -> Result<ShareId, DriveError> {
        self.share_of(item)
            .await?
            .ok_or_else(|| DriveError::NotFound(item.clone()))
    }

    /// Changes what someone may do. Calls: 2.
    pub async fn set_role(
        &self,
        item: &LinkId,
        person: &Person,
        role: Role,
    ) -> Result<(), DriveError> {
        let share = self.existing_share(item).await?;
        match person.invitation() {
            None => self.api().update_member(&share, &person.id, role).await?,
            Some(kind) => {
                self.api()
                    .update_invitation(&share, kind, &person.id, role)
                    .await?;
            }
        }
        Ok(())
    }

    /// Sends an invitation's email again. Someone who accepted gets none.
    /// Calls: 2.
    pub async fn resend_invitation(
        &self,
        item: &LinkId,
        person: &Person,
    ) -> Result<(), DriveError> {
        let share = self.existing_share(item).await?;
        if let Some(kind) = person.invitation() {
            self.api()
                .resend_invitation(&share, kind, &person.id)
                .await?;
        }
        Ok(())
    }

    /// Ends someone's access, or takes their invitation back. Calls: 6, plus 1
    /// if nobody has access any more.
    pub async fn remove_person(&self, item: &LinkId, person: &Person) -> Result<(), DriveError> {
        let share = self.existing_share(item).await?;
        match person.invitation() {
            None => self.api().remove_member(&share, &person.id).await?,
            Some(kind) => {
                self.api()
                    .delete_invitation(&share, kind, &person.id)
                    .await?;
            }
        }
        self.end_unused_share(&share).await;
        Ok(())
    }

    /// Ends a share nobody uses, so the item no longer shows as shared. The
    /// change that led here is done, so a failure is only logged. Proton itself
    /// refuses if someone was added meanwhile.
    async fn end_unused_share(&self, share: &ShareId) {
        let unused = async {
            Ok::<_, DriveError>(
                self.people(share).await?.is_empty()
                    && self.api().public_link(share).await?.is_none(),
            )
        };
        let ended = match unused.await {
            Ok(true) => self
                .api()
                .delete_share(share, false)
                .await
                .map_err(Into::into),
            Ok(false) => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(error) = ended {
            tracing::warn!(%share, %error, "can't end a share nobody uses");
        }
    }

    /// Stops sharing an item with everyone and removes its link. Calls: 2.
    pub async fn stop_sharing(&self, item: &LinkId) -> Result<(), DriveError> {
        if let Some(share) = self.share_of(item).await? {
            self.api().delete_share(&share, true).await?;
        }
        Ok(())
    }

    /// Makes a public link, or changes the one there is; its address stays the
    /// same. Calls: 5 or 6.
    pub async fn set_link(
        &self,
        item: &LinkId,
        settings: &LinkSettings,
    ) -> Result<SharedLink, DriveError> {
        if self.is_shared_with_me() {
            return Err(DriveError::NotOwner);
        }
        let (share, session) = self.ensure_shared(item).await?;
        let existing = self.link_of(&share).await?;
        let random = existing
            .as_ref()
            .map(|(_, random, _)| random.clone())
            .filter(|random| random.len() == LINK_PASSWORD_LENGTH)
            .unwrap_or_else(proton_crypto::new_link_password);
        let modulus = self.api().modulus().await?;
        let chosen = settings
            .password
            .clone()
            .filter(|chosen| !chosen.is_empty());
        let whole = format!("{random}{}", chosen.as_deref().unwrap_or_default());
        let signer = self.signer().key.clone();
        let lock = drive::blocking(move || {
            Ok(proton_crypto::lock_link(
                &whole,
                &session,
                &signer,
                &modulus.modulus,
            )?)
        })
        .await?;
        let request = PublicLinkSettings {
            permissions: settings.role,
            flags: RANDOM_PASSWORD | if chosen.is_some() { CHOSEN_PASSWORD } else { 0 },
            expiration_time: settings.expires,
            share_password_salt: lock.share_password_salt,
            share_passphrase_key_packet: lock.share_key_packet,
            password: lock.armored_password,
            url_password_salt: lock.verifier_salt,
            srp_verifier: lock.verifier,
            srp_modulus_id: modulus.modulus_id,
            max_accesses: 0,
        };
        let (url, opened) = if let Some((id, _, shown)) = existing {
            self.api().update_public_link(&share, &id, &request).await?;
            let address = shown.url.split('#').next().unwrap_or_default();
            (link_address(address, &random), shown.opened)
        } else {
            let email = &self.signer().email;
            let address = self
                .api()
                .create_public_link(&share, email, &request)
                .await?;
            (link_address(&address, &random), 0)
        };
        Ok(SharedLink {
            url,
            role: settings.role,
            password: chosen,
            expires: settings.expires,
            opened,
        })
    }

    /// Removes the public link: its address stops working for everyone.
    /// Calls: 6, plus 1 if nobody has access any more.
    pub async fn remove_link(&self, item: &LinkId) -> Result<(), DriveError> {
        let share = self.existing_share(item).await?;
        if let Some(link) = self.api().public_link(&share).await? {
            self.api()
                .delete_public_link(&share, &link.share_url_id)
                .await?;
            self.end_unused_share(&share).await;
        }
        Ok(())
    }

    /// The items of this drive that are shared. Calls: one per page, then
    /// those of [`Drive::load_nodes`].
    pub async fn shared_by_me(&self) -> Result<Listing, DriveError> {
        let ids = self.api().shared_by_me(self.volume_id()).await?;
        self.load_nodes(&ids).await
    }

    /// The items others share with this account; open each with
    /// [`Drive::open_shared`]. Calls: one per page.
    pub async fn shared_with_me(&self) -> Result<Vec<SharedWithMe>, DriveError> {
        Ok(self.api().shared_with_me().await?)
    }

    /// Ends this account's access to the shared item this drive opens.
    /// Calls: 2.
    pub async fn leave(&self) -> Result<(), DriveError> {
        let share = self.api().share(self.share_id()).await?;
        for membership in &share.memberships {
            self.api()
                .remove_member(self.share_id(), &membership.member_id)
                .await?;
        }
        Ok(())
    }

    /// The invitations to this account. One that can't be read is left out,
    /// with a warning in the log. Calls: one per page, and one per invitation.
    pub async fn received_invitations(&self) -> Result<Vec<ReceivedInvitation>, DriveError> {
        let mut received = Vec::new();
        for id in self.api().received_invitations().await? {
            match self.received_invitation(&id).await {
                Ok(invitation) => received.push(invitation),
                Err(DriveError::Api(error)) if !matches!(error, ApiError::Api { .. }) => {
                    return Err(error.into());
                }
                Err(error) => tracing::warn!(%error, "can't read an invitation"),
            }
        }
        Ok(received)
    }

    /// One invitation to this account. Calls: 1, plus one if the inviter was
    /// not met before.
    pub async fn received_invitation(&self, id: &str) -> Result<ReceivedInvitation, DriveError> {
        let received = self.api().received_invitation(id).await?;
        let invitation = &received.invitation;
        self.book()
            .resolve(self.api(), [invitation.inviter_email.as_str()])
            .await?;
        let own = self
            .book()
            .own_address(&invitation.invitee_email)
            .ok_or(DriveError::NoSigningKey)?
            .clone();
        let inviter = self
            .book()
            .keys(Some(&invitation.inviter_email), own.primary());
        drive::blocking(move || {
            let invitation = received.invitation;
            let share = received.share;
            let opened = proton_crypto::decrypt_node_key(
                &share.share_key,
                &share.passphrase,
                None,
                &own.keys,
                &[],
            )?;
            let name =
                proton_crypto::decrypt_name(&received.link.name, &opened.value.key, &[])?.value;
            Ok(ReceivedInvitation {
                name,
                is_folder: received.link.link_type == LinkType::Folder,
                verification: proton_crypto::verify_invitation(
                    &invitation.key_packet,
                    &invitation.key_packet_signature,
                    &inviter,
                ),
                id: invitation.invitation_id,
                invited_by: invitation.inviter_email,
                role: invitation.permissions,
                sent: invitation.create_time,
            })
        })
        .await
    }

    /// Accepts an invitation; the item is then in [`Drive::shared_with_me`].
    /// Calls: 2.
    pub async fn accept_invitation(&self, id: &str) -> Result<(), DriveError> {
        let invitation = self.api().received_invitation(id).await?.invitation;
        let own = self
            .book()
            .own_address(&invitation.invitee_email)
            .ok_or(DriveError::NoSigningKey)?
            .clone();
        let signature = drive::blocking(move || {
            let packet = &invitation.key_packet;
            Ok(proton_crypto::accept_invitation(
                packet,
                &own.keys,
                own.primary(),
            )?)
        })
        .await?;
        self.api().accept_invitation(id, &signature).await?;
        Ok(())
    }

    /// Declines an invitation. Calls: 1.
    pub async fn decline_invitation(&self, id: &str) -> Result<(), DriveError> {
        Ok(self.api().reject_invitation(id).await?)
    }

    /// The public links this account saved. One that can't be read is left
    /// out, with a warning in the log. Calls: 1.
    pub async fn saved_links(&self) -> Result<Vec<SavedLink>, DriveError> {
        let stored = self.api().saved_links().await?;
        let keys = self
            .book()
            .own_address(&self.signer().email)
            .ok_or(DriveError::NoSigningKey)?
            .keys
            .clone();
        drive::blocking(move || {
            Ok(stored
                .iter()
                .filter_map(|saved| match read_saved_link(saved, &keys) {
                    Ok(link) => Some(link),
                    Err(error) => {
                        tracing::warn!(%error, "can't read a saved link");
                        None
                    }
                })
                .collect())
        })
        .await
    }

    /// Forgets a saved link. The item itself isn't touched. Calls: 1.
    pub async fn remove_saved_link(&self, token: &str) -> Result<(), DriveError> {
        Ok(self.api().delete_saved_link(token).await?)
    }
}

fn read_saved_link(
    saved: &proton_api::SavedLink,
    keys: &[PrivateKey],
) -> Result<SavedLink, DriveError> {
    let armored = saved.encrypted_url_password.as_deref().ok_or_else(|| {
        DriveError::Integrity("the saved link came without its password".to_owned())
    })?;
    let whole = proton_crypto::decrypt_link_password(armored, keys)?;
    let whole = String::from_utf8_lossy(whole.as_bytes()).into_owned();
    let target = &saved.token;
    let share_key = proton_crypto::open_with_link_password(
        &whole,
        &target.share_password_salt,
        &target.share_key,
        &target.share_passphrase,
    )?;
    let (random, chosen) = split_password(&whole, RANDOM_PASSWORD);
    Ok(SavedLink {
        name: proton_crypto::decrypt_name(&target.name, &share_key, &[])?.value,
        is_folder: target.link_type == LinkType::Folder,
        url: format!("https://drive.proton.me/urls/{}#{random}", target.token),
        password: chosen.map(str::to_owned),
        saved: saved.create_time,
        token: target.token.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::split_password;

    #[test]
    fn a_links_password_splits_by_its_flags() {
        let whole = "abcdefghijklchosen";
        assert_eq!(split_password(whole, 3), ("abcdefghijkl", Some("chosen")));
        assert_eq!(split_password("abcdefghijkl", 2), ("abcdefghijkl", None));
        assert_eq!(split_password("chosen", 1), ("", Some("chosen")));
        assert_eq!(split_password("old", 0), ("old", None));
        assert_eq!(split_password("short", 2), ("short", None));
    }
}
