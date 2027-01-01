//! The account's keys. Unlocking happens in `proton-auth`.

use std::fmt::Write;

use account_guard::CallKind;
use reqwest::Method;
use serde::Deserialize;

use crate::client::{Auth, Body};
use crate::{AddressId, ApiClient, ApiError};

/// A user key as stored on Proton (locked with the key passphrase).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserKey {
    /// Key ID, used to find its salt.
    #[serde(rename = "ID")]
    pub id: String,
    /// Armored, passphrase-protected private key.
    pub private_key: String,
    /// 1 for the primary key.
    #[serde(default)]
    pub primary: u8,
    /// 1 if the key is active.
    #[serde(default)]
    pub active: u8,
}

/// The user, with their keys.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct User {
    /// User ID.
    #[serde(rename = "ID")]
    pub id: String,
    /// Login name.
    #[serde(default)]
    pub name: String,
    /// User keys.
    #[serde(default)]
    pub keys: Vec<UserKey>,
    /// Space used on the whole account, in bytes.
    #[serde(default)]
    pub used_space: u64,
    /// Space the account has, in bytes.
    #[serde(default)]
    pub max_space: u64,
    /// With a separate quota for Drive: what the other apps' quota is. Missing
    /// on an account with one pool.
    #[serde(default)]
    pub max_base_space: Option<u64>,
    /// With a separate quota: what Drive uses.
    #[serde(default)]
    pub used_drive_space: Option<u64>,
    /// With a separate quota: what Drive may use.
    #[serde(default)]
    pub max_drive_space: Option<u64>,
    /// What each app uses of the one pool.
    #[serde(default)]
    pub product_used_space: Option<ProductSpace>,
}

/// What each app uses of an account's one pool, in bytes.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ProductSpace {
    /// Drive.
    #[serde(default)]
    pub drive: u64,
}

/// Drive's space and the account's, as Proton's own apps work them out
/// (`getSpace` in `WebClients`' `packages/shared/lib/user/storage.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Space {
    /// What Drive uses.
    pub drive_used: u64,
    /// What Drive may use.
    pub drive_max: u64,
    /// What the whole account uses (Mail, Drive and the rest).
    pub account_used: u64,
    /// What the whole account has.
    pub account_max: u64,
}

impl User {
    /// The space numbers: with a separate quota for Drive (`MaxBaseSpace`
    /// there) Drive's own fields, else the one pool with Drive's share of it.
    #[must_use]
    pub fn space(&self) -> Space {
        let (drive_used, drive_max) = if self.max_base_space.is_some() {
            (
                self.used_drive_space.unwrap_or(0),
                self.max_drive_space.unwrap_or(self.max_space),
            )
        } else {
            (
                self.product_used_space.map_or(0, |p| p.drive),
                self.max_space,
            )
        };
        Space {
            drive_used,
            drive_max,
            account_used: self.used_space,
            account_max: self.max_space,
        }
    }
}

/// An address key: locked with a token encrypted to the user key.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AddressKey {
    /// Key ID.
    #[serde(rename = "ID")]
    pub id: String,
    /// Armored private key.
    pub private_key: String,
    /// The key's passphrase, encrypted to the user key (missing on legacy keys).
    pub token: Option<String>,
    /// Signature over the token by the user key.
    pub signature: Option<String>,
    /// 1 for the address's primary key.
    #[serde(default)]
    pub primary: u8,
    /// 1 if the key is active.
    #[serde(default)]
    pub active: u8,
    /// Key flags (bit 1: may encrypt, bit 0: may verify).
    #[serde(default)]
    pub flags: u8,
}

/// One of the account's addresses.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Address {
    /// Address ID.
    #[serde(rename = "ID")]
    pub id: AddressId,
    /// The email address.
    pub email: String,
    /// The name the user gave it, shown to others.
    #[serde(default)]
    pub display_name: Option<String>,
    /// What goes under its mails (HTML).
    #[serde(default)]
    pub signature: Option<String>,
    /// 1 enabled, 0 disabled.
    #[serde(default)]
    pub status: u8,
    /// Whether it can receive mail.
    #[serde(default)]
    pub receive: u8,
    /// Whether it can send mail.
    #[serde(default)]
    pub send: u8,
    /// The address's keys.
    #[serde(default)]
    pub keys: Vec<AddressKey>,
}

/// What the key password of a user key is made with, beside the password.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct KeySalt {
    /// Key ID.
    #[serde(rename = "ID")]
    pub id: String,
    /// The salt in base64; missing for keys the password doesn't open.
    #[serde(rename = "KeySalt")]
    pub salt: Option<String>,
}

/// A public key of some address (for checking signatures).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PublicAddressKey {
    /// Armored public key.
    pub public_key: String,
    /// Key flags.
    #[serde(default)]
    pub flags: u8,
}

/// Someone's public keys, for writing to them.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct MailKeys {
    #[serde(deserialize_with = "crate::mail::or_default")]
    address: KeyList,
    #[serde(rename = "CatchAll")]
    catch_all: Option<KeyList>,
    unverified: Option<KeyList>,
    /// Whether mail to them goes to Proton's servers.
    #[serde(rename = "ProtonMX")]
    pub proton_mx: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct KeyList {
    keys: Vec<MailKey>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct MailKey {
    public_key: String,
    flags: u8,
    /// Where Proton has it from: 0 is Proton itself.
    source: u8,
}

impl MailKeys {
    /// Key flag: may encrypt.
    const MAY_ENCRYPT: u8 = 1 << 1;
    /// Key flag: not for mail, as on accounts that only use other apps.
    const NOT_FOR_MAIL: u8 = 1 << 2;

    fn usable(keys: &KeyList, internal: bool) -> Option<&str> {
        let mut keys = keys.keys.iter();
        let found = keys.find(|key| {
            key.flags & Self::MAY_ENCRYPT != 0
                && key.flags & Self::NOT_FOR_MAIL == 0
                && (key.source == 0) == internal
        });
        found.map(|key| &*key.public_key)
    }

    /// The key of a Proton account that gets mail at this address.
    #[must_use]
    pub fn proton(&self) -> Option<&str> {
        let catch_all = self.catch_all.as_ref();
        Self::usable(&self.address, true)
            .or_else(|| catch_all.and_then(|keys| Self::usable(keys, true)))
    }

    /// Every key of that Proton account that mail can be encrypted to.
    pub fn all_proton(&self) -> impl Iterator<Item = &str> {
        let lists = std::iter::once(&self.address).chain(self.catch_all.as_ref());
        lists
            .flat_map(|list| &list.keys)
            .filter(|key| key.source == 0 && key.flags & Self::MAY_ENCRYPT != 0)
            .map(|key| &*key.public_key)
    }

    /// A key that someone elsewhere published (WKD or a key server).
    #[must_use]
    pub fn elsewhere(&self) -> Option<&str> {
        let published = self.unverified.as_ref();
        published.and_then(|keys| Self::usable(keys, false))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UserResponse {
    user: User,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AddressesResponse {
    addresses: Vec<Address>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct KeySaltsResponse {
    key_salts: Vec<KeySalt>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PublicKeysResponse {
    address: Option<PublicKeyList>,
    unverified: Option<PublicKeyList>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PublicKeyList {
    #[serde(default)]
    keys: Vec<PublicAddressKey>,
}

impl ApiClient {
    /// `GET core/v4/users`.
    pub async fn user(&self) -> Result<User, ApiError> {
        Ok(self.get::<UserResponse>("core/v4/users").await?.user)
    }

    /// `GET core/v4/users`, as the one call that checks a paused account.
    pub async fn check(&self) -> Result<User, ApiError> {
        let answer: UserResponse = self
            .call_as(
                CallKind::Check,
                Method::GET,
                "core/v4/users",
                Body::Empty,
                Auth::Session,
            )
            .await?;
        Ok(answer.user)
    }

    /// `GET core/v4/addresses`.
    pub async fn addresses(&self) -> Result<Vec<Address>, ApiError> {
        Ok(self
            .get::<AddressesResponse>("core/v4/addresses")
            .await?
            .addresses)
    }

    /// `GET core/v4/keys/salts`. Proton answers only just after a sign-in.
    pub async fn key_salts(&self) -> Result<Vec<KeySalt>, ApiError> {
        let answer: KeySaltsResponse = self.get("core/v4/keys/salts").await?;
        Ok(answer.key_salts)
    }

    /// `GET core/v4/keys/all?InternalOnly=1&Email=…`: public keys of an address that isn't the
    /// user's own, to check its signatures. Callers cache the result.
    pub async fn public_keys(&self, email: &str) -> Result<Vec<PublicAddressKey>, ApiError> {
        let path = format!(
            "core/v4/keys/all?InternalOnly=1&Email={}",
            query_escape(email)
        );
        let response: PublicKeysResponse = self.get(&path).await?;
        let mut keys = response.address.map(|a| a.keys).unwrap_or_default();
        keys.extend(response.unverified.map(|u| u.keys).unwrap_or_default());
        Ok(keys)
    }

    /// `GET core/v4/keys/all?Email=…`: the keys to encrypt a mail to someone
    /// with. Never cached, as keys change.
    pub async fn mail_keys(&self, email: &str) -> Result<MailKeys, ApiError> {
        let path = format!("core/v4/keys/all?Email={}", query_escape(email));
        self.get(&path).await
    }

    /// `GET core/v4/addresses/canonical`: these addresses the way Proton
    /// compares them, in the same order. Two that differ only in dots may
    /// belong to one person, and Proton knows for which domains.
    pub async fn canonical_emails(&self, emails: &[&str]) -> Result<Vec<String>, ApiError> {
        if emails.is_empty() {
            return Ok(Vec::new());
        }
        let asked: Vec<String> = emails
            .iter()
            .map(|email| format!("Emails[]={}", query_escape(email)))
            .collect();
        let path = format!("core/v4/addresses/canonical?{}", asked.join("&"));
        let answer: CanonicalAnswer = self.get(&path).await?;
        emails
            .iter()
            .map(|email| {
                let mut found = answer.responses.iter();
                let found = found.find(|one| one.email.eq_ignore_ascii_case(email));
                let canonical = found.map(|one| one.response.canonical_email.clone());
                canonical
                    .filter(|canonical| !canonical.is_empty())
                    .ok_or_else(|| ApiError::Decode(format!("{email} is not an email address")))
            })
            .collect()
    }

    /// `GET core/v4/keys/all` for the key to encrypt to when sharing with someone:
    /// `None` if they have no Proton account. Never cached, as keys change.
    pub async fn sharing_key(&self, email: &str) -> Result<Option<PublicAddressKey>, ApiError> {
        /// Key flag: may encrypt.
        const MAY_ENCRYPT: u8 = 2;
        let path = format!(
            "core/v4/keys/all?InternalOnly=1&Email={}",
            query_escape(email)
        );
        let response: PublicKeysResponse = self.get(&path).await?;
        // Keys Proton couldn't verify aren't a Proton account's.
        Ok(response
            .address
            .into_iter()
            .flat_map(|address| address.keys)
            .find(|key| key.flags & MAY_ENCRYPT != 0))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CanonicalAnswer {
    responses: Vec<CanonicalEmail>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CanonicalEmail {
    email: String,
    response: CanonicalForm,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CanonicalForm {
    #[serde(default)]
    canonical_email: String,
}

/// Percent-encodes a query value.
pub(crate) fn query_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02x}").expect("writing to a String can't fail");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keys(answer: serde_json::Value) -> MailKeys {
        serde_json::from_value(answer).expect("reads")
    }

    fn key(name: &str, flags: u8, source: u8) -> serde_json::Value {
        json!({ "PublicKey": name, "Flags": flags, "Source": source, "Primary": 1 })
    }

    #[test]
    fn a_mail_is_encrypted_only_with_keys_for_mail() {
        let proton = keys(
            json!({ "Code": 1000, "ProtonMX": true, "Unverified": { "Keys": [] },
            "Address": { "Keys": [key("old", 1, 0), key("now", 3, 0)] } }),
        );
        assert_eq!((proton.proton(), proton.elsewhere()), (Some("now"), None));
        let only_drive = keys(json!({ "Address": { "Keys": [key("drive", 7, 0)] } }));
        assert_eq!(only_drive.proton(), None);
        let elsewhere = keys(json!({ "Address": { "Keys": [] }, "CatchAll": null,
            "Unverified": { "Keys": [key("wkd", 3, 1)] } }));
        assert_eq!(
            (elsewhere.proton(), elsewhere.elsewhere()),
            (None, Some("wkd"))
        );
        let nothing = keys(json!({ "Address": null, "Unverified": null }));
        assert_eq!((nothing.proton(), nothing.elsewhere()), (None, None));
    }
}
