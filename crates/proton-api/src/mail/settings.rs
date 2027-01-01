//! The account's settings for mail.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::messages::Done;
use super::{or_default, yes};
use crate::{AddressId, ApiClient, ApiError};

/// An answer that Proton sends by itself. Only on paid plans.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AutoReply {
    /// When it starts (Unix time, or seconds in the day or week).
    pub start_time: i64,
    /// When it ends.
    pub end_time: i64,
    /// 0 once, 1 daily, 2 weekly, 3 monthly, 4 always.
    pub repeat: u8,
    /// The days, for a daily one.
    #[serde(deserialize_with = "or_default")]
    pub days_selected: Vec<u8>,
    /// What goes before the subject.
    #[serde(deserialize_with = "or_default")]
    pub subject: String,
    /// The answer (HTML).
    #[serde(deserialize_with = "or_default")]
    pub message: String,
    /// Whether it is on.
    #[serde(deserialize_with = "yes")]
    pub is_enabled: bool,
    /// The time zone, such as `Europe/Oslo`.
    #[serde(deserialize_with = "or_default")]
    pub zone: String,
}

/// The settings that an app needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[expect(clippy::struct_excessive_bools, reason = "they are Proton's fields")]
pub struct MailSettings {
    /// Whether to ask before pictures from elsewhere are loaded.
    #[serde(deserialize_with = "yes")]
    pub hide_remote_images: bool,
    /// Whether to ask before pictures in the mail are shown.
    #[serde(deserialize_with = "yes")]
    pub hide_embedded_images: bool,
    /// How pictures are fetched: 2 is set if Proton does it.
    #[serde(deserialize_with = "or_default")]
    pub image_proxy: u8,
    /// Whether to ask before opening a link.
    #[serde(deserialize_with = "yes")]
    pub confirm_link: bool,
    /// Whether Proton keeps mails together with their answers (0) or not (1).
    #[serde(deserialize_with = "or_default")]
    pub view_mode: u8,
    /// Whether people the user writes to become contacts.
    #[serde(deserialize_with = "yes")]
    pub auto_save_contacts: bool,
    /// `text/html` or `text/plain` for new mails.
    #[serde(rename = "DraftMIMEType", deserialize_with = "or_default")]
    pub draft_mime_type: String,
    /// Whether text runs from right to left in new mails.
    #[serde(deserialize_with = "yes")]
    pub right_to_left: bool,
    /// How long sending can be undone, in seconds.
    #[serde(deserialize_with = "or_default")]
    pub delay_send_seconds: u32,
    /// 0 if Proton's line under mails is off, 1 if on, 2 if it can't be off.
    #[serde(rename = "PMSignature", deserialize_with = "or_default")]
    pub proton_line: u8,
    /// That line, if Proton says what it is.
    #[serde(rename = "PMSignatureContent", deserialize_with = "or_default")]
    pub proton_line_text: String,
    /// Whether mails to people elsewhere are signed.
    #[serde(deserialize_with = "yes")]
    pub sign: bool,
    /// Whether the public key is attached.
    #[serde(deserialize_with = "yes")]
    pub attach_public_key: bool,
    /// 8 for PGP/Inline, 16 for PGP/MIME.
    #[serde(rename = "PGPScheme", deserialize_with = "or_default")]
    pub pgp_scheme: u8,
    /// Whether spam and trash are deleted after 30 days; `None` if never asked.
    #[serde(rename = "AutoDeleteSpamAndTrashDays")]
    pub auto_delete_days: Option<u32>,
    /// The automatic answer.
    #[serde(deserialize_with = "or_default")]
    pub auto_responder: AutoReply,
    /// The most recipients of one mail.
    #[serde(deserialize_with = "or_default")]
    pub recipient_limit: u32,
}

/// One setting to change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    /// Ask before pictures from elsewhere are loaded.
    HideRemoteImages(bool),
    /// Ask before pictures in the mail are shown.
    HideEmbeddedImages(bool),
    /// Have Proton fetch pictures, which hides who looks at them.
    ImageProxy(bool),
    /// Ask before opening a link.
    ConfirmLink(bool),
    /// Keep mails together with their answers.
    Conversations(bool),
    /// Make contacts of people the user writes to.
    AutoSaveContacts(bool),
    /// Write new mails as plain text.
    PlainText(bool),
    /// Write from right to left.
    RightToLeft(bool),
    /// How long sending can be undone: 0, 5, 10 or 20 seconds.
    UndoSeconds(u32),
    /// Proton's line under mails.
    ProtonLine(bool),
    /// Sign mails to people elsewhere.
    Sign(bool),
    /// Attach the public key.
    AttachPublicKey(bool),
    /// Use PGP/Inline instead of PGP/MIME.
    PgpInline(bool),
    /// Delete spam and trash after 30 days. Only on paid plans.
    AutoDelete(bool),
    /// The automatic answer. Only on paid plans.
    AutoReply(AutoReply),
}

impl Setting {
    /// The end of the path, and what is sent.
    fn call(&self) -> (&'static str, Value) {
        let number = |yes: &bool| u8::from(*yes);
        match self {
            Self::HideRemoteImages(yes) => (
                "hide-remote-images",
                json!({ "HideRemoteImages": number(yes) }),
            ),
            Self::HideEmbeddedImages(yes) => (
                "hide-embedded-images",
                json!({ "HideEmbeddedImages": number(yes) }),
            ),
            Self::ImageProxy(yes) => (
                "imageproxy",
                json!({ "ImageProxy": 2, "Action": number(yes) }),
            ),
            Self::ConfirmLink(yes) => ("confirmlink", json!({ "ConfirmLink": number(yes) })),
            Self::Conversations(yes) => ("viewmode", json!({ "ViewMode": number(&!yes) })),
            Self::AutoSaveContacts(yes) => {
                ("autocontacts", json!({ "AutoSaveContacts": number(yes) }))
            }
            Self::PlainText(yes) => {
                let kind = if *yes { "text/plain" } else { "text/html" };
                ("drafttype", json!({ "MIMEType": kind }))
            }
            Self::RightToLeft(yes) => ("righttoleft", json!({ "RightToLeft": number(yes) })),
            Self::UndoSeconds(seconds) => ("delaysend", json!({ "DelaySendSeconds": seconds })),
            Self::ProtonLine(yes) => ("pmsignature", json!({ "PMSignature": number(yes) })),
            Self::Sign(yes) => ("sign", json!({ "Sign": number(yes) })),
            Self::AttachPublicKey(yes) => {
                ("attachpublic", json!({ "AttachPublicKey": number(yes) }))
            }
            Self::PgpInline(yes) => {
                let scheme = if *yes { 8 } else { 16 };
                ("pgpscheme", json!({ "PGPScheme": scheme }))
            }
            Self::AutoDelete(yes) => {
                let days = if *yes { 30 } else { 0 };
                ("auto-delete-spam-and-trash-days", json!({ "Days": days }))
            }
            Self::AutoReply(reply) => ("autoresponder", json!({ "AutoResponder": reply })),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Settings {
    mail_settings: MailSettings,
}

impl ApiClient {
    /// `GET mail/v4/settings`.
    pub async fn mail_settings(&self) -> Result<MailSettings, ApiError> {
        let settings: Settings = self.get("mail/v4/settings").await?;
        Ok(settings.mail_settings)
    }

    /// `PUT mail/v4/settings/{…}`: changes one setting.
    pub async fn change_mail_setting(&self, setting: &Setting) -> Result<(), ApiError> {
        let (path, body) = setting.call();
        let path = format!("mail/v4/settings/{path}");
        let _: Done = self.put(&path, &body).await?;
        Ok(())
    }

    /// `PUT core/v4/addresses/{id}`: the name others see, and the signature
    /// (HTML).
    pub async fn change_address(
        &self,
        id: &AddressId,
        display_name: &str,
        signature: &str,
    ) -> Result<(), ApiError> {
        let body = json!({ "DisplayName": display_name, "Signature": signature });
        let _: Done = self.put(&format!("core/v4/addresses/{id}"), &body).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_sent_as_proton_wants_them() {
        for (setting, path, body) in [
            (
                Setting::Conversations(true),
                "viewmode",
                json!({ "ViewMode": 0 }),
            ),
            (
                Setting::PlainText(true),
                "drafttype",
                json!({ "MIMEType": "text/plain" }),
            ),
            (
                Setting::ImageProxy(false),
                "imageproxy",
                json!({ "ImageProxy": 2, "Action": 0 }),
            ),
            (
                Setting::PgpInline(false),
                "pgpscheme",
                json!({ "PGPScheme": 16 }),
            ),
        ] {
            assert_eq!(setting.call(), (path, body));
        }
    }

    #[test]
    fn settings_nobody_chose_are_read() {
        let settings: Settings = serde_json::from_value(json!({ "MailSettings": {
            "HideRemoteImages": 1, "ConfirmLink": 1, "DelaySendSeconds": 10,
            "DraftMIMEType": "text/html", "AutoDeleteSpamAndTrashDays": null,
            "PMSignature": 2, "AutoResponder": { "IsEnabled": false, "DaysSelected": [] },
        } }))
        .expect("reads");
        let settings = settings.mail_settings;
        assert!(settings.hide_remote_images && !settings.sign);
        assert_eq!((settings.proton_line, settings.auto_delete_days), (2, None));
    }
}
