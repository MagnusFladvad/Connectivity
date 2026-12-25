//! Writing and sending.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::messages::Done;
use super::{Flags, Person, WholeMessage};
use crate::{AddressId, ApiClient, ApiError, AttachmentId, MessageId};

/// What a new draft is, compared to the mail it was started from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftAction {
    /// An answer to the sender.
    Reply,
    /// An answer to everyone.
    ReplyAll,
    /// The mail for someone else.
    Forward,
}

/// A draft as it is saved. The text is encrypted to the address it goes from.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct DraftContent {
    /// Who it is to.
    pub to_list: Vec<Person>,
    /// Who gets a copy.
    #[serde(rename = "CCList")]
    pub cc_list: Vec<Person>,
    /// Who gets a copy without the others knowing.
    #[serde(rename = "BCCList")]
    pub bcc_list: Vec<Person>,
    /// The subject.
    pub subject: String,
    /// Who it is from.
    pub sender: Person,
    /// The address it goes from.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
    /// The text (armored).
    pub body: String,
    /// `text/html` or `text/plain`.
    #[serde(rename = "MIMEType")]
    pub mime_type: String,
    /// Whether it asks for a receipt or brings the public key.
    pub flags: Flags,
    /// 1 if the text runs from right to left.
    pub right_to_left: u8,
    /// Always 0.
    pub unread: u8,
}

/// How a mail goes to one recipient. The numbers can be added up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PackageType {
    /// Encrypted, to a Proton account.
    Proton = 1,
    /// Encrypted with a password, to be read on Proton's page.
    Password = 2,
    /// Unencrypted once it leaves Proton.
    Clear = 4,
    /// Encrypted text to someone who uses PGP elsewhere.
    PgpInline = 8,
    /// An encrypted mail with everything in it, to someone who uses PGP.
    PgpMime = 16,
    /// Unencrypted but signed.
    ClearMime = 32,
}

/// A key that Proton gets, to send a mail unencrypted.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SendingKey {
    /// The key (base64).
    pub key: String,
    /// `aes256`.
    pub algorithm: String,
}

/// Lets Proton check a reader's password without knowing it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PasswordCheck {
    /// Always 4.
    pub version: u8,
    /// Which modulus was used.
    #[serde(rename = "ModulusID")]
    pub modulus_id: String,
    /// Base64.
    pub salt: String,
    /// Base64.
    pub verifier: String,
}

/// What one recipient gets.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Recipient {
    /// A [`PackageType`].
    #[serde(rename = "Type")]
    pub kind: u8,
    /// 1 if the files, or a signed mail, are signed.
    pub signature: u8,
    /// The key of the text, for this recipient (base64).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_key_packet: Option<String>,
    /// The keys of the files, for this recipient (base64).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachment_key_packets: BTreeMap<AttachmentId, String>,
    /// For a reader with a password: something random…
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// … and the same, encrypted with the password (armored).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enc_token: Option<String>,
    /// How Proton checks the password.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<PasswordCheck>,
    /// What helps the reader to remember the password.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password_hint: Option<String>,
}

/// The mail in one form, for the recipients that get this form.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Package {
    /// Who gets it, by address.
    pub addresses: BTreeMap<String, Recipient>,
    /// `text/html`, `text/plain` or `multipart/mixed`.
    #[serde(rename = "MIMEType")]
    pub mime_type: String,
    /// The types of all recipients, added up.
    #[serde(rename = "Type")]
    pub kind: u8,
    /// The encrypted text (base64).
    pub body: String,
    /// The key of the text, if it goes unencrypted to someone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_key: Option<SendingKey>,
    /// The keys of the files, likewise.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachment_keys: BTreeMap<AttachmentId, SendingKey>,
}

/// When a mail goes out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delivery {
    /// Proton waits this many seconds, in which sending can be undone.
    pub undo_seconds: u32,
    /// The time it is sent (Unix time), for later. Only on paid plans.
    pub at: Option<i64>,
    /// It deletes itself after this many seconds.
    pub expires_in: Option<u32>,
    /// Whether new recipients become contacts; `None` for the user's setting.
    pub save_contacts: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Saved {
    message: WholeMessage,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Sent {
    sent: WholeMessage,
}

impl ApiClient {
    /// `POST mail/v4/messages`: a new draft. For an answer or a forwarded mail
    /// `parent` says which it was started from; `keys` then has the keys of the
    /// files that come along, encrypted to the address.
    pub async fn create_draft(
        &self,
        content: &DraftContent,
        parent: Option<(&MessageId, DraftAction)>,
        keys: &BTreeMap<AttachmentId, String>,
    ) -> Result<WholeMessage, ApiError> {
        let mut body = json!({ "Message": content, "AttachmentKeyPackets": keys });
        if let Some((parent, action)) = parent {
            body["ParentID"] = json!(parent);
            body["Action"] = json!(match action {
                DraftAction::Reply => 0,
                DraftAction::ReplyAll => 1,
                DraftAction::Forward => 2,
            });
        }
        let saved: Saved = self.post("mail/v4/messages", &body).await?;
        Ok(saved.message)
    }

    /// `PUT mail/v4/messages/{id}`. If the draft goes from another address
    /// now, `keys` has the keys of its files, encrypted to that one.
    pub async fn update_draft(
        &self,
        id: &MessageId,
        content: &DraftContent,
        keys: &BTreeMap<AttachmentId, String>,
    ) -> Result<WholeMessage, ApiError> {
        let body = json!({ "Message": content, "AttachmentKeyPackets": keys });
        let saved: Saved = self.put(&format!("mail/v4/messages/{id}"), &body).await?;
        Ok(saved.message)
    }

    /// `POST mail/v4/messages/{id}`: sends a draft.
    pub async fn send_draft(
        &self,
        id: &MessageId,
        packages: &[Package],
        delivery: Delivery,
    ) -> Result<WholeMessage, ApiError> {
        let sent: Sent = self
            .post(
                &format!("mail/v4/messages/{id}"),
                &sending(packages, delivery),
            )
            .await?;
        Ok(sent.sent)
    }

    /// `POST mail/v4/messages/{id}/cancel_send`: makes a mail that hasn't gone
    /// out yet a draft again.
    pub async fn cancel_sending(&self, id: &MessageId) -> Result<(), ApiError> {
        let path = format!("mail/v4/messages/{id}/cancel_send");
        let _: Done = self.post(&path, &json!({})).await?;
        Ok(())
    }
}

fn sending(packages: &[Package], delivery: Delivery) -> serde_json::Value {
    let mut body = json!({ "Packages": packages });
    if let Some(at) = delivery.at {
        body["DeliveryTime"] = json!(at);
    } else if delivery.undo_seconds > 0 {
        body["DelaySeconds"] = json!(delivery.undo_seconds);
    }
    // Proton doesn't let a mail do both.
    if let Some(seconds) = delivery.expires_in.filter(|_| delivery.at.is_none()) {
        body["ExpiresIn"] = json!(seconds);
    }
    if let Some(save) = delivery.save_contacts {
        body["AutoSaveContacts"] = json!(u8::from(save));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_has_only_what_its_recipients_need() {
        let mut package = Package {
            mime_type: "text/html".to_owned(),
            kind: PackageType::Proton as u8,
            body: "Ym9keQ==".to_owned(),
            ..Package::default()
        };
        package.addresses.insert(
            "a@example.org".to_owned(),
            Recipient {
                kind: PackageType::Proton as u8,
                signature: 1,
                body_key_packet: Some("a2V5".to_owned()),
                ..Recipient::default()
            },
        );
        assert_eq!(
            sending(
                &[package],
                Delivery {
                    undo_seconds: 10,
                    expires_in: Some(60),
                    ..Delivery::default()
                }
            ),
            json!({
                "Packages": [{
                    "Addresses": { "a@example.org": {
                        "Type": 1, "Signature": 1, "BodyKeyPacket": "a2V5"
                    } },
                    "MIMEType": "text/html", "Type": 1, "Body": "Ym9keQ=="
                }],
                "DelaySeconds": 10,
                "ExpiresIn": 60
            })
        );
    }

    #[test]
    fn a_mail_for_later_is_not_also_delayed() {
        let later = Delivery {
            undo_seconds: 10,
            at: Some(9),
            expires_in: Some(60),
            save_contacts: Some(false),
        };
        assert_eq!(
            sending(&[], later),
            json!({ "Packages": [], "DeliveryTime": 9, "AutoSaveContacts": 0 })
        );
    }
}
