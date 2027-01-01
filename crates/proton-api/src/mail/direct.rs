//! Sending a mail that was never a draft, as Proton's calendar does.

use serde::Serialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

use super::{Flags, Package, Person};
use crate::{ApiClient, ApiError};

/// Such a mail, as it is kept with the sent ones.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct DirectMail {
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
    /// The text (armored), encrypted to the address it goes from.
    pub body: String,
    /// `text/html` or `text/plain`.
    #[serde(rename = "MIMEType")]
    pub mime_type: String,
    /// Its file.
    pub attachments: [DirectFile; 1],
    /// Whether it is signed for readers elsewhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flags: Option<Flags>,
}

/// The file of such a mail.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct DirectFile {
    /// Its name.
    pub filename: String,
    /// The kind of content.
    #[serde(rename = "MIMEType")]
    pub mime_type: String,
    /// The encrypted content, its key and its signature in a row (base64).
    pub contents: String,
}

impl ApiClient {
    /// `POST mail/v4/messages/send/direct`. `file_key` is the key of the file,
    /// encrypted to the address the mail goes from (base64).
    pub async fn send_mail_directly(
        &self,
        mail: &DirectMail,
        file_key: &str,
        packages: &[Package],
        save_contacts: bool,
    ) -> Result<(), ApiError> {
        let body = body(mail, file_key, packages, save_contacts);
        let path = "mail/v4/messages/send/direct";
        self.post::<IgnoredAny>(path, &body).await.map(drop)
    }
}

fn body(mail: &DirectMail, file_key: &str, packages: &[Package], save_contacts: bool) -> Value {
    let mut packages = json!(packages);
    for package in packages.as_array_mut().into_iter().flatten() {
        listed(&mut package["Addresses"], "AttachmentKeyPackets");
        in_a_list(package, "AttachmentKeys");
    }
    json!({
        "Message": mail,
        "AttachmentKeys": file_key,
        "AutoSaveContacts": u8::from(save_contacts),
        "Packages": packages,
    })
}

/// The files of a draft have IDs, by which their keys are found. Those of such
/// a mail have none: their keys come in a list.
fn listed(readers: &mut Value, name: &str) {
    for reader in readers
        .as_object_mut()
        .into_iter()
        .flat_map(|all| all.values_mut())
    {
        in_a_list(reader, name);
    }
}

fn in_a_list(of: &mut Value, name: &str) {
    if let Some(keys) = of.get_mut(name)
        && let Some(by_id) = keys.as_object()
    {
        *keys = by_id.values().cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{AttachmentId, PackageType, Recipient, SendingKey};

    #[test]
    fn the_keys_of_a_file_without_an_id_are_listed() {
        let file = AttachmentId::new("file");
        let key = |key: &str| SendingKey {
            key: key.to_owned(),
            algorithm: "aes256".to_owned(),
        };
        let mut package = Package {
            kind: PackageType::Proton as u8 | PackageType::Clear as u8,
            attachment_keys: BTreeMap::from([(file.clone(), key("open"))]),
            ..Package::default()
        };
        let reader = Recipient {
            attachment_key_packets: BTreeMap::from([(file, "sealed".to_owned())]),
            ..Recipient::default()
        };
        let clear = Recipient::default();
        package.addresses.insert("a@example.org".to_owned(), reader);
        package.addresses.insert("b@example.org".to_owned(), clear);
        let sent = body(&DirectMail::default(), "key", &[package], false);
        assert_eq!(sent["AttachmentKeys"], "key");
        assert_eq!(sent["AutoSaveContacts"], 0);
        let package = &sent["Packages"][0];
        assert_eq!(
            package["AttachmentKeys"],
            json!([{ "Key": "open", "Algorithm": "aes256" }])
        );
        let readers = &package["Addresses"];
        assert_eq!(
            readers["a@example.org"]["AttachmentKeyPackets"],
            json!(["sealed"])
        );
        assert!(
            readers["b@example.org"]
                .get("AttachmentKeyPackets")
                .is_none()
        );
    }
}
