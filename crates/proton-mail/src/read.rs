//! Opening mails and their files.

use bytes::Bytes;
use proton_api::{
    Attachment, AttachmentId, Flags, Header, Message, MessageId, Person, Unsubscribe, WholeMessage,
};
use proton_crypto::{PublicKey, Verification, decrypt_mail, file_key, open_file};

use crate::mime::{self, Part, Parts};
use crate::{MailError, Mailbox};

/// What a mail says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    /// HTML as it came: not safe to show without cleaning.
    Html(String),
    /// Plain text.
    Plain(String),
    /// It can't be opened, and why.
    Locked(String),
}

/// How safe a mail was on its way, and whether its sender is certain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Security {
    /// Whether nobody between the sender and the reader could read it. Proton
    /// can't read any mail once it is stored.
    pub end_to_end: bool,
    /// Whether the sender's signature is right.
    pub signature: Verification,
    /// Whether it was checked with a key that the user trusts.
    pub trusted: bool,
    /// Whether there was a key to check it with.
    pub checked: bool,
}

/// Which file of a mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileId {
    /// One that Proton keeps by itself.
    Stored(AttachmentId),
    /// One inside the encrypted mail, by its place.
    Inside(usize),
}

/// A file of a mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailFile {
    /// Which one.
    pub id: FileId,
    /// Its name.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// The kind of content.
    pub mime_type: String,
    /// How the text refers to it, for a picture in the text.
    pub content_id: Option<String>,
}

/// An open mail.
#[derive(Clone, Debug)]
pub struct OpenedMail {
    /// What lists show too. The subject is the real one.
    pub about: Message,
    /// What it says.
    pub text: Text,
    /// Its files.
    pub files: Vec<MailFile>,
    /// How safe it was.
    pub security: Security,
    /// Where answers go.
    pub reply_to: Vec<Person>,
    /// How to unsubscribe, for a mailing list.
    pub unsubscribe: Option<Unsubscribe>,
    /// Whether its sender still waits for a read receipt.
    pub wants_receipt: bool,
    /// The headers as they came.
    pub header: String,
    /// Whether the text runs from right to left.
    pub right_to_left: bool,
}

/// Whether the sender still waits for a read receipt. The flag for it is only
/// on the sender's own copy; to others, the header says it.
fn wants_receipt(flags: Flags, header: &Header) -> bool {
    let asked = header.get("Disposition-Notification-To");
    asked.is_some_and(|to| !to.trim().is_empty())
        && !flags.has(Flags::SENT)
        && !flags.has(Flags::RECEIPT_SENT)
}

/// The mail without its encryption.
struct Decrypted {
    text: Text,
    subject: Option<String>,
    parts: Vec<Part>,
    signature: Verification,
}

fn decrypted(
    mail: &WholeMessage,
    keys: &[proton_crypto::PrivateKey],
    senders: &[PublicKey],
) -> Result<Decrypted, MailError> {
    let opened = decrypt_mail(&mail.body, keys, senders)?;
    let mut mail_text = Decrypted {
        text: Text::Plain(String::new()),
        subject: None,
        parts: Vec::new(),
        signature: opened.verification,
    };
    if mail.mime_type.starts_with("multipart/") {
        let parts = mime::parse(&opened.value);
        let Parts {
            html,
            text,
            subject,
            files,
        } = parts.unwrap_or_default();
        mail_text.text = match html {
            Some(html) => Text::Html(html),
            None => Text::Plain(text.unwrap_or_default()),
        };
        mail_text.subject = subject;
        mail_text.parts = files;
        return Ok(mail_text);
    }
    let text = String::from_utf8_lossy(&opened.value).replace("\r\n", "\n");
    mail_text.text = if mail.mime_type == "text/plain" {
        Text::Plain(text)
    } else {
        Text::Html(text)
    };
    Ok(mail_text)
}

pub(crate) fn content_id(file: &Attachment) -> Option<String> {
    let id = file.headers.get("content-id")?;
    let id = id.trim().trim_start_matches('<').trim_end_matches('>');
    (!id.is_empty()).then(|| id.to_owned())
}

/// What there is to say about a stored file.
#[must_use]
pub fn file_of(file: &Attachment) -> MailFile {
    MailFile {
        id: FileId::Stored(file.id.clone()),
        name: file.name.clone(),
        size: file.size,
        mime_type: file.mime_type.clone(),
        content_id: content_id(file),
    }
}

/// The files that Proton keeps for a mail.
#[must_use]
pub fn files_of(mail: &WholeMessage) -> Vec<MailFile> {
    mail.attachments.iter().map(file_of).collect()
}

fn files(mail: &WholeMessage, parts: &[Part]) -> Vec<MailFile> {
    let inside = parts.iter().enumerate().map(|(at, part)| MailFile {
        id: FileId::Inside(at),
        name: part.name.clone(),
        size: part.content.len() as u64,
        mime_type: part.mime_type.clone(),
        content_id: part.content_id.clone(),
    });
    let mut files = files_of(mail);
    files.extend(inside);
    files
}

impl Mailbox {
    /// Opens a mail. It stays unread at Proton until it is marked.
    pub async fn open(&self, id: &MessageId) -> Result<OpenedMail, MailError> {
        let mut mail = self.api.message(id).await?;
        let keys = &self.address_keys(&mail.about.address_id)?.keys;
        let flags = mail.about.flags;
        let safe = flags.has(Flags::INTERNAL) || flags.has(Flags::END_TO_END);
        let (senders, trusted) = self.who_signs(&mail, safe).await;
        let checked = !senders.is_empty();
        let (text, subject, parts, signature) = match decrypted(&mail, keys, &senders) {
            Ok(open) => (open.text, open.subject, open.parts, open.signature),
            Err(error) => (
                Text::Locked(error.to_string()),
                None,
                Vec::new(),
                Verification::NotSigned,
            ),
        };
        // Proton shows "..." when the real subject is inside.
        if let Some(subject) = subject {
            mail.about.subject = subject;
        }
        Ok(OpenedMail {
            files: files(&mail, &parts),
            security: Security {
                end_to_end: flags.has(Flags::END_TO_END),
                signature,
                trusted,
                checked,
            },
            text,
            reply_to: mail.reply_tos,
            wants_receipt: wants_receipt(mail.about.flags, &mail.parsed_headers),
            unsubscribe: mail.unsubscribe_methods,
            header: mail.header,
            right_to_left: mail.right_to_left,
            about: mail.about,
        })
    }

    /// The keys that a mail should be signed with, and whether the user chose
    /// them. If they can't be read, the mail opens all the same and its
    /// signature counts as unknown.
    async fn who_signs(&self, mail: &WholeMessage, safe: bool) -> (Vec<PublicKey>, bool) {
        let sender = &mail.about.sender.address;
        let trusted = self.trusted_key(sender).await.ok().flatten();
        if let Some(trusted) = trusted
            && trusted.verified
            && !trusted.keys.is_empty()
        {
            return (trusted.keys, true);
        }
        // Others don't sign, and asking about them would only tell Proton more.
        if !safe {
            return (Vec::new(), false);
        }
        match self.sender_keys(sender).await {
            Ok(keys) => (keys, false),
            Err(error) => {
                tracing::debug!(%error, "can't read the sender's keys");
                (Vec::new(), false)
            }
        }
    }

    /// The content of a file. A wrong signature is only noted in the log, as
    /// the mail's own says who sent it.
    pub async fn file(&self, mail: &MessageId, file: &FileId) -> Result<Bytes, MailError> {
        let mail = self.api.message(mail).await?;
        let keys = &self.address_keys(&mail.about.address_id)?.keys;
        match file {
            FileId::Inside(at) => {
                let mut parts = decrypted(&mail, keys, &[])?.parts;
                if *at >= parts.len() {
                    return Err(MailError::NoFile);
                }
                Ok(parts.swap_remove(*at).content)
            }
            FileId::Stored(id) => {
                let stored = mail.attachments.iter().find(|file| &file.id == id);
                self.stored_file(stored.ok_or(MailError::NoFile)?, keys)
                    .await
            }
        }
    }

    pub(crate) async fn stored_file(
        &self,
        file: &Attachment,
        keys: &[proton_crypto::PrivateKey],
    ) -> Result<Bytes, MailError> {
        let key = file_key(&file.key_packets, keys)?;
        let packet = self.api.attachment(&file.id).await?;
        Ok(open_file(&packet, &key, None, &[])?.value.into())
    }

    /// The whole mail as a file that every mail program can open (`.eml`).
    pub async fn whole(&self, id: &MessageId) -> Result<String, MailError> {
        let mail = self.api.message(id).await?;
        let keys = &self.address_keys(&mail.about.address_id)?.keys;
        let open = decrypted(&mail, keys, &[])?;
        let mut parts = open.parts;
        for file in &mail.attachments {
            parts.push(Part {
                name: file.name.clone(),
                mime_type: file.mime_type.clone(),
                content_id: content_id(file),
                content: self.stored_file(file, keys).await?,
            });
        }
        let body = match &open.text {
            Text::Html(html) => mime::build(Some(html), &mime::plain(html), &parts),
            Text::Plain(text) | Text::Locked(text) => mime::build(None, text, &parts),
        };
        Ok(mime::whole(&mail.header, &body))
    }

    /// Tells Proton that a mail is phishing, which hands over its text, and
    /// moves it to spam.
    pub async fn report_phishing(&self, id: &MessageId) -> Result<(), MailError> {
        let mail = self.api.message(id).await?;
        let keys = &self.address_keys(&mail.about.address_id)?.keys;
        let (kind, text) = match decrypted(&mail, keys, &[])?.text {
            Text::Html(text) => ("text/html", text),
            Text::Plain(text) | Text::Locked(text) => ("text/plain", text),
        };
        self.api.report_phishing(id, kind, &text).await?;
        let spam = proton_api::LabelId::new(proton_api::folders::SPAM);
        for moved in self
            .api
            .label_messages(std::slice::from_ref(id), &spam)
            .await?
        {
            moved.result?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_is_for_someone_else_who_still_waits() {
        let header = |text: &str| -> Header { serde_json::from_str(text).expect("a header") };
        let asks = header(r#"{"Disposition-Notification-To": "ada@example.org"}"#);
        assert!(wants_receipt(Flags::RECEIVED, &asks));
        assert!(!wants_receipt(
            Flags::RECEIVED.with(Flags::RECEIPT_SENT, true),
            &asks
        ));
        assert!(!wants_receipt(
            Flags::RECEIVED.with(Flags::SENT, true),
            &asks
        ));
        assert!(!wants_receipt(Flags::RECEIVED, &header("{}")));
    }
}
