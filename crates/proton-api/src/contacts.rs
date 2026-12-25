//! Contacts, as far as mail needs them. Cards are vCards that `proton-crypto`
//! signs and encrypts.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::account::query_escape;
use crate::error::{ErrorBody, code};
use crate::mail::or_default;
use crate::{ApiClient, ApiError, ContactId, LabelId};

/// An address of a contact.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ContactEmail {
    /// The address.
    pub email: String,
    /// The contact's name.
    #[serde(deserialize_with = "or_default")]
    pub name: String,
    /// The contact.
    #[serde(rename = "ContactID")]
    pub contact_id: ContactId,
    /// The groups it is in.
    #[serde(rename = "LabelIDs", deserialize_with = "or_default")]
    pub label_ids: Vec<LabelId>,
    /// When the user last wrote to it (Unix time).
    #[serde(deserialize_with = "or_default")]
    pub last_used_time: i64,
    /// 0 if the contact has settings of its own for encryption.
    pub defaults: u8,
}

/// Part of a contact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Card {
    /// 0 for plain text; 1 is added if encrypted, and 2 if signed.
    #[serde(rename = "Type")]
    pub kind: u8,
    /// The vCard, or it encrypted (armored).
    pub data: String,
    /// The signature over the vCard (armored).
    pub signature: Option<String>,
}

/// A whole contact.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Contact {
    /// Which one.
    #[serde(rename = "ID")]
    pub id: ContactId,
    /// The name.
    #[serde(deserialize_with = "or_default")]
    pub name: String,
    /// The parts.
    #[serde(deserialize_with = "or_default")]
    pub cards: Vec<Card>,
}

/// A contact as Proton saved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedContact {
    /// Which one.
    pub id: ContactId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Emails {
    contact_emails: Vec<ContactEmail>,
    #[serde(default)]
    total: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OneContact {
    contact: Contact,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Added {
    responses: Vec<AddedOne>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AddedOne {
    response: serde_json::Value,
}

#[derive(Deserialize)]
struct Done {}

impl ApiClient {
    /// `GET contacts/v4/contacts/emails`: every address of every contact.
    pub async fn contact_emails(&self) -> Result<Vec<ContactEmail>, ApiError> {
        const PAGE: usize = 1000;
        let mut all = Vec::new();
        for page in 0.. {
            let path = format!("contacts/v4/contacts/emails?Page={page}&PageSize={PAGE}");
            let listed: Emails = self.get(&path).await?;
            let last = listed.contact_emails.is_empty();
            all.extend(listed.contact_emails);
            if last || all.len() >= listed.total {
                break;
            }
        }
        Ok(all)
    }

    /// The same call, only for one address.
    pub async fn contacts_with(&self, email: &str) -> Result<Vec<ContactEmail>, ApiError> {
        let path = format!("contacts/v4/contacts/emails?Email={}", query_escape(email));
        Ok(self.get::<Emails>(&path).await?.contact_emails)
    }

    /// `GET contacts/v4/contacts/{id}`.
    pub async fn contact(&self, id: &ContactId) -> Result<Contact, ApiError> {
        let path = format!("contacts/v4/contacts/{id}");
        Ok(self.get::<OneContact>(&path).await?.contact)
    }

    /// `POST contacts/v4/contacts`: a new contact. One with the same UID is
    /// left alone, and that is an error.
    pub async fn add_contact(&self, cards: &[Card]) -> Result<SavedContact, ApiError> {
        let body = json!({ "Contacts": [{ "Cards": cards }], "Overwrite": 0, "Labels": 0 });
        let added: Added = self.post("contacts/v4/contacts", &body).await?;
        let Some(AddedOne { response }) = added.responses.into_iter().next() else {
            return Err(ApiError::Decode("no contact in the answer".to_owned()));
        };
        let id = response["Contact"]["ID"].as_str().map(ContactId::new);
        match id {
            Some(id) if response["Code"].as_i64().is_some_and(code::is_ok) => {
                Ok(SavedContact { id })
            }
            _ => Err(match serde_json::from_value::<ErrorBody>(response) {
                Ok(body) => ApiError::Api {
                    status: 200,
                    code: body.code,
                    message: body.error,
                    details: body.details,
                },
                Err(error) => ApiError::Decode(error.to_string()),
            }),
        }
    }

    /// `PUT contacts/v4/contacts/{id}`: replaces every part of a contact.
    pub async fn update_contact(&self, id: &ContactId, cards: &[Card]) -> Result<(), ApiError> {
        let path = format!("contacts/v4/contacts/{id}");
        let _: Done = self.put(&path, &json!({ "Cards": cards })).await?;
        Ok(())
    }

    /// `PUT contacts/v4/contacts/delete`: for good.
    pub async fn delete_contact(&self, id: &ContactId) -> Result<(), ApiError> {
        let _: Done = self
            .put("contacts/v4/contacts/delete", &json!({ "IDs": [id] }))
            .await?;
        Ok(())
    }
}
