//! Contacts, as far as mail needs them: whom to write to, and whose key the
//! user trusts.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_api::{Card as StoredCard, Contact, ContactEmail, ContactId, LabelId, SavedContact};
use proton_crypto::{
    AsPublicKeyRef, PublicKey, decrypt_card, fingerprint, import_public_key,
    import_public_key_bytes, public_key_bytes, sign_card, verify_signature,
};

use crate::vcard::{Card, Line, escaped};
use crate::{MailError, Mailbox};

/// The part of a contact that is signed but not encrypted.
const SIGNED: u8 = 2;
/// The bit of a part that is encrypted.
const ENCRYPTED: u8 = 1;

/// Someone the user may want to write to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The name.
    pub name: String,
    /// The address.
    pub email: String,
    /// The groups it is in.
    pub groups: Vec<LabelId>,
}

/// What the user decided about encrypting to someone.
#[derive(Clone, Debug)]
pub struct TrustedKey {
    /// The keys they trust, best first.
    pub keys: Vec<PublicKey>,
    /// Whether mail to them is encrypted.
    pub encrypt: bool,
    /// Whether mail to them is signed; `None` for the user's setting.
    pub sign: Option<bool>,
    /// Whether to use PGP/Inline; `None` for the user's setting.
    pub inline: Option<bool>,
    /// Whether the contact is signed by the user, as it must be.
    pub verified: bool,
}

impl Mailbox {
    /// Everyone in the contacts, those written to last first. Read once, then
    /// remembered.
    pub async fn suggestions(&self) -> Result<Vec<Suggestion>, MailError> {
        let mut emails = self.contact_emails().await?;
        emails.sort_by_key(|one| std::cmp::Reverse(one.last_used_time));
        let suggestions = emails.into_iter().map(|one| Suggestion {
            name: one.name,
            email: one.email,
            groups: one.label_ids,
        });
        Ok(suggestions.collect())
    }

    pub(crate) async fn contact_emails(&self) -> Result<Vec<ContactEmail>, MailError> {
        if let Some(known) = &*self.contacts.read().await {
            return Ok(known.clone());
        }
        let mut slot = self.contacts.write().await;
        if slot.is_none() {
            *slot = Some(self.api.contact_emails().await?);
        }
        Ok(slot.clone().unwrap_or_default())
    }

    async fn contact_with(&self, email: &str) -> Result<Option<ContactEmail>, MailError> {
        let known = self.contact_emails().await?.into_iter();
        let mut fitting = known.filter(|one| one.email.eq_ignore_ascii_case(email));
        Ok(fitting.next())
    }

    /// What the user decided about this person's key, if anything.
    pub async fn trusted_key(&self, email: &str) -> Result<Option<TrustedKey>, MailError> {
        match self.contact_with(email).await? {
            Some(contact) if contact.defaults == 0 => {
                let contact = self.api.contact(&contact.contact_id).await?;
                Ok(self.trusted_in(&contact, email))
            }
            _ => Ok(None),
        }
    }

    fn trusted_in(&self, contact: &Contact, email: &str) -> Option<TrustedKey> {
        let stored = contact.cards.iter().find(|card| card.kind == SIGNED)?;
        let card = Card::parse(&stored.data);
        let group = card.group_of(email)?;
        let first = |name: &str| card.in_group(group, name).next().map(Line::text);
        let said = |name: &str| first(name).map(|text| text.trim().eq_ignore_ascii_case("true"));
        let keys = card.in_group(group, "KEY").filter_map(Line::data);
        let keys: Vec<PublicKey> = keys
            .filter_map(|bytes| import_public_key_bytes(&bytes).ok())
            .collect();
        Some(TrustedKey {
            encrypt: said("X-PM-ENCRYPT").unwrap_or(!keys.is_empty()),
            sign: said("X-PM-SIGN"),
            inline: first("X-PM-SCHEME").map(|scheme| scheme.trim() == "pgp-inline"),
            verified: self.signed_by_user(stored),
            keys,
        })
    }

    fn signed_by_user(&self, card: &StoredCard) -> bool {
        let keys: Vec<PublicKey> = self.keys.user_keys.iter().map(public).collect();
        let signature = card.signature.as_deref();
        signature.is_some_and(|s| verify_signature(card.data.as_bytes(), s, &keys).is_valid())
    }

    /// Makes a contact of someone.
    pub async fn save_contact(&self, name: &str, email: &str) -> Result<SavedContact, MailError> {
        let card = new_card(name, email);
        let saved = self.api.add_contact(&[self.signed(&card)?]).await?;
        *self.contacts.write().await = None;
        Ok(saved)
    }

    /// Deletes a contact, for good.
    pub async fn delete_contact(&self, id: &ContactId) -> Result<(), MailError> {
        self.api.delete_contact(id).await?;
        *self.contacts.write().await = None;
        Ok(())
    }

    /// Notes in the contact, which is made if need be, that this key is really
    /// theirs. From then on only that key is used for them. Returns its
    /// fingerprint.
    pub async fn trust_key(
        &self,
        name: &str,
        email: &str,
        armored: &str,
    ) -> Result<String, MailError> {
        let key = import_public_key(armored)?;
        let bytes = public_key_bytes(&key)?;
        if let Some(contact) = self.contact_with(email).await? {
            let contact = self.api.contact(&contact.contact_id).await?;
            let cards = self.with_key(&contact, name, email, &bytes)?;
            self.api.update_contact(&contact.id, &cards).await?;
        } else {
            let mut card = new_card(name, email);
            add_key(&mut card, email, &bytes);
            self.api.add_contact(&[self.signed(&card)?]).await?;
        }
        *self.contacts.write().await = None;
        Ok(fingerprint(&key))
    }

    /// The contact's parts, with this key first among those for `email`.
    fn with_key(
        &self,
        contact: &Contact,
        name: &str,
        email: &str,
        key: &[u8],
    ) -> Result<Vec<StoredCard>, MailError> {
        let failed = |why: &str| MailError::Contact(why.to_owned());
        // What can't be read or isn't the user's own would be lost or, worse,
        // signed by the user now.
        for card in &contact.cards {
            let fine = if card.kind & ENCRYPTED != 0 {
                decrypt_card(&card.data, card.signature.as_deref(), &self.keys.user_keys)
                    .is_ok_and(|opened| card.kind & SIGNED == 0 || opened.verification.is_valid())
            } else {
                card.kind & SIGNED == 0 || self.signed_by_user(card)
            };
            if !fine {
                return Err(failed("its signature isn't yours"));
            }
        }
        let mut cards = contact.cards.clone();
        let at = cards.iter().position(|card| card.kind == SIGNED);
        // Contacts that Proton made by itself have no signed part.
        let mut card = at.map_or_else(|| new_card(name, email), |at| Card::parse(&cards[at].data));
        if !add_key(&mut card, email, key) {
            return Err(failed("the address isn't in it as expected"));
        }
        let signed = self.signed(&card)?;
        match at {
            Some(at) => cards[at] = signed,
            None => cards.push(signed),
        }
        Ok(cards)
    }

    fn signed(&self, card: &Card) -> Result<StoredCard, MailError> {
        let data = card.write();
        Ok(StoredCard {
            kind: SIGNED,
            signature: Some(sign_card(&data, self.user_key()?)?),
            data,
        })
    }
}

fn public(key: &proton_crypto::PrivateKey) -> PublicKey {
    key.as_public_key().clone()
}

fn new_card(name: &str, email: &str) -> Card {
    let name = if name.trim().is_empty() { email } else { name };
    let uid = format!("connectivity-{:032x}", rand::random::<u128>());
    Card(vec![
        Line::new(None, "FN", ";PREF=1", &escaped(name)),
        Line::new(Some("item1"), "EMAIL", ";PREF=1", &escaped(email)),
        Line::new(None, "UID", "", &uid),
    ])
}

/// Puts a key first in the group of an address, and asks for encryption with
/// it. `false` if the address has no group.
fn add_key(card: &mut Card, email: &str, key: &[u8]) -> bool {
    let Some(group) = card.group_of(email).map(str::to_owned) else {
        return false;
    };
    let here = |line: &Line| line.group.as_deref() == Some(&*group);
    let mut keys: Vec<Vec<u8>> = card
        .in_group(&group, "KEY")
        .filter_map(Line::data)
        .collect();
    keys.retain(|known| known != key);
    keys.insert(0, key.to_owned());
    card.0.retain(|line| {
        !(here(line) && matches!(&*line.name, "KEY" | "X-PM-ENCRYPT" | "X-PM-SIGN"))
    });
    for (at, key) in keys.iter().enumerate() {
        let value = format!("data:application/pgp-keys;base64,{}", BASE64.encode(key));
        let place = format!(";PREF={}", at + 1);
        card.0.push(Line::new(Some(&group), "KEY", &place, &value));
    }
    for name in ["X-PM-ENCRYPT", "X-PM-SIGN"] {
        card.0.push(Line::new(Some(&group), name, "", "true"));
    }
    true
}
