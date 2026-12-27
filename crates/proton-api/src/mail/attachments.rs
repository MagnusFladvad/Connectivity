//! Files in mails.

use account_guard::CallKind;
use bytes::Bytes;
use reqwest::Method;
use serde::Deserialize;

use super::messages::Done;
use super::{Header, or_default};
use crate::client::{Auth, Body, Field};
use crate::{ApiClient, ApiError, AttachmentId, MessageId};

/// A file in a mail, without its content.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Attachment {
    /// Which one.
    #[serde(rename = "ID")]
    pub id: AttachmentId,
    /// Its name.
    #[serde(deserialize_with = "or_default")]
    pub name: String,
    /// Its size in bytes, before encryption.
    pub size: u64,
    /// The kind of content.
    #[serde(rename = "MIMEType", deserialize_with = "or_default")]
    pub mime_type: String,
    /// `inline` for a picture in the text, `attachment` otherwise.
    #[serde(deserialize_with = "or_default")]
    pub disposition: String,
    /// The key of its content, encrypted to the address (base64).
    #[serde(deserialize_with = "or_default")]
    pub key_packets: String,
    /// The sender's signature (armored), if there is one.
    pub signature: Option<String>,
    /// Its own headers, such as `content-id`.
    #[serde(deserialize_with = "or_default")]
    pub headers: Header,
}

/// A file to add to a draft, encrypted.
#[derive(Clone, Debug)]
pub struct NewAttachment {
    /// Its name.
    pub name: String,
    /// The kind of content.
    pub mime_type: String,
    /// How the text refers to it, for a picture in it.
    pub content_id: Option<String>,
    /// The key of its content, encrypted to the address.
    pub key_packets: Vec<u8>,
    /// The content, encrypted with that key.
    pub data_packet: Bytes,
    /// The signature over the content.
    pub signature: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OneAttachment {
    attachment: Attachment,
}

impl ApiClient {
    /// `POST mail/v4/attachments`: adds a file to a draft.
    pub async fn add_attachment(
        &self,
        draft: &MessageId,
        file: NewAttachment,
    ) -> Result<Attachment, ApiError> {
        let disposition = if file.content_id.is_some() {
            "inline"
        } else {
            "attachment"
        };
        let text = |text: &str| Field::Text(text.to_owned());
        let fields = vec![
            ("Filename", Field::Text(file.name)),
            ("MessageID", text(draft.as_str())),
            (
                "ContentID",
                Field::Text(file.content_id.unwrap_or_default()),
            ),
            ("MIMEType", Field::Text(file.mime_type)),
            ("Disposition", text(disposition)),
            ("KeyPackets", Field::File(file.key_packets.into())),
            ("DataPacket", Field::File(file.data_packet)),
            ("Signature", Field::File(file.signature.into())),
        ];
        let added: OneAttachment = self
            .call_as(
                CallKind::Transfer,
                Method::POST,
                "mail/v4/attachments",
                Body::Form(fields),
                Auth::Session,
            )
            .await?;
        Ok(added.attachment)
    }

    /// `GET mail/v4/attachments/{id}`: the content, encrypted with the key in
    /// [`Attachment::key_packets`].
    pub async fn attachment(&self, id: &AttachmentId) -> Result<Bytes, ApiError> {
        self.fetch(&format!("mail/v4/attachments/{id}")).await
    }

    /// `DELETE mail/v4/attachments/{id}`: takes a file out of a draft.
    pub async fn remove_attachment(
        &self,
        id: &AttachmentId,
        draft: &MessageId,
    ) -> Result<(), ApiError> {
        let path = format!("mail/v4/attachments/{id}?MessageID={draft}");
        let _: Done = self.delete(&path).await?;
        Ok(())
    }
}
