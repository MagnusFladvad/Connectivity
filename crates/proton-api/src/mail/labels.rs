//! Folders and labels.

use serde::Deserialize;
use serde_json::json;

use super::messages::Done;
use super::{or_default, yes};
use crate::{ApiClient, ApiError, LabelId};

/// The built-in folders and labels (`MAILBOX_LABEL_IDS`).
pub mod folders {
    /// New mail.
    pub const INBOX: &str = "0";
    /// Every draft, wherever it is.
    pub const ALL_DRAFTS: &str = "1";
    /// Every sent mail, wherever it is.
    pub const ALL_SENT: &str = "2";
    /// Deleted mail.
    pub const TRASH: &str = "3";
    /// Spam.
    pub const SPAM: &str = "4";
    /// Every mail.
    pub const ALL_MAIL: &str = "5";
    /// The archive.
    pub const ARCHIVE: &str = "6";
    /// Sent mail.
    pub const SENT: &str = "7";
    /// Drafts.
    pub const DRAFTS: &str = "8";
    /// Starred mail.
    pub const STARRED: &str = "10";
    /// Mail that will be sent later.
    pub const SCHEDULED: &str = "12";
    /// Every mail but spam and trash.
    pub const ALMOST_ALL_MAIL: &str = "15";
    /// Mail that comes back later.
    pub const SNOOZED: &str = "16";
    /// The categories of the inbox, with their names.
    pub const CATEGORIES: [(&str, &str); 6] = [
        ("24", "Primary"),
        ("20", "Social"),
        ("21", "Promotions"),
        ("25", "Newsletters"),
        ("26", "Transactions"),
        ("22", "Updates"),
    ];
}

/// What a label is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelKind {
    /// A label; a mail can have several.
    Label,
    /// A group of contacts.
    ContactGroup,
    /// A folder; a mail is in one.
    Folder,
}

impl LabelKind {
    fn number(self) -> u8 {
        match self {
            Self::Label => 1,
            Self::ContactGroup => 2,
            Self::Folder => 3,
        }
    }
}

/// A folder or label the user made.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Label {
    /// Which one.
    #[serde(rename = "ID")]
    pub id: LabelId,
    /// The folder it is in.
    #[serde(rename = "ParentID")]
    pub parent_id: Option<LabelId>,
    /// Its name.
    #[serde(deserialize_with = "or_default")]
    pub name: String,
    /// Its name with those of the folders above it, separated by `/`.
    #[serde(deserialize_with = "or_default")]
    pub path: String,
    /// Its color, such as `#8080FF`.
    #[serde(deserialize_with = "or_default")]
    pub color: String,
    /// Its place among the others.
    pub order: i64,
    /// Whether new mail in it is announced.
    #[serde(deserialize_with = "yes")]
    pub notify: bool,
}

/// How many mails a folder or label has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Count {
    /// The folder or label.
    #[serde(rename = "LabelID")]
    pub label_id: LabelId,
    /// All of them.
    pub total: usize,
    /// The unread ones.
    pub unread: usize,
}

/// What a new or changed folder or label is like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderSort {
    /// Its name.
    pub name: String,
    /// Its color; one of Proton's.
    pub color: String,
    /// The folder it goes in, for folders.
    pub parent: Option<LabelId>,
}

impl FolderSort {
    fn body(&self) -> serde_json::Value {
        let mut body = json!({ "Name": self.name, "Color": self.color });
        if let Some(parent) = &self.parent {
            body["ParentID"] = json!(parent);
        }
        body
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Labels {
    labels: Vec<Label>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OneLabel {
    label: Label,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Counts {
    counts: Vec<Count>,
}

impl ApiClient {
    /// `GET core/v4/labels?Type=…`.
    pub async fn labels(&self, kind: LabelKind) -> Result<Vec<Label>, ApiError> {
        let path = format!("core/v4/labels?Type={}", kind.number());
        let mut listed: Labels = self.get(&path).await?;
        listed.labels.sort_by_key(|label| label.order);
        Ok(listed.labels)
    }

    /// `GET mail/v4/messages/count`.
    pub async fn message_counts(&self) -> Result<Vec<Count>, ApiError> {
        let listed: Counts = self.get("mail/v4/messages/count").await?;
        Ok(listed.counts)
    }

    /// `POST core/v4/labels`.
    pub async fn create_label(
        &self,
        kind: LabelKind,
        label: &FolderSort,
    ) -> Result<Label, ApiError> {
        let mut body = label.body();
        body["Type"] = json!(kind.number());
        let made: OneLabel = self.post("core/v4/labels", &body).await?;
        Ok(made.label)
    }

    /// `PUT core/v4/labels/{id}`.
    pub async fn update_label(&self, id: &LabelId, label: &FolderSort) -> Result<Label, ApiError> {
        let path = format!("core/v4/labels/{id}");
        let changed: OneLabel = self.put(&path, &label.body()).await?;
        Ok(changed.label)
    }

    /// `DELETE core/v4/labels/{id}`. Its mails stay, without it.
    pub async fn delete_label(&self, id: &LabelId) -> Result<(), ApiError> {
        let _: Done = self.delete(&format!("core/v4/labels/{id}")).await?;
        Ok(())
    }
}
