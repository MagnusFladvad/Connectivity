//! Sending: the mail is encrypted once for each form in which somebody gets it,
//! and its key once for each reader.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_api::{
    Attachment, AttachmentId, Delivery, DirectFile, DirectMail, Flags, MessageId, Package,
    PackageType, PasswordCheck, Recipient, SendingKey, WholeMessage,
};
use proton_auth::AddressKeys;
use proton_crypto::{
    AsPublicKeyRef, PublicKey, SealedMail, SessionKey, export_public_key, file_key, fingerprint,
    key_for_password, key_for_reader, lock_mail, open_key, seal_file, seal_mail,
};

use crate::compose::{Draft, FileForDraft};
use crate::mime::{self, Part};
use crate::people::{Form, Reader};
use crate::read::content_id;
use crate::{MailError, Mailbox};

/// The kind of file that public keys are.
const KEY_TYPE: &str = "application/pgp-keys";
/// What the SRP modulus and verifier are for (`Auth.Version`).
const SRP_VERSION: u8 = 4;
/// Proton's own limit, for accounts that don't say theirs.
const MOST_RECIPIENTS: usize = 100;

/// A password for readers who have no Proton account and no PGP key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Password {
    /// The password.
    pub text: String,
    /// What helps them to remember it. It goes along unencrypted.
    pub hint: String,
}

/// How to send a mail.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendOptions {
    /// The password for readers elsewhere.
    pub password: Option<Password>,
    /// When it goes out.
    pub delivery: Delivery,
}

/// What everybody's part is made from.
struct Letter<'a> {
    draft: &'a Draft,
    keys: &'a AddressKeys,
    /// The files and their keys.
    files: Vec<(&'a Attachment, SessionKey)>,
    /// The content of the files, if somebody gets everything in one piece.
    parts: Vec<Part>,
    password: Option<&'a Password>,
    /// Proton's modulus and its ID, if a password is needed.
    modulus: Option<(String, String)>,
}

/// Whether it looks like an address. Proton decides.
fn is_address(text: &str) -> bool {
    let parts = text.rsplit_once('@');
    parts.is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'))
        && !text
            .chars()
            .any(|letter| letter.is_whitespace() || letter.is_control())
}

/// Everyone who gets it, once each.
fn everyone(draft: &Draft) -> Result<Vec<String>, MailError> {
    let mut all: Vec<String> = Vec::new();
    for person in draft.to.iter().chain(&draft.cc).chain(&draft.bcc) {
        let address = person.address.trim();
        if !is_address(address) {
            return Err(MailError::BadAddress(address.to_owned()));
        }
        if !all.iter().any(|known| known.eq_ignore_ascii_case(address)) {
            all.push(address.to_owned());
        }
    }
    if all.is_empty() {
        return Err(MailError::NoRecipient);
    }
    Ok(all)
}

impl Mailbox {
    /// Saves a draft a last time and sends it. `saved` is what Proton answered
    /// when it was saved before.
    pub async fn send(
        &self,
        mut saved: WholeMessage,
        draft: &Draft,
        options: &SendOptions,
    ) -> Result<MessageId, MailError> {
        let settings = self.settings().await?;
        let everyone = everyone(draft)?;
        let most = match settings.recipient_limit {
            0 => MOST_RECIPIENTS,
            limit => limit as usize,
        };
        if everyone.len() > most {
            return Err(MailError::TooManyRecipients(most));
        }
        let mut readers = Vec::with_capacity(everyone.len());
        for email in &everyone {
            let password = options.password.is_some();
            readers.push(self.reader(email, &settings, password).await?);
        }
        saved = self.update_draft(&saved, draft).await?;
        let keys = self.address_keys(&draft.from)?;
        if draft.attach_key && !saved.attachments.iter().any(|f| f.mime_type == KEY_TYPE) {
            self.add_file(&mut saved, key_file(keys)?).await?;
        }
        let mut files = Vec::with_capacity(saved.attachments.len());
        for file in &saved.attachments {
            files.push((file, file_key(&file.key_packets, &keys.keys)?));
        }
        let mut parts = Vec::new();
        if readers.iter().any(|reader| reader.form == Form::Whole) {
            for file in &saved.attachments {
                parts.push(Part {
                    name: file.name.clone(),
                    mime_type: file.mime_type.clone(),
                    content_id: content_id(file),
                    content: self.stored_file(file, &keys.keys).await?,
                });
            }
        }
        let locked = readers.iter().any(|r| r.kind == PackageType::Password);
        let modulus = if locked {
            let modulus = self.api.modulus().await?;
            Some((modulus.modulus, modulus.modulus_id))
        } else {
            None
        };
        let letter = Letter {
            draft,
            keys,
            files,
            parts,
            password: options.password.as_ref(),
            modulus,
        };
        let packages = letter.packages(&readers)?;
        let id = &saved.about.id;
        let sent = self.api.send_draft(id, &packages, options.delivery).await?;
        Ok(sent.about.id)
    }
}

impl Mailbox {
    /// The key of someone's Proton account, or `None` if they have none. Fails
    /// if a mail to them couldn't be sent.
    pub async fn proton_key(&self, email: &str) -> Result<Option<PublicKey>, MailError> {
        if !is_address(email) {
            return Err(MailError::BadAddress(email.to_owned()));
        }
        let settings = self.settings().await?;
        let reader = self.reader(email, &settings, false).await?;
        Ok(reader.key.filter(|_| reader.kind == PackageType::Proton))
    }

    /// Sends a mail with one file, without a draft. It is kept with the sent
    /// ones. Its text must be plain.
    pub async fn send_directly(&self, draft: &Draft, file: FileForDraft) -> Result<(), MailError> {
        let settings = self.settings().await?;
        let mut readers = Vec::new();
        for email in everyone(draft)? {
            readers.push(self.reader(&email, &settings, false).await?);
        }
        let keys = self.address_keys(&draft.from)?;
        let sealed = seal_file(&file.content, keys.primary())?;
        let packets = BASE64.encode(&sealed.key_packets);
        let attached = Attachment {
            name: file.name.clone(),
            mime_type: file.mime_type.clone(),
            signature: Some(String::new()),
            ..Attachment::default()
        };
        let letter = Letter {
            draft,
            keys,
            files: vec![(&attached, file_key(&packets, &keys.keys)?)],
            parts: vec![Part {
                name: file.name.clone(),
                mime_type: file.mime_type.clone(),
                content_id: None,
                content: file.content,
            }],
            password: None,
            modulus: None,
        };
        let packages = letter.packages(&readers)?;
        let contents = [sealed.data_packet, sealed.key_packets, sealed.signature].concat();
        let content = self.content(draft).await?;
        let mail = DirectMail {
            to_list: content.to_list,
            cc_list: content.cc_list,
            bcc_list: content.bcc_list,
            subject: content.subject,
            sender: content.sender,
            body: content.body,
            mime_type: content.mime_type,
            attachments: [DirectFile {
                filename: file.name,
                mime_type: file.mime_type,
                contents: BASE64.encode(contents),
            }],
            flags: settings.sign.then_some(Flags::SIGN),
        };
        // Whoever is invited doesn't become a contact by that.
        let sent = self
            .api
            .send_mail_directly(&mail, &packets, &packages, false);
        Ok(sent.await?)
    }
}

fn key_file(keys: &AddressKeys) -> Result<FileForDraft, MailError> {
    let key = keys.primary().as_public_key();
    let print = fingerprint(key);
    Ok(FileForDraft {
        name: format!(
            "publickey - {} - 0x{}.asc",
            keys.email,
            print.get(..8).unwrap_or(&print)
        ),
        mime_type: KEY_TYPE.to_owned(),
        content_id: None,
        content: export_public_key(key)?.into(),
    })
}

impl Letter<'_> {
    /// One package for each form that is needed.
    fn packages(&self, readers: &[Reader]) -> Result<Vec<Package>, MailError> {
        let mut packages = Vec::new();
        for form in [Form::AsWritten, Form::Plain, Form::Whole] {
            let mut readers = readers.iter().filter(|reader| reader.form == form);
            let Some(first) = readers.next() else {
                continue;
            };
            let (mime_type, text) = self.text(form);
            let sealed = seal_mail(&text, self.keys.primary())?;
            let mut package = Package {
                mime_type: mime_type.to_owned(),
                body: sealed.body.clone(),
                ..Package::default()
            };
            for reader in std::iter::once(first).chain(readers) {
                let part = self.recipient(reader, &sealed)?;
                package.kind |= part.kind;
                package.addresses.insert(reader.email.clone(), part);
            }
            let open = PackageType::Clear as u8 | PackageType::ClearMime as u8;
            if package.kind & open != 0 {
                package.body_key = Some(sending_key(&sealed.key));
                if form != Form::Whole {
                    let keys = self.files.iter();
                    package.attachment_keys = keys
                        .map(|(file, key)| (file.id.clone(), sending_key(key)))
                        .collect();
                }
            }
            packages.push(package);
        }
        Ok(packages)
    }

    fn text(&self, form: Form) -> (&'static str, String) {
        let written = &self.draft.text;
        let plain = || {
            if self.draft.html {
                mime::plain(written)
            } else {
                written.clone()
            }
        };
        match form {
            Form::AsWritten if self.draft.html => ("text/html", written.clone()),
            Form::AsWritten => ("text/plain", written.clone()),
            Form::Plain => ("text/plain", plain()),
            Form::Whole => {
                let html = self.draft.html.then_some(written.as_str());
                ("multipart/mixed", mime::build(html, &plain(), &self.parts))
            }
        }
    }

    fn recipient(&self, reader: &Reader, sealed: &SealedMail) -> Result<Recipient, MailError> {
        let files_signed = self.files.iter().all(|(file, _)| file.signature.is_some());
        let mut part = Recipient {
            kind: reader.kind as u8,
            signature: u8::from(match reader.kind {
                PackageType::ClearMime | PackageType::PgpMime => reader.sign,
                _ => reader.sign && files_signed,
            }),
            ..Recipient::default()
        };
        let file_keys = |lock: &dyn Fn(&SessionKey) -> Result<String, MailError>| {
            let keys = self.files.iter();
            keys.map(|(file, key)| Ok((file.id.clone(), lock(key)?)))
                .collect::<Result<BTreeMap<AttachmentId, String>, MailError>>()
        };
        if let Some(key) = &reader.key {
            part.body_key_packet = Some(key_for_reader(&sealed.key, key)?);
            if reader.form != Form::Whole {
                part.attachment_key_packets = file_keys(&|file| Ok(key_for_reader(file, key)?))?;
            }
        } else if reader.kind == PackageType::Password
            && let (Some(password), Some((modulus, modulus_id))) = (self.password, &self.modulus)
        {
            let locked = lock_mail(&password.text, modulus)?;
            part.body_key_packet = Some(key_for_password(&sealed.key, &password.text)?);
            part.attachment_key_packets =
                file_keys(&|file| Ok(key_for_password(file, &password.text)?))?;
            part.token = Some(locked.token);
            part.enc_token = Some(locked.encrypted_token);
            part.auth = Some(PasswordCheck {
                version: SRP_VERSION,
                modulus_id: modulus_id.clone(),
                salt: locked.salt,
                verifier: locked.verifier,
            });
            part.password_hint = Some(password.hint.clone());
        }
        Ok(part)
    }
}

fn sending_key(key: &SessionKey) -> SendingKey {
    SendingKey {
        key: open_key(key),
        algorithm: "aes256".to_owned(),
    }
}
