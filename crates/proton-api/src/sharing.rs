//! Sharing with people and by link. Keys and signatures come prepared from
//! `proton-crypto`.
//!
//! Follows Proton's Drive SDK, `internal/sharing/apiService.ts`.

use std::fmt::Write;

use reqwest::Method;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::client::{Auth, Body};
use crate::{AddressId, ApiClient, ApiError, LinkId, LinkType, ShareId, VolumeId};

/// What someone may do with a shared item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// See and download.
    Viewer,
    /// Also change.
    Editor,
    /// Also share.
    Admin,
}

impl Role {
    fn permissions(self) -> u8 {
        match self {
            Self::Viewer => 4,
            Self::Editor => 6,
            Self::Admin => 22,
        }
    }
}

impl Serialize for Role {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.permissions().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Someone who has access can at least look, whatever the number.
        Ok(match u8::deserialize(deserializer)? {
            6 => Self::Editor,
            22 => Self::Admin,
            _ => Self::Viewer,
        })
    }
}

/// Body of `POST drive/volumes/{vol}/shares`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct CreateShare {
    /// The file or folder to share.
    #[serde(rename = "RootLinkID")]
    pub root_link_id: LinkId,
    /// The address that shares it.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
    /// No longer used by Proton, but asked for.
    pub name: String,
    /// Armored share key.
    pub share_key: String,
    /// Its passphrase.
    pub share_passphrase: String,
    /// Signature over the passphrase.
    pub share_passphrase_signature: String,
    /// The item's passphrase session key, encrypted to the share key.
    pub passphrase_key_packet: String,
    /// The item's name session key, encrypted to the share key.
    pub name_key_packet: String,
}

/// An invitation to send to someone with a Proton account.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewInvitation {
    /// Who invites.
    pub inviter_email: String,
    /// Who is invited.
    pub invitee_email: String,
    /// What they may do.
    pub permissions: Role,
    /// The share's session key for them.
    pub key_packet: String,
    /// The inviter's signature over it.
    pub key_packet_signature: String,
    /// The earlier invitation this one replaces, if the person has made a
    /// Proton account since.
    #[serde(rename = "ExternalInvitationID")]
    pub external_invitation_id: Option<String>,
}

/// An invitation to send to someone without a Proton account.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewExternalInvitation {
    /// The address that invites.
    #[serde(rename = "InviterAddressID")]
    pub inviter_address_id: AddressId,
    /// Who is invited.
    pub invitee_email: String,
    /// What they may do.
    pub permissions: Role,
    /// The inviter's signature.
    pub external_invitation_signature: String,
}

/// What the invitation email says. Proton can read both, unlike the item.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct InvitationEmail {
    /// A message from the inviter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The item's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_name: Option<String>,
}

/// An invitation waiting for an answer.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PendingInvitation {
    /// Its ID.
    #[serde(rename = "InvitationID")]
    pub invitation_id: String,
    /// Who invited.
    pub inviter_email: String,
    /// Who is invited.
    pub invitee_email: String,
    /// What they may do.
    pub permissions: Role,
    /// The share's session key for the invited person.
    pub key_packet: String,
    /// The inviter's signature over it.
    pub key_packet_signature: String,
    /// When it was sent (Unix time).
    pub create_time: i64,
}

/// An invitation to someone who had no Proton account when it was sent.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ExternalInvitation {
    /// Its ID.
    #[serde(rename = "ExternalInvitationID")]
    pub external_invitation_id: String,
    /// Who invited.
    pub inviter_email: String,
    /// Who is invited.
    pub invitee_email: String,
    /// What they may do.
    pub permissions: Role,
    /// The inviter's signature.
    pub external_invitation_signature: String,
    /// 2 once they have made a Proton account.
    pub state: u8,
    /// When it was sent (Unix time).
    pub create_time: i64,
}

/// Someone who accepted.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Member {
    /// Their membership's ID.
    #[serde(rename = "MemberID")]
    pub member_id: String,
    /// Who invited them.
    pub inviter_email: String,
    /// Their address.
    pub email: String,
    /// What they may do.
    pub permissions: Role,
}

/// An invitation to this account, with what it opens.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReceivedInvitation {
    /// The invitation.
    pub invitation: PendingInvitation,
    /// The share it opens.
    pub share: InvitedShare,
    /// The item, as far as an invited person sees it.
    pub link: InvitedLink,
}

/// The share of a [`ReceivedInvitation`].
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InvitedShare {
    /// The volume the item is in.
    #[serde(rename = "VolumeID")]
    pub volume_id: VolumeId,
    /// Armored share key.
    pub share_key: String,
    /// Its passphrase, for the invited address.
    pub passphrase: String,
    /// Who made the share.
    pub creator_email: String,
}

/// The item of a [`ReceivedInvitation`].
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InvitedLink {
    /// The item.
    #[serde(rename = "LinkID")]
    pub link_id: LinkId,
    /// File or folder.
    #[serde(rename = "Type")]
    pub link_type: LinkType,
    /// Its name, encrypted to the share key.
    pub name: String,
}

/// An item someone shares with this account.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SharedWithMe {
    /// The volume it's in.
    #[serde(rename = "VolumeID")]
    pub volume_id: VolumeId,
    /// The share that opens it.
    #[serde(rename = "ShareID")]
    pub share_id: ShareId,
    /// The item.
    #[serde(rename = "LinkID")]
    pub link_id: LinkId,
}

/// A public link to set or change.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PublicLinkSettings {
    /// What visitors may do: view or edit.
    pub permissions: Role,
    /// 2: a random password in the address. 3: also one the user chose.
    pub flags: u8,
    /// When it stops working (Unix time).
    pub expiration_time: Option<i64>,
    /// Salt of the key that locks the share's session key.
    pub share_password_salt: String,
    /// The share's session key, locked with the password.
    pub share_passphrase_key_packet: String,
    /// The password, encrypted to the owner.
    pub password: String,
    /// Salt of the verifier.
    pub url_password_salt: String,
    /// Lets Proton check the password.
    #[serde(rename = "SRPVerifier")]
    pub srp_verifier: String,
    /// The modulus the verifier was made with.
    #[serde(rename = "SRPModulusID")]
    pub srp_modulus_id: String,
    /// 0: no limit.
    pub max_accesses: u32,
}

/// A public link as Proton stores it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PublicLink {
    /// Its ID.
    #[serde(rename = "ShareURLID")]
    pub share_url_id: String,
    /// The address, without the password.
    pub public_url: String,
    /// What visitors may do.
    pub permissions: Role,
    /// Bit 1: a password the user chose. Bit 2: a random one in the address.
    pub flags: u8,
    /// Who made it.
    pub creator_email: String,
    /// When it stops working (Unix time).
    pub expiration_time: Option<i64>,
    /// How often it was opened.
    pub num_accesses: u64,
    /// The whole password, encrypted to the owner.
    pub password: String,
}

/// Someone's public link that this account saved.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SavedLink {
    /// The whole password, encrypted to this account.
    pub encrypted_url_password: Option<String>,
    /// When it was saved (Unix time).
    pub create_time: i64,
    /// What it opens.
    pub token: SavedLinkToken,
}

/// The target of a [`SavedLink`].
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SavedLinkToken {
    /// The part of the link's address that names it.
    pub token: String,
    /// File or folder.
    pub link_type: LinkType,
    /// Armored share key.
    pub share_key: String,
    /// Its passphrase.
    pub share_passphrase: String,
    /// Salt of the key that opens it.
    pub share_password_salt: String,
    /// The item's name, encrypted to the share key.
    pub name: String,
}

/// The number Proton's password check is built on, signed by Proton.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Modulus {
    /// The signed number.
    pub modulus: String,
    /// Its ID.
    #[serde(rename = "ModulusID")]
    pub modulus_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SharedLink {
    #[serde(rename = "LinkID")]
    link_id: LinkId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page<T> {
    // Lists name their items differently.
    #[serde(alias = "Links", alias = "Invitations")]
    items: Vec<T>,
    #[serde(rename = "AnchorID")]
    anchor_id: Option<String>,
    #[serde(default)]
    more: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Items<T> {
    #[serde(
        alias = "Invitations",
        alias = "ExternalInvitations",
        alias = "Members",
        alias = "ShareURLs",
        alias = "Bookmarks"
    )]
    items: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ReceivedId {
    #[serde(rename = "InvitationID")]
    invitation_id: String,
    share_target_type: u8,
}

#[derive(Deserialize)]
struct NewShareId {
    #[serde(rename = "ID")]
    id: ShareId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ShareCreated {
    share: NewShareId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LinkCreated {
    #[serde(rename = "ShareURL")]
    share_url: CreatedLink,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CreatedLink {
    public_url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct CreateLink<'a> {
    creator_email: &'a str,
    #[serde(flatten)]
    settings: &'a PublicLinkSettings,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Permissions {
    permissions: Role,
}

#[derive(Deserialize)]
struct Empty {}

/// The kinds of shared things Drive shows: folders (1), files (2) and documents
/// (5). Photos and albums belong to the Photos app. Proton refuses the whole
/// question if it names a kind above 5.
const SHARE_TARGETS: [u8; 3] = [1, 2, 5];

/// Who an invitation went to: they are two lists at Proton.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationKind {
    /// Someone with a Proton account.
    Proton,
    /// Someone without one.
    External,
}

impl InvitationKind {
    fn path(self) -> &'static str {
        match self {
            Self::Proton => "invitations",
            Self::External => "external-invitations",
        }
    }
}

impl ApiClient {
    async fn post_empty(&self, path: &str) -> Result<(), ApiError> {
        let _: Empty = self
            .call(Method::POST, path, Body::Empty, Auth::Session)
            .await?;
        Ok(())
    }

    async fn delete_empty(&self, path: &str) -> Result<(), ApiError> {
        let _: Empty = self.delete(path).await?;
        Ok(())
    }

    async fn pages<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &str,
    ) -> Result<Vec<T>, ApiError> {
        let mut all = Vec::new();
        let mut anchor: Option<String> = None;
        loop {
            let mut url = format!("{path}?{query}");
            if let Some(anchor) = &anchor {
                let separator = if query.is_empty() { "" } else { "&" };
                write!(url, "{separator}AnchorID={anchor}").expect("writing to a String");
            }
            let page: Page<T> = self.get(url.trim_end_matches('?')).await?;
            all.extend(page.items);
            match page.anchor_id {
                Some(next) if page.more => anchor = Some(next),
                _ => return Ok(all),
            }
        }
    }

    /// `GET drive/v2/volumes/{vol}/shares`: the items of this account that it
    /// shares.
    pub async fn shared_by_me(&self, volume: &VolumeId) -> Result<Vec<LinkId>, ApiError> {
        let path = format!("drive/v2/volumes/{volume}/shares");
        let links: Vec<SharedLink> = self.pages(&path, "").await?;
        Ok(links.into_iter().map(|link| link.link_id).collect())
    }

    /// `GET drive/v2/sharedwithme`: the items others share with this account.
    pub async fn shared_with_me(&self) -> Result<Vec<SharedWithMe>, ApiError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Listed {
            share_target_type: u8,
            #[serde(flatten)]
            item: SharedWithMe,
        }
        let listed: Vec<Listed> = self.pages("drive/v2/sharedwithme", "").await?;
        Ok(listed
            .into_iter()
            .filter(|listed| SHARE_TARGETS.contains(&listed.share_target_type))
            .map(|listed| listed.item)
            .collect())
    }

    /// `GET drive/v2/shares/invitations`: IDs of the invitations to this
    /// account that wait for an answer.
    pub async fn received_invitations(&self) -> Result<Vec<String>, ApiError> {
        let query = SHARE_TARGETS
            .iter()
            .map(|target| format!("ShareTargetTypes[]={target}"))
            .collect::<Vec<_>>()
            .join("&");
        let listed: Vec<ReceivedId> = self.pages("drive/v2/shares/invitations", &query).await?;
        Ok(listed
            .into_iter()
            .filter(|listed| SHARE_TARGETS.contains(&listed.share_target_type))
            .map(|listed| listed.invitation_id)
            .collect())
    }

    /// `GET drive/v2/shares/invitations/{id}`: one invitation to this account.
    pub async fn received_invitation(&self, id: &str) -> Result<ReceivedInvitation, ApiError> {
        self.get(&format!("drive/v2/shares/invitations/{id}")).await
    }

    /// `POST drive/v2/shares/invitations/{id}/accept`.
    pub async fn accept_invitation(&self, id: &str, signature: &str) -> Result<(), ApiError> {
        let path = format!("drive/v2/shares/invitations/{id}/accept");
        let body = serde_json::json!({ "SessionKeySignature": signature });
        let _: Empty = self.post(&path, &body).await?;
        Ok(())
    }

    /// `POST drive/v2/shares/invitations/{id}/reject`.
    pub async fn reject_invitation(&self, id: &str) -> Result<(), ApiError> {
        self.post_empty(&format!("drive/v2/shares/invitations/{id}/reject"))
            .await
    }

    /// `POST drive/volumes/{vol}/shares`: starts sharing an item. An item that
    /// is shared already fails with code 2500.
    pub async fn create_share(
        &self,
        volume: &VolumeId,
        share: &CreateShare,
    ) -> Result<ShareId, ApiError> {
        let path = format!("drive/volumes/{volume}/shares");
        Ok(self.post::<ShareCreated>(&path, share).await?.share.id)
    }

    /// `DELETE drive/shares/{share}?Force=…`: stops sharing an item. The item
    /// itself stays. Proton refuses while someone still has access, unless
    /// `force` is set.
    pub async fn delete_share(&self, share: &ShareId, force: bool) -> Result<(), ApiError> {
        let force = u8::from(force);
        self.delete_empty(&format!("drive/shares/{share}?Force={force}"))
            .await
    }

    /// `GET drive/v2/shares/{share}/invitations`.
    pub async fn invitations(&self, share: &ShareId) -> Result<Vec<PendingInvitation>, ApiError> {
        let path = format!("drive/v2/shares/{share}/invitations");
        Ok(self.get::<Items<_>>(&path).await?.items)
    }

    /// `GET drive/v2/shares/{share}/external-invitations`.
    pub async fn external_invitations(
        &self,
        share: &ShareId,
    ) -> Result<Vec<ExternalInvitation>, ApiError> {
        let path = format!("drive/v2/shares/{share}/external-invitations");
        Ok(self.get::<Items<_>>(&path).await?.items)
    }

    /// `GET drive/v2/shares/{share}/members`.
    pub async fn members(&self, share: &ShareId) -> Result<Vec<Member>, ApiError> {
        let path = format!("drive/v2/shares/{share}/members");
        Ok(self.get::<Items<_>>(&path).await?.items)
    }

    /// `POST drive/v2/shares/{share}/invitations`: Proton emails the person.
    pub async fn invite(
        &self,
        share: &ShareId,
        invitation: &NewInvitation,
        email: &InvitationEmail,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/shares/{share}/invitations");
        let body = serde_json::json!({ "Invitation": invitation, "EmailDetails": email });
        let _: Empty = self.post(&path, &body).await?;
        Ok(())
    }

    /// `POST drive/v2/shares/{share}/external-invitations`: the same, for
    /// someone without a Proton account.
    pub async fn invite_external(
        &self,
        share: &ShareId,
        invitation: &NewExternalInvitation,
        email: &InvitationEmail,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/shares/{share}/external-invitations");
        let body = serde_json::json!({ "ExternalInvitation": invitation, "EmailDetails": email });
        let _: Empty = self.post(&path, &body).await?;
        Ok(())
    }

    /// `PUT drive/v2/shares/{share}/(external-)invitations/{id}`: changes what
    /// an invited person will be allowed to do.
    pub async fn update_invitation(
        &self,
        share: &ShareId,
        kind: InvitationKind,
        id: &str,
        role: Role,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/shares/{share}/{}/{id}", kind.path());
        let _: Empty = self.put(&path, &Permissions { permissions: role }).await?;
        Ok(())
    }

    /// `POST …/(external-)invitations/{id}/sendemail`: sends the email again.
    pub async fn resend_invitation(
        &self,
        share: &ShareId,
        kind: InvitationKind,
        id: &str,
    ) -> Result<(), ApiError> {
        let kind = kind.path();
        self.post_empty(&format!("drive/v2/shares/{share}/{kind}/{id}/sendemail"))
            .await
    }

    /// `DELETE …/(external-)invitations/{id}`: takes an invitation back.
    pub async fn delete_invitation(
        &self,
        share: &ShareId,
        kind: InvitationKind,
        id: &str,
    ) -> Result<(), ApiError> {
        let kind = kind.path();
        self.delete_empty(&format!("drive/v2/shares/{share}/{kind}/{id}"))
            .await
    }

    /// `PUT drive/v2/shares/{share}/members/{id}`: changes what someone may do.
    pub async fn update_member(
        &self,
        share: &ShareId,
        id: &str,
        role: Role,
    ) -> Result<(), ApiError> {
        let path = format!("drive/v2/shares/{share}/members/{id}");
        let _: Empty = self.put(&path, &Permissions { permissions: role }).await?;
        Ok(())
    }

    /// `DELETE drive/v2/shares/{share}/members/{id}`: ends someone's access.
    /// With this account's own membership it leaves the shared item.
    pub async fn remove_member(&self, share: &ShareId, id: &str) -> Result<(), ApiError> {
        self.delete_empty(&format!("drive/v2/shares/{share}/members/{id}"))
            .await
    }

    /// `GET drive/shares/{share}/urls`: the item's public link, if it has one.
    pub async fn public_link(&self, share: &ShareId) -> Result<Option<PublicLink>, ApiError> {
        let path = format!("drive/shares/{share}/urls");
        Ok(self
            .get::<Items<PublicLink>>(&path)
            .await?
            .items
            .into_iter()
            .next())
    }

    /// `POST drive/shares/{share}/urls`: makes a public link and returns its
    /// address, without the password.
    pub async fn create_public_link(
        &self,
        share: &ShareId,
        creator_email: &str,
        settings: &PublicLinkSettings,
    ) -> Result<String, ApiError> {
        let path = format!("drive/shares/{share}/urls");
        let body = CreateLink {
            creator_email,
            settings,
        };
        Ok(self
            .post::<LinkCreated>(&path, &body)
            .await?
            .share_url
            .public_url)
    }

    /// `PUT drive/shares/{share}/urls/{id}`: changes a public link.
    pub async fn update_public_link(
        &self,
        share: &ShareId,
        id: &str,
        settings: &PublicLinkSettings,
    ) -> Result<(), ApiError> {
        let path = format!("drive/shares/{share}/urls/{id}");
        let _: Empty = self.put(&path, settings).await?;
        Ok(())
    }

    /// `DELETE drive/shares/{share}/urls/{id}`: the link stops working.
    pub async fn delete_public_link(&self, share: &ShareId, id: &str) -> Result<(), ApiError> {
        self.delete_empty(&format!("drive/shares/{share}/urls/{id}"))
            .await
    }

    /// `GET drive/v2/shared-bookmarks`: the public links this account saved.
    pub async fn saved_links(&self) -> Result<Vec<SavedLink>, ApiError> {
        Ok(self
            .get::<Items<_>>("drive/v2/shared-bookmarks")
            .await?
            .items)
    }

    /// `POST drive/v2/urls/{token}/bookmark`: saves a public link. `password`
    /// is its whole password, encrypted to the address key.
    pub async fn save_link(
        &self,
        token: &str,
        password: &str,
        address: &AddressId,
        address_key: &str,
    ) -> Result<(), ApiError> {
        let body = serde_json::json!({ "BookmarkShareURL": {
            "EncryptedUrlPassword": password,
            "AddressID": address,
            "AddressKeyID": address_key,
        } });
        let path = format!("drive/v2/urls/{token}/bookmark");
        let _: Empty = self.post(&path, &body).await?;
        Ok(())
    }

    /// `DELETE drive/v2/urls/{token}/bookmark`: forgets a saved link.
    pub async fn delete_saved_link(&self, token: &str) -> Result<(), ApiError> {
        self.delete_empty(&format!("drive/v2/urls/{token}/bookmark"))
            .await
    }

    /// `GET core/v4/auth/modulus`: what a public link's password check needs.
    pub async fn modulus(&self) -> Result<Modulus, ApiError> {
        self.get("core/v4/auth/modulus").await
    }
}
