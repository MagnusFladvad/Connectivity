//! How a mail reaches each person: encrypted to a Proton account, with PGP,
//! with a password, or openly. The rules are those of Proton's web app
//! (`sendPreferences.ts`, `encryptionPreferences.ts`).

use proton_api::{ApiClient, MailKeys, MailSettings, PackageType};
use proton_crypto::{PublicKey, can_encrypt_to, fingerprint, import_public_key};

use crate::{MailError, Mailbox, TrustedKey};

/// Who can read a mail on its way to someone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protection {
    /// Only they can: they have a Proton account.
    Proton,
    /// Only they can: they use PGP.
    Pgp,
    /// Only who knows the password.
    Password,
    /// Their mail provider can.
    Open,
}

/// The form in which someone gets a mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// As it was written.
    AsWritten,
    /// As plain text.
    Plain,
    /// With everything in one piece.
    Whole,
}

/// Someone who gets a mail.
#[derive(Clone, Debug)]
pub(crate) struct Reader {
    pub email: String,
    pub kind: PackageType,
    pub key: Option<PublicKey>,
    pub sign: bool,
    pub form: Form,
}

impl Reader {
    pub fn protection(&self) -> Protection {
        match self.kind {
            PackageType::Proton => Protection::Proton,
            PackageType::PgpInline | PackageType::PgpMime => Protection::Pgp,
            PackageType::Password => Protection::Password,
            PackageType::Clear | PackageType::ClearMime => Protection::Open,
        }
    }
}

impl Mailbox {
    /// Who will be able to read a mail to this person.
    pub async fn protection(&self, email: &str, password: bool) -> Result<Protection, MailError> {
        let settings = self.settings().await?;
        Ok(self.reader(email, &settings, password).await?.protection())
    }

    pub(crate) async fn reader(
        &self,
        email: &str,
        settings: &MailSettings,
        password: bool,
    ) -> Result<Reader, MailError> {
        let trusted = self.trusted_key(email).await?;
        let known = ApiClient::mail_keys(&self.api, email).await?;
        choose(email, &known, trusted.as_ref(), settings, password)
    }
}

fn choose(
    email: &str,
    known: &MailKeys,
    trusted: Option<&TrustedKey>,
    settings: &MailSettings,
    password: bool,
) -> Result<Reader, MailError> {
    let refused = |why: &str| MailError::TrustedKey(email.to_owned(), why.to_owned());
    let with_keys = trusted.filter(|trusted| !trusted.keys.is_empty());
    if with_keys.is_some_and(|trusted| !trusted.verified) {
        return Err(refused("your signature on the contact is not right"));
    }
    let reader = |kind, key, sign, form| Reader {
        email: email.to_owned(),
        kind,
        key,
        sign,
        form,
    };
    if let Some(theirs) = known.proton() {
        let key = match with_keys {
            None => import_public_key(theirs)?,
            Some(trusted) => {
                let theirs: Vec<String> = known
                    .all_proton()
                    .filter_map(|key| import_public_key(key).ok())
                    .map(|key| fingerprint(&key))
                    .collect();
                let mut fitting = trusted.keys.iter().filter(|key| can_encrypt_to(key));
                fitting
                    .find(|key| theirs.contains(&fingerprint(key)))
                    .cloned()
                    .ok_or_else(|| {
                        refused("they don't use it any more. Ask them for their new key")
                    })?
            }
        };
        return Ok(reader(
            PackageType::Proton,
            Some(key),
            true,
            Form::AsWritten,
        ));
    }
    let key = match with_keys {
        Some(trusted) if trusted.encrypt => {
            let usable = trusted.keys.iter().find(|key| can_encrypt_to(key));
            let usable = usable.cloned();
            Some(usable.ok_or_else(|| refused("it has expired or was withdrawn"))?)
        }
        Some(_) => None,
        // Published by themselves, such as on their own website.
        None => known
            .elsewhere()
            .and_then(|key| import_public_key(key).ok())
            .filter(can_encrypt_to),
    };
    let inline = trusted
        .and_then(|trusted| trusted.inline)
        .unwrap_or(settings.pgp_scheme == PackageType::PgpInline as u8);
    // What is encrypted is always signed.
    let sign = key.is_some() || trusted.and_then(|t| t.sign).unwrap_or(settings.sign);
    Ok(match key {
        Some(key) if inline => reader(PackageType::PgpInline, Some(key), true, Form::Plain),
        Some(key) => reader(PackageType::PgpMime, Some(key), true, Form::Whole),
        None if password => reader(PackageType::Password, None, true, Form::AsWritten),
        None if sign && inline => reader(PackageType::Clear, None, true, Form::Plain),
        None if sign => reader(PackageType::ClearMime, None, true, Form::Whole),
        None => reader(PackageType::Clear, None, false, Form::AsWritten),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proton_crypto::export_public_key;

    /// Two public keys made for these tests; nobody has the private ones.
    fn keys() -> [PublicKey; 2] {
        [
            include_str!("../tests/data/one.asc"),
            include_str!("../tests/data/two.asc"),
        ]
        .map(|key| import_public_key(key).expect("a key"))
    }

    fn known(proton: Option<&PublicKey>, elsewhere: Option<&PublicKey>) -> MailKeys {
        let list = |key: Option<&PublicKey>, source: u8| {
            let keys = key.map(|key| {
                let armored = export_public_key(key).expect("writes");
                serde_json::json!({ "PublicKey": armored, "Flags": 3, "Source": source })
            });
            serde_json::json!({ "Keys": keys.into_iter().collect::<Vec<_>>() })
        };
        let answer = serde_json::json!({
            "Address": list(proton, 0), "Unverified": list(elsewhere, 1),
        });
        serde_json::from_value(answer).expect("reads")
    }

    fn trust(key: &PublicKey) -> TrustedKey {
        TrustedKey {
            keys: vec![key.clone()],
            encrypt: true,
            sign: None,
            inline: None,
            verified: true,
        }
    }

    fn kind(
        known: &MailKeys,
        trusted: Option<&TrustedKey>,
        settings: &MailSettings,
        password: bool,
    ) -> PackageType {
        let reader = choose("a@example.org", known, trusted, settings, password);
        reader.expect("chooses").kind
    }

    #[test]
    fn everyone_gets_the_best_protection_they_can_read() {
        let [one, _] = keys();
        let plain = MailSettings::default();
        let signs = MailSettings {
            sign: true,
            ..MailSettings::default()
        };
        let nobody = known(None, None);
        assert_eq!(
            kind(&known(Some(&one), None), None, &plain, true),
            PackageType::Proton
        );
        assert_eq!(
            kind(&known(None, Some(&one)), None, &plain, true),
            PackageType::PgpMime
        );
        assert_eq!(kind(&nobody, None, &plain, true), PackageType::Password);
        assert_eq!(kind(&nobody, None, &plain, false), PackageType::Clear);
        assert_eq!(kind(&nobody, None, &signs, false), PackageType::ClearMime);
        assert_eq!(
            kind(&nobody, Some(&trust(&one)), &plain, false),
            PackageType::PgpMime
        );
        let inline = TrustedKey {
            inline: Some(true),
            ..trust(&one)
        };
        assert_eq!(
            kind(&nobody, Some(&inline), &plain, false),
            PackageType::PgpInline
        );
        let off = TrustedKey {
            encrypt: false,
            ..trust(&one)
        };
        assert_eq!(
            kind(&known(None, Some(&one)), Some(&off), &plain, false),
            PackageType::Clear
        );
    }

    #[test]
    fn a_trusted_key_is_never_swapped_for_another() {
        let [one, two] = keys();
        let settings = MailSettings::default();
        let ask = |known: &MailKeys, trusted: &TrustedKey| {
            choose("a@example.org", known, Some(trusted), &settings, false)
        };
        let same = ask(&known(Some(&one), None), &trust(&one)).expect("fits");
        assert_eq!(
            same.key.map(|key| fingerprint(&key)),
            Some(fingerprint(&one))
        );
        let other = ask(&known(Some(&two), None), &trust(&one));
        assert!(matches!(other, Err(MailError::TrustedKey(..))));
        let unsigned = TrustedKey {
            verified: false,
            ..trust(&one)
        };
        for known in [known(Some(&one), None), known(None, None)] {
            assert!(matches!(
                ask(&known, &unsigned),
                Err(MailError::TrustedKey(..))
            ));
        }
    }
}
