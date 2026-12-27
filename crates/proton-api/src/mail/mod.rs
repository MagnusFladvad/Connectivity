//! Mail. The calls are those of Proton's web app (`WebClients`,
//! `packages/shared/lib/api`), and the shapes were compared with
//! `go-proton-api`, which Proton Mail Bridge uses.

mod attachments;
mod changes;
mod direct;
mod drafts;
mod filters;
mod labels;
mod messages;
mod newsletters;
mod settings;

use serde::{Deserialize, Deserializer};

pub use attachments::{Attachment, NewAttachment};
pub use changes::{MailChange, MailChanges};
pub use direct::{DirectFile, DirectMail};
pub use drafts::{
    Delivery, DraftAction, DraftContent, Package, PackageType, PasswordCheck, Recipient, SendingKey,
};
pub use filters::{Filter, SENDER_BLOCKED, SENDER_INBOX, SENDER_SPAM, SenderRule};
pub use labels::{Count, FolderSort, Label, LabelKind, folders};
pub use messages::{
    ActionResult, Flags, Header, HeaderValue, MESSAGES_PAGE, Message, MessageQuery, Person,
    Unsubscribe, UnsubscribeMail, WholeMessage,
};
pub use newsletters::{Newsletter, NewsletterMove, Newsletters};
pub use settings::{AutoReply, MailSettings, Setting};

/// A yes or no, which Proton sends as `true` or as 1.
#[derive(Deserialize)]
#[serde(untagged)]
enum YesNo {
    Bool(bool),
    Number(i64),
}

/// Reads a yes or no; a missing or empty one is no.
pub(crate) fn yes<'de, D: Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    Ok(match Option::<YesNo>::deserialize(from)? {
        Some(YesNo::Bool(yes)) => yes,
        Some(YesNo::Number(number)) => number != 0,
        None => false,
    })
}

/// Reads a value that may be `null` as its default.
pub(crate) fn or_default<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(from)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Read {
        #[serde(default, deserialize_with = "yes")]
        yes: bool,
        #[serde(default, deserialize_with = "or_default")]
        text: String,
    }

    #[test]
    fn numbers_and_nothing_are_read_as_proton_means_them() {
        for (json, expected) in [
            ("{}", (false, "")),
            (r#"{"yes":null,"text":null}"#, (false, "")),
            (r#"{"yes":1,"text":"a"}"#, (true, "a")),
            (r#"{"yes":0}"#, (false, "")),
            (r#"{"yes":true}"#, (true, "")),
        ] {
            let read: Read = serde_json::from_str(json).expect(json);
            assert_eq!((read.yes, &*read.text), expected, "{json}");
        }
    }
}
