//! Newsletters, as Proton groups them.

use serde::Deserialize;
use serde_json::json;

use super::messages::Done;
use super::{Unsubscribe, or_default, yes};
use crate::{ApiClient, ApiError, LabelId, NewsletterId};

/// A newsletter that writes, or wrote, to the account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Newsletter {
    /// Which one.
    #[serde(rename = "ID")]
    pub id: NewsletterId,
    /// Its name.
    #[serde(deserialize_with = "or_default")]
    pub name: String,
    /// The address it comes from.
    #[serde(deserialize_with = "or_default")]
    pub sender_address: String,
    /// When the last one came, as Proton writes it.
    #[serde(deserialize_with = "or_default")]
    pub last_received_time: String,
    /// When the user last read one (Unix time).
    pub last_read_time: Option<i64>,
    /// How many came.
    #[serde(deserialize_with = "or_default")]
    pub received_message_count: usize,
    /// How many of them are unread.
    #[serde(deserialize_with = "or_default")]
    pub unread_message_count: usize,
    /// Whether the user unsubscribed.
    #[serde(deserialize_with = "yes")]
    pub unsubscribed: bool,
    /// Whether the user took it off the list.
    #[serde(deserialize_with = "yes")]
    pub hidden: bool,
    /// The folder new ones go to.
    pub move_to_folder: Option<String>,
    /// Whether new ones are marked as read.
    #[serde(deserialize_with = "yes")]
    pub mark_as_read: bool,
    /// How to unsubscribe.
    pub unsubscribe_methods: Option<Unsubscribe>,
}

/// A page of newsletters.
#[derive(Clone, Debug, Default)]
pub struct Newsletters {
    /// The newsletters.
    pub list: Vec<Newsletter>,
    /// How many there are in all.
    pub total: usize,
    /// What to ask for the next page, if there is one.
    pub next: Option<String>,
}

/// What to do with a newsletter's mails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewsletterMove {
    /// The folder they go to; `None` leaves them where they are.
    pub to: Option<LabelId>,
    /// Whether they are marked as read.
    pub mark_read: bool,
    /// Those that are here.
    pub existing: bool,
    /// Those that will come.
    pub new: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listed {
    newsletter_subscriptions: Vec<Newsletter>,
    page_info: PageInfo,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PageInfo {
    #[serde(default)]
    total: usize,
    next_page: Option<NextPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct NextPage {
    query_string: Option<String>,
}

impl ApiClient {
    /// `GET mail/v4/newsletter-subscriptions`: the first page, or the one that
    /// [`Newsletters::next`] of the last one names.
    pub async fn newsletters(&self, next: Option<&str>) -> Result<Newsletters, ApiError> {
        let path = match next {
            Some(query) => format!(
                "mail/v4/newsletter-subscriptions?{}",
                query.trim_start_matches('?')
            ),
            None => "mail/v4/newsletter-subscriptions".to_owned(),
        };
        let listed: Listed = self.get(&path).await?;
        Ok(Newsletters {
            list: listed.newsletter_subscriptions,
            total: listed.page_info.total,
            next: listed.page_info.next_page.and_then(|n| n.query_string),
        })
    }

    /// `POST mail/v4/newsletter-subscriptions/{id}/unsubscribe`.
    pub async fn unsubscribe_newsletter(&self, id: &NewsletterId) -> Result<(), ApiError> {
        let path = format!("mail/v4/newsletter-subscriptions/{id}/unsubscribe");
        let _: Done = self.post(&path, &json!({})).await?;
        Ok(())
    }

    /// `POST mail/v4/newsletter-subscriptions/{id}`: notes that the user
    /// unsubscribed in another way.
    pub async fn mark_newsletter_unsubscribed(&self, id: &NewsletterId) -> Result<(), ApiError> {
        let path = format!("mail/v4/newsletter-subscriptions/{id}");
        let _: Done = self.post(&path, &json!({ "Unsubscribed": true })).await?;
        Ok(())
    }

    /// `POST mail/v4/newsletter-subscriptions/{id}/filter`: moves its mails or
    /// marks them as read.
    pub async fn move_newsletter(
        &self,
        id: &NewsletterId,
        how: &NewsletterMove,
    ) -> Result<(), ApiError> {
        let mut body = json!({
            "ApplyTo": match (how.existing, how.new) {
                (true, true) => "All",
                (false, true) => "New",
                _ => "Existing",
            },
            "MarkAsRead": how.mark_read,
        });
        if let Some(to) = &how.to {
            body["DestinationFolder"] = json!(to);
        }
        let path = format!("mail/v4/newsletter-subscriptions/{id}/filter");
        let _: Done = self.post(&path, &body).await?;
        Ok(())
    }

    /// `DELETE mail/v4/newsletter-subscriptions/{id}`: takes something that is
    /// no newsletter off the list. Its mails stay.
    pub async fn forget_newsletter(&self, id: &NewsletterId) -> Result<(), ApiError> {
        let path = format!("mail/v4/newsletter-subscriptions/{id}");
        let _: Done = self.delete(&path).await?;
        Ok(())
    }
}
