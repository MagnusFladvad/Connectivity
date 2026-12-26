//! What changed in the account since the last look.

use serde::Deserialize;

use super::{Message, or_default};
use crate::{ApiClient, ApiError, EventId, MessageId};

/// A mail that changed.
#[derive(Clone, Debug, Deserialize)]
pub struct MailChange {
    /// Which mail.
    #[serde(rename = "ID")]
    pub id: MessageId,
    /// 0 deleted, 1 new, 2 changed, 3 moved or marked.
    #[serde(rename = "Action")]
    action: u8,
    /// The mail now, unless it is gone.
    #[serde(rename = "Message", default)]
    pub message: Option<Message>,
}

impl MailChange {
    /// Whether the mail is new.
    #[must_use]
    pub fn is_new(&self) -> bool {
        self.action == 1
    }

    /// Whether the mail is gone.
    #[must_use]
    pub fn is_deleted(&self) -> bool {
        self.action == 0
    }
}

/// What changed.
#[derive(Clone, Debug, Default)]
pub struct MailChanges {
    /// Where to go on next time.
    pub next: Option<EventId>,
    /// Whether there is more to ask for at once.
    pub more: bool,
    /// Whether so much changed that everything must be read again.
    pub read_again: bool,
    /// The mails that changed.
    pub messages: Vec<MailChange>,
    /// Whether folders, labels or settings changed.
    pub others: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Latest {
    #[serde(rename = "EventID")]
    event_id: EventId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Events {
    #[serde(rename = "EventID")]
    event_id: EventId,
    #[serde(default, deserialize_with = "or_default")]
    refresh: u8,
    #[serde(default, deserialize_with = "super::yes")]
    more: bool,
    #[serde(default, deserialize_with = "or_default")]
    messages: Vec<MailChange>,
    labels: Option<Vec<serde::de::IgnoredAny>>,
    mail_settings: Option<serde::de::IgnoredAny>,
    addresses: Option<Vec<serde::de::IgnoredAny>>,
}

impl ApiClient {
    /// `GET core/v4/events/latest`: where the account's changes are now.
    pub async fn latest_event(&self) -> Result<EventId, ApiError> {
        Ok(self.get::<Latest>("core/v4/events/latest").await?.event_id)
    }

    /// `GET core/v5/events/{id}`: what changed since.
    pub async fn mail_changes(&self, since: &EventId) -> Result<MailChanges, ApiError> {
        let events: Events = self.get(&format!("core/v5/events/{since}")).await?;
        Ok(events.into())
    }
}

impl From<Events> for MailChanges {
    fn from(events: Events) -> Self {
        Self {
            next: Some(events.event_id),
            more: events.more,
            // Bit 0 is mail; Proton sets every bit for everything.
            read_again: events.refresh & 1 != 0,
            messages: events.messages,
            others: events.labels.is_some_and(|labels| !labels.is_empty())
                || events.addresses.is_some_and(|all| !all.is_empty())
                || events.mail_settings.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(events: serde_json::Value) -> MailChanges {
        let events: Events = serde_json::from_value(events).expect("reads");
        events.into()
    }

    #[test]
    fn changes_say_what_to_read_again() {
        let quiet = read(json!({ "EventID": "a", "Refresh": 0, "More": 0 }));
        assert!(!quiet.more && !quiet.read_again && !quiet.others);
        let busy = read(json!({
            "EventID": "b", "Refresh": 255, "More": 1,
            "Messages": [
                { "ID": "m", "Action": 1, "Message": { "ID": "m", "Unread": 1 } },
                { "ID": "n", "Action": 0 },
            ],
            "Labels": [{ "ID": "l", "Action": 2 }],
        }));
        assert!(busy.more && busy.read_again && busy.others);
        assert!(busy.messages[0].is_new() && busy.messages[1].is_deleted());
    }
}
