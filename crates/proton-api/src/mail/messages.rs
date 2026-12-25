//! Listing, reading and sorting mails.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Attachment, or_default, yes};
use crate::account::query_escape;
use crate::error::{ErrorBody, code};
use crate::{AddressId, ApiClient, ApiError, ConversationId, LabelId, MessageId, NewsletterId};

/// The most mails in one answer. Proton's own apps ask for 50 to 200.
pub const MESSAGES_PAGE: usize = 50;
/// The most mails in one change, as in Proton's web app.
const CHANGE_AT_ONCE: usize = 100;

/// Somebody in a mail.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Person {
    /// The name; empty if there is none.
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    /// The email address.
    #[serde(default, deserialize_with = "or_default")]
    pub address: String,
    /// Whether Proton itself sent it (the "Official" badge).
    #[serde(default, deserialize_with = "yes", skip_serializing)]
    pub is_proton: bool,
}

/// What Proton knows about a mail (`Flags`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Flags(pub u64);

impl Flags {
    /// It was received.
    pub const RECEIVED: Self = Self(1);
    /// It was sent.
    pub const SENT: Self = Self(1 << 1);
    /// It went from one Proton account to another.
    pub const INTERNAL: Self = Self(1 << 2);
    /// It was encrypted all the way.
    pub const END_TO_END: Self = Self(1 << 3);
    /// A read receipt was sent for it.
    pub const RECEIPT_SENT: Self = Self(1 << 11);
    /// The sender asks for a read receipt.
    pub const RECEIPT_WANTED: Self = Self(1 << 16);
    /// The sender's public key is attached.
    pub const PUBLIC_KEY: Self = Self(1 << 17);
    /// It is signed for readers elsewhere.
    pub const SIGN: Self = Self(1 << 18);
    /// The user unsubscribed from its sender.
    pub const UNSUBSCRIBED: Self = Self(1 << 19);
    /// It will be sent later.
    pub const SCHEDULED: Self = Self(1 << 20);
    /// The sender's domain says that it isn't from there.
    pub const DMARC_FAIL: Self = Self(1 << 26);
    /// Proton takes it for phishing.
    pub const PHISHING: Self = Self(1 << 30);
    /// Proton finds it suspicious.
    pub const SUSPICIOUS: Self = Self(1 << 33);

    /// Whether all of `flags` are set.
    #[must_use]
    pub fn has(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }

    /// With `flags` set, or not.
    #[must_use]
    pub fn with(self, flags: Self, set: bool) -> Self {
        Self(if set {
            self.0 | flags.0
        } else {
            self.0 & !flags.0
        })
    }
}

/// A mail in a list: everything but its text.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[expect(clippy::struct_excessive_bools, reason = "they are Proton's fields")]
pub struct Message {
    /// Which one.
    #[serde(rename = "ID")]
    pub id: MessageId,
    /// The mails it belongs with.
    #[serde(rename = "ConversationID")]
    pub conversation_id: ConversationId,
    /// The address it came to or goes from.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
    /// The folders and labels it is in.
    #[serde(rename = "LabelIDs", deserialize_with = "or_default")]
    pub label_ids: Vec<LabelId>,
    /// The subject.
    #[serde(deserialize_with = "or_default")]
    pub subject: String,
    /// Who sent it.
    #[serde(deserialize_with = "or_default")]
    pub sender: Person,
    /// Who it is to.
    #[serde(deserialize_with = "or_default")]
    pub to_list: Vec<Person>,
    /// Who gets a copy.
    #[serde(rename = "CCList", deserialize_with = "or_default")]
    pub cc_list: Vec<Person>,
    /// Who gets a copy without the others knowing.
    #[serde(rename = "BCCList", deserialize_with = "or_default")]
    pub bcc_list: Vec<Person>,
    /// When it was sent (Unix time).
    pub time: i64,
    /// Its size in bytes.
    pub size: u64,
    /// Whether it is unread.
    #[serde(deserialize_with = "yes")]
    pub unread: bool,
    /// Whether the user answered it.
    #[serde(deserialize_with = "yes")]
    pub is_replied: bool,
    /// Whether the user answered everyone.
    #[serde(deserialize_with = "yes")]
    pub is_replied_all: bool,
    /// Whether the user forwarded it.
    #[serde(deserialize_with = "yes")]
    pub is_forwarded: bool,
    /// How many files it has.
    pub num_attachments: u32,
    /// When it deletes itself (Unix time); 0 for never.
    #[serde(deserialize_with = "or_default")]
    pub expiration_time: i64,
    /// Until when it is snoozed (Unix time); 0 if it isn't.
    #[serde(deserialize_with = "or_default")]
    pub snooze_time: i64,
    /// What else Proton knows.
    pub flags: Flags,
    /// The newsletter it is an issue of.
    #[serde(rename = "NewsletterSubscriptionID")]
    pub newsletter_id: Option<NewsletterId>,
}

/// One value of a header, or several with the same name.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum HeaderValue {
    /// It is there once.
    One(String),
    /// It is there several times.
    Several(Vec<String>),
}

impl HeaderValue {
    /// The first value.
    #[must_use]
    pub fn first(&self) -> &str {
        match self {
            Self::One(value) => value,
            Self::Several(values) => values.first().map_or("", String::as_str),
        }
    }
}

/// The headers by name (`ParsedHeaders`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(transparent)]
pub struct Header(BTreeMap<String, HeaderValue>);

impl Header {
    /// The header with this name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|(is, _)| is.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.first())
    }
}

/// An email that unsubscribes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct UnsubscribeMail {
    /// Its subject.
    #[serde(deserialize_with = "or_default")]
    pub subject: String,
    /// Its text.
    #[serde(deserialize_with = "or_default")]
    pub body: String,
    /// Who it goes to.
    #[serde(deserialize_with = "or_default")]
    pub to_list: Vec<String>,
}

/// The ways to unsubscribe from a mailing list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Unsubscribe {
    /// Set if Proton can do it with one call.
    pub one_click: Option<String>,
    /// An email to send.
    pub mailto: Option<UnsubscribeMail>,
    /// A web page to open.
    pub http_client: Option<String>,
}

/// A whole mail, still encrypted.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct WholeMessage {
    /// What lists show too.
    #[serde(flatten)]
    pub about: Message,
    /// The text, encrypted to the address (armored).
    #[serde(deserialize_with = "or_default")]
    pub body: String,
    /// What the text is: `text/html`, `text/plain`, or `multipart/mixed` for a
    /// PGP/MIME mail, which has its files inside.
    #[serde(rename = "MIMEType", deserialize_with = "or_default")]
    pub mime_type: String,
    /// The headers as they came.
    #[serde(deserialize_with = "or_default")]
    pub header: String,
    /// The same by name.
    #[serde(deserialize_with = "or_default")]
    pub parsed_headers: Header,
    /// The files.
    #[serde(deserialize_with = "or_default")]
    pub attachments: Vec<Attachment>,
    /// Where answers go.
    #[serde(deserialize_with = "or_default")]
    pub reply_tos: Vec<Person>,
    /// How to unsubscribe, for a mailing list.
    pub unsubscribe_methods: Option<Unsubscribe>,
    /// Whether the text runs from right to left.
    #[serde(deserialize_with = "yes")]
    pub right_to_left: bool,
}

/// Which mails to list. What is `None` doesn't matter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageQuery {
    /// In this folder or label.
    pub label: Option<LabelId>,
    /// The page, from 0.
    pub page: usize,
    /// How many mails a page has; 0 for [`MESSAGES_PAGE`].
    pub page_size: usize,
    /// Oldest first.
    pub oldest_first: bool,
    /// From this time on (Unix time).
    pub begin: Option<i64>,
    /// Up to this time (Unix time).
    pub end: Option<i64>,
    /// These words in the subject or the people. Proton can't see the text.
    pub keyword: Option<String>,
    /// From someone with this in the name or address.
    pub from: Option<String>,
    /// To someone with this in the name or address.
    pub to: Option<String>,
    /// These words in the subject.
    pub subject: Option<String>,
    /// With files, or without.
    pub attachments: Option<bool>,
    /// Starred, or not.
    pub starred: Option<bool>,
    /// Unread, or read.
    pub unread: Option<bool>,
    /// To or from this address of the account.
    pub address: Option<AddressId>,
    /// From this newsletter.
    pub newsletter: Option<NewsletterId>,
    /// Only the mail with this ID.
    pub id: Option<MessageId>,
}

impl MessageQuery {
    fn path(&self) -> String {
        let size = match self.page_size {
            0 => MESSAGES_PAGE,
            size => size,
        };
        let mut path = format!(
            "mail/v4/messages?Page={}&PageSize={size}&Limit={size}&Sort=Time&Desc={}",
            self.page,
            u8::from(!self.oldest_first)
        );
        let mut add = |name: &str, value: Option<String>| {
            if let Some(value) = value {
                path.push('&');
                path.push_str(name);
                path.push('=');
                path.push_str(&query_escape(&value));
            }
        };
        let text = |value: &Option<String>| value.clone().filter(|text| !text.trim().is_empty());
        let yes = |value: Option<bool>| value.map(|yes| u8::from(yes).to_string());
        add("LabelID", self.label.as_ref().map(ToString::to_string));
        add("Begin", self.begin.map(|time| time.to_string()));
        add("End", self.end.map(|time| time.to_string()));
        add("Keyword", text(&self.keyword));
        add("From", text(&self.from));
        add("Recipients", text(&self.to));
        add("Subject", text(&self.subject));
        add("Attachments", yes(self.attachments));
        add("Starred", yes(self.starred));
        add("Unread", yes(self.unread));
        add("AddressID", self.address.as_ref().map(ToString::to_string));
        add(
            "NewsletterSubscriptionID[]",
            self.newsletter.as_ref().map(ToString::to_string),
        );
        add("ID", self.id.as_ref().map(ToString::to_string));
        path.replace(
            "NewsletterSubscriptionID[]",
            "NewsletterSubscriptionID%5B%5D",
        )
    }
}

/// What happened to one mail of a change.
#[derive(Debug)]
pub struct ActionResult {
    /// Which mail.
    pub id: MessageId,
    /// Whether it worked.
    pub result: Result<(), ApiError>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Messages {
    #[serde(default)]
    total: usize,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OneMessage {
    message: WholeMessage,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Conversation {
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct OneResponse {
    #[serde(rename = "ID")]
    id: MessageId,
    #[serde(rename = "Response")]
    response: ErrorBody,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Responses {
    #[serde(default, deserialize_with = "or_default")]
    responses: Vec<OneResponse>,
}

/// Nothing of interest in the answer.
#[derive(Deserialize)]
pub(crate) struct Done {}

impl ApiClient {
    /// `GET mail/v4/messages`: one page, and how many there are in all.
    pub async fn messages(&self, query: &MessageQuery) -> Result<(Vec<Message>, usize), ApiError> {
        let listed: Messages = self.get(&query.path()).await?;
        Ok((listed.messages, listed.total))
    }

    /// `GET mail/v4/messages/{id}`.
    pub async fn message(&self, id: &MessageId) -> Result<WholeMessage, ApiError> {
        let one: OneMessage = self.get(&format!("mail/v4/messages/{id}")).await?;
        Ok(one.message)
    }

    /// `GET mail/v4/conversations/{id}`: its mails, oldest first, without text.
    pub async fn conversation(&self, id: &ConversationId) -> Result<Vec<Message>, ApiError> {
        let one: Conversation = self.get(&format!("mail/v4/conversations/{id}")).await?;
        Ok(one.messages)
    }

    /// `PUT mail/v4/messages/read` or `…/unread`.
    pub async fn mark_messages(
        &self,
        ids: &[MessageId],
        read: bool,
    ) -> Result<Vec<ActionResult>, ApiError> {
        let path = if read {
            "mail/v4/messages/read"
        } else {
            "mail/v4/messages/unread"
        };
        self.change(path, ids, |ids| json!({ "IDs": ids })).await
    }

    /// `PUT mail/v4/messages/label`: adds a label, or moves to a folder. Mails
    /// leave the folder they were in.
    pub async fn label_messages(
        &self,
        ids: &[MessageId],
        label: &LabelId,
    ) -> Result<Vec<ActionResult>, ApiError> {
        self.change(
            "mail/v4/messages/label",
            ids,
            |ids| json!({ "LabelID": label, "IDs": ids }),
        )
        .await
    }

    /// `PUT mail/v4/messages/unlabel`.
    pub async fn unlabel_messages(
        &self,
        ids: &[MessageId],
        label: &LabelId,
    ) -> Result<Vec<ActionResult>, ApiError> {
        self.change(
            "mail/v4/messages/unlabel",
            ids,
            |ids| json!({ "LabelID": label, "IDs": ids }),
        )
        .await
    }

    /// `PUT mail/v4/messages/delete`: for good. Proton only does it in the
    /// folder the mails are in: the trash, spam or drafts.
    pub async fn delete_messages(
        &self,
        ids: &[MessageId],
        folder: &LabelId,
    ) -> Result<Vec<ActionResult>, ApiError> {
        self.change(
            "mail/v4/messages/delete",
            ids,
            |ids| json!({ "IDs": ids, "CurrentLabelID": folder }),
        )
        .await
    }

    /// `PUT mail/v4/messages/expire`: when mails delete themselves (Unix time);
    /// `None` for never.
    pub async fn expire_messages(
        &self,
        ids: &[MessageId],
        time: Option<i64>,
    ) -> Result<Vec<ActionResult>, ApiError> {
        self.change(
            "mail/v4/messages/expire",
            ids,
            |ids| json!({ "IDs": ids, "ExpirationTime": time }),
        )
        .await
    }

    /// `PUT mail/v4/conversations/snooze`: out of the inbox until `time` (Unix
    /// time). Only on paid plans, and only whole conversations.
    pub async fn snooze(&self, id: &ConversationId, time: i64) -> Result<(), ApiError> {
        let body = json!({ "IDs": [id], "SnoozeTime": time });
        let _: Done = self.put("mail/v4/conversations/snooze", &body).await?;
        Ok(())
    }

    /// `PUT mail/v4/conversations/unsnooze`.
    pub async fn unsnooze(&self, id: &ConversationId) -> Result<(), ApiError> {
        let body = json!({ "IDs": [id] });
        let _: Done = self.put("mail/v4/conversations/unsnooze", &body).await?;
        Ok(())
    }

    /// `POST mail/v4/messages/{id}/receipt`: tells the sender that it was read.
    pub async fn send_receipt(&self, id: &MessageId) -> Result<(), ApiError> {
        let path = format!("mail/v4/messages/{id}/receipt");
        let _: Done = self.post(&path, &json!({})).await?;
        Ok(())
    }

    /// `PUT mail/v4/messages/{id}/mark/ham`: it is no phishing, whatever Proton
    /// thinks.
    pub async fn mark_safe(&self, id: &MessageId) -> Result<(), ApiError> {
        let path = format!("mail/v4/messages/{id}/mark/ham");
        let _: Done = self.put(&path, &json!({})).await?;
        Ok(())
    }

    /// `POST mail/v4/messages/{id}/unsubscribe`: for lists with
    /// [`Unsubscribe::one_click`].
    pub async fn unsubscribe(&self, id: &MessageId) -> Result<(), ApiError> {
        let path = format!("mail/v4/messages/{id}/unsubscribe");
        let _: Done = self.post(&path, &json!({})).await?;
        Ok(())
    }

    /// `PUT mail/v4/messages/mark/unsubscribed`: notes that the user
    /// unsubscribed in another way.
    pub async fn mark_unsubscribed(&self, id: &MessageId) -> Result<(), ApiError> {
        let _: Done = self
            .put(
                "mail/v4/messages/mark/unsubscribed",
                &json!({ "IDs": [id] }),
            )
            .await?;
        Ok(())
    }

    /// `POST core/v4/reports/phishing`: gives Proton the decrypted text of a
    /// mail to look at.
    pub async fn report_phishing(
        &self,
        id: &MessageId,
        mime_type: &str,
        body: &str,
    ) -> Result<(), ApiError> {
        let report = json!({ "MessageID": id, "MIMEType": mime_type, "Body": body });
        let _: Done = self.post("core/v4/reports/phishing", &report).await?;
        Ok(())
    }

    /// `GET core/v4/images?Url=…`: a picture that a mail links to, fetched by
    /// Proton, so that the sender doesn't see who opened it.
    pub async fn remote_image(&self, url: &str) -> Result<bytes::Bytes, ApiError> {
        let url = query_escape(url);
        self.fetch(&format!("core/v4/images?Url={url}&DryRun=0"))
            .await
    }

    /// The same change to many mails, as many at once as Proton takes.
    async fn change(
        &self,
        path: &str,
        ids: &[MessageId],
        body: impl Fn(&[MessageId]) -> serde_json::Value,
    ) -> Result<Vec<ActionResult>, ApiError> {
        let mut results = Vec::with_capacity(ids.len());
        for ids in ids.chunks(CHANGE_AT_ONCE) {
            let answer: Responses = self.put(path, &body(ids)).await?;
            results.extend(answer.responses.into_iter().map(|one| ActionResult {
                id: one.id,
                result: settled(one.response),
            }));
        }
        Ok(results)
    }
}

fn settled(response: ErrorBody) -> Result<(), ApiError> {
    if code::is_ok(response.code) && response.error.is_empty() {
        return Ok(());
    }
    Err(ApiError::Api {
        status: 200,
        code: response.code,
        message: response.error,
        details: response.details,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_matters_is_asked() {
        let plain = MessageQuery {
            label: Some(LabelId::new("0")),
            ..MessageQuery::default()
        };
        assert_eq!(
            plain.path(),
            "mail/v4/messages?Page=0&PageSize=50&Limit=50&Sort=Time&Desc=1&LabelID=0"
        );
        let search = MessageQuery {
            page: 2,
            page_size: 5,
            oldest_first: true,
            keyword: Some("two words&more".to_owned()),
            subject: Some("  ".to_owned()),
            unread: Some(true),
            attachments: Some(false),
            newsletter: Some(NewsletterId::new("n==")),
            ..MessageQuery::default()
        };
        assert_eq!(
            search.path(),
            "mail/v4/messages?Page=2&PageSize=5&Limit=5&Sort=Time&Desc=0\
             &Keyword=two%20words%26more&Attachments=0&Unread=1\
             &NewsletterSubscriptionID%5B%5D=n%3d%3d"
        );
    }

    #[test]
    fn a_mail_is_read_whatever_is_missing() {
        let whole: OneMessage = serde_json::from_value(json!({
            "Code": 1000,
            "Message": {
                "ID": "m", "ConversationID": "c", "Subject": "Hello", "Unread": 1,
                "Sender": { "Name": "A", "Address": "a@example.org", "IsProton": 0 },
                "ToList": [], "CCList": null, "Time": 5, "Flags": 8_589_934_597_u64,
                "LabelIDs": ["0", "5"], "ExpirationTime": null,
                "Body": "x", "MIMEType": "text/plain",
                "ParsedHeaders": { "Subject": "Hello", "Received": ["one", "two"] },
                "UnsubscribeMethods": { "OneClick": "OneClick" },
            }
        }))
        .expect("reads");
        let message = whole.message;
        assert!(message.about.unread);
        assert!(message.about.flags.has(Flags::RECEIVED));
        assert!(message.about.flags.has(Flags::SUSPICIOUS));
        assert!(!message.about.flags.has(Flags::SENT));
        assert_eq!(message.parsed_headers.get("received"), Some("one"));
        assert!(
            message
                .unsubscribe_methods
                .is_some_and(|m| m.one_click.is_some())
        );
        assert!(message.attachments.is_empty());
    }

    #[test]
    fn flags_are_set_and_cleared() {
        let flags = Flags::SENT.with(Flags::RECEIPT_WANTED, true);
        assert!(flags.has(Flags::RECEIPT_WANTED) && flags.has(Flags::SENT));
        assert_eq!(flags.with(Flags::RECEIPT_WANTED, false), Flags::SENT);
    }
}
