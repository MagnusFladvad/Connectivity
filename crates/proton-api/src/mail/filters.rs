//! Filters for new mail, and blocked and allowed senders.

use serde::Deserialize;
use serde_json::json;

use super::messages::Done;
use super::{or_default, yes};
use crate::account::query_escape;
use crate::{ApiClient, ApiError, FilterId, SenderRuleId};

/// The version of Proton's filter language.
const VERSION: u8 = 2;

/// Mail from this sender goes to the inbox.
pub const SENDER_INBOX: u8 = 0;
/// Mail from this sender goes to spam.
pub const SENDER_SPAM: u8 = 4;
/// Mail from this sender is dropped.
pub const SENDER_BLOCKED: u8 = 14;

/// A filter. It is written in Sieve (RFC 5228).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Filter {
    /// Which one.
    #[serde(rename = "ID")]
    pub id: FilterId,
    /// Its name.
    #[serde(deserialize_with = "or_default")]
    pub name: String,
    /// Whether it is on.
    #[serde(rename = "Status", deserialize_with = "yes")]
    pub is_on: bool,
    /// What it does.
    #[serde(deserialize_with = "or_default")]
    pub sieve: String,
}

/// What happens to mail from one sender.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SenderRule {
    /// Which one.
    #[serde(rename = "ID")]
    pub id: SenderRuleId,
    /// The address…
    pub email: Option<String>,
    /// … or everyone at this domain.
    pub domain: Option<String>,
    /// [`SENDER_INBOX`], [`SENDER_SPAM`] or [`SENDER_BLOCKED`].
    pub location: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Filters {
    filters: Vec<Filter>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OneFilter {
    filter: Filter,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Rules {
    incoming_defaults: Vec<SenderRule>,
    #[serde(default)]
    total: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OneRule {
    incoming_default: SenderRule,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Checked {
    #[serde(default, deserialize_with = "or_default")]
    issues: Vec<Issue>,
}

#[derive(Deserialize)]
struct Issue {
    #[serde(default)]
    message: String,
}

impl ApiClient {
    /// `GET mail/v4/filters`.
    pub async fn filters(&self) -> Result<Vec<Filter>, ApiError> {
        Ok(self.get::<Filters>("mail/v4/filters").await?.filters)
    }

    /// `PUT mail/v4/filters/check`: what is wrong with a filter, if anything.
    pub async fn check_filter(&self, sieve: &str) -> Result<Vec<String>, ApiError> {
        let body = json!({ "Sieve": sieve, "Version": VERSION });
        let checked: Checked = self.put("mail/v4/filters/check", &body).await?;
        Ok(checked.issues.into_iter().map(|one| one.message).collect())
    }

    /// `POST mail/v4/filters`: a new filter, switched on.
    pub async fn create_filter(&self, name: &str, sieve: &str) -> Result<Filter, ApiError> {
        let body = json!({ "Name": name, "Status": 1, "Version": VERSION, "Sieve": sieve });
        let made: OneFilter = self.post("mail/v4/filters", &body).await?;
        Ok(made.filter)
    }

    /// `PUT mail/v4/filters/{id}`.
    pub async fn update_filter(&self, filter: &Filter) -> Result<Filter, ApiError> {
        let body = json!({
            "Name": filter.name,
            "Status": u8::from(filter.is_on),
            "Version": VERSION,
            "Sieve": filter.sieve,
        });
        let path = format!("mail/v4/filters/{}", filter.id);
        let changed: OneFilter = self.put(&path, &body).await?;
        Ok(changed.filter)
    }

    /// `PUT mail/v4/filters/{id}/enable` or `…/disable`.
    pub async fn switch_filter(&self, id: &FilterId, on: bool) -> Result<(), ApiError> {
        let how = if on { "enable" } else { "disable" };
        let path = format!("mail/v4/filters/{id}/{how}");
        let _: Done = self.put(&path, &json!({})).await?;
        Ok(())
    }

    /// `DELETE mail/v4/filters/{id}`.
    pub async fn delete_filter(&self, id: &FilterId) -> Result<(), ApiError> {
        let _: Done = self.delete(&format!("mail/v4/filters/{id}")).await?;
        Ok(())
    }

    /// `GET mail/v4/incomingdefaults`: every blocked and allowed sender.
    pub async fn sender_rules(&self) -> Result<Vec<SenderRule>, ApiError> {
        const PAGE: usize = 100;
        let mut all = Vec::new();
        for page in 0.. {
            let path = format!("mail/v4/incomingdefaults?Page={page}&PageSize={PAGE}");
            let listed: Rules = self.get(&path).await?;
            let last = listed.incoming_defaults.len() < PAGE;
            all.extend(listed.incoming_defaults);
            if last || all.len() >= listed.total {
                break;
            }
        }
        Ok(all)
    }

    /// The same, only those with `keyword` in the address.
    pub async fn sender_rules_for(&self, keyword: &str) -> Result<Vec<SenderRule>, ApiError> {
        let path = format!(
            "mail/v4/incomingdefaults?Page=0&PageSize=100&Keyword={}",
            query_escape(keyword)
        );
        Ok(self.get::<Rules>(&path).await?.incoming_defaults)
    }

    /// `POST mail/v4/incomingdefaults?Overwrite=1`: what happens to mail from
    /// this address from now on.
    pub async fn set_sender_rule(&self, email: &str, location: u8) -> Result<SenderRule, ApiError> {
        let body = json!({ "Email": email, "Location": location });
        let made: OneRule = self
            .post("mail/v4/incomingdefaults?Overwrite=1", &body)
            .await?;
        Ok(made.incoming_default)
    }

    /// `PUT mail/v4/incomingdefaults/delete`.
    pub async fn delete_sender_rules(&self, ids: &[SenderRuleId]) -> Result<(), ApiError> {
        let _: Done = self
            .put("mail/v4/incomingdefaults/delete", &json!({ "IDs": ids }))
            .await?;
        Ok(())
    }
}
