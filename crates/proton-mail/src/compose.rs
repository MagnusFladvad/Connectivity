//! Drafts and their files.

use std::collections::BTreeMap;

use bytes::Bytes;
use proton_api::{
    AddressId, Attachment, AttachmentId, DraftAction, DraftContent, Flags, LabelId, MessageId,
    NewAttachment, Person, WholeMessage, folders,
};
use proton_auth::AddressKeys;
use proton_crypto::{AsPublicKeyRef, encrypt_mail, file_key, key_for_reader, seal_file};

use crate::read::Text;
use crate::{MailError, Mailbox, OpenedMail};

/// The most that the files of one mail can have together, in bytes.
pub const MAX_FILES_SIZE: u64 = 25_000_000;

/// A mail as the user writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are independent choices of the user"
)]
pub struct Draft {
    /// The address it goes from.
    pub from: AddressId,
    /// Who it is to.
    pub to: Vec<Person>,
    /// Who gets a copy.
    pub cc: Vec<Person>,
    /// Who gets a copy without the others knowing.
    pub bcc: Vec<Person>,
    /// The subject.
    pub subject: String,
    /// The text.
    pub text: String,
    /// Whether the text is HTML.
    pub html: bool,
    /// Whether it asks for a read receipt.
    pub ask_receipt: bool,
    /// Whether the address's public key goes along.
    pub attach_key: bool,
    /// Whether the text runs from right to left.
    pub right_to_left: bool,
}

/// A file to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileForDraft {
    /// Its name.
    pub name: String,
    /// The kind of content.
    pub mime_type: String,
    /// How the text refers to it (`cid:…`), for a picture in the text.
    pub content_id: Option<String>,
    /// The content.
    pub content: Bytes,
}

impl Mailbox {
    /// Saves a new draft. For an answer or a forwarded mail `parent` is the
    /// mail it was started from, with those of its stored files that come
    /// along.
    pub async fn create_draft(
        &self,
        draft: &Draft,
        parent: Option<(&MessageId, DraftAction, &[AttachmentId])>,
    ) -> Result<WholeMessage, MailError> {
        let content = self.content(draft).await?;
        let mut keys = BTreeMap::new();
        if let Some((parent, _, files)) = parent
            && !files.is_empty()
        {
            let mut parent = self.api.message(parent).await?;
            parent.attachments.retain(|file| files.contains(&file.id));
            let from = self.address_keys(&parent.about.address_id)?;
            keys = passed_on(&parent.attachments, from, self.address_keys(&draft.from)?)?;
        }
        let parent = parent.map(|(id, action, _)| (id, action));
        Ok(self.api.create_draft(&content, parent, &keys).await?)
    }

    /// Saves a draft again. `saved` is what Proton answered the last time.
    pub async fn update_draft(
        &self,
        saved: &WholeMessage,
        draft: &Draft,
    ) -> Result<WholeMessage, MailError> {
        let content = self.content(draft).await?;
        let before = &saved.about.address_id;
        let keys = if *before == draft.from {
            BTreeMap::new()
        } else {
            let before = self.address_keys(before)?;
            passed_on(&saved.attachments, before, self.address_keys(&draft.from)?)?
        };
        let id = &saved.about.id;
        Ok(self.api.update_draft(id, &content, &keys).await?)
    }

    pub(crate) async fn content(&self, draft: &Draft) -> Result<DraftContent, MailError> {
        let keys = self.address_keys(&draft.from)?;
        let addresses = self.addresses().await?;
        let name = addresses.into_iter().find(|own| own.id == draft.from);
        let flags = Flags::default()
            .with(Flags::RECEIPT_WANTED, draft.ask_receipt)
            .with(Flags::PUBLIC_KEY, draft.attach_key);
        Ok(DraftContent {
            to_list: draft.to.clone(),
            cc_list: draft.cc.clone(),
            bcc_list: draft.bcc.clone(),
            subject: draft.subject.clone(),
            sender: Person {
                name: name.map(|own| own.name).unwrap_or_default(),
                address: keys.email.clone(),
                is_proton: false,
            },
            address_id: draft.from.clone(),
            body: encrypt_mail(&draft.text, keys.primary())?,
            mime_type: if draft.html {
                "text/html"
            } else {
                "text/plain"
            }
            .to_owned(),
            flags,
            right_to_left: u8::from(draft.right_to_left),
            unread: 0,
        })
    }

    /// Opens a draft to go on writing. Returns also what [`Self::update_draft`]
    /// needs.
    pub async fn open_draft(&self, id: &MessageId) -> Result<(WholeMessage, Draft), MailError> {
        let OpenedMail {
            about,
            text,
            right_to_left,
            ..
        } = self.open(id).await?;
        let saved = self.api.message(id).await?;
        let (text, html) = match text {
            Text::Html(text) => (text, true),
            Text::Plain(text) => (text, false),
            Text::Locked(why) => return Err(MailError::Locked(why)),
        };
        let draft = Draft {
            from: about.address_id,
            to: about.to_list,
            cc: about.cc_list,
            bcc: about.bcc_list,
            subject: about.subject,
            text,
            html,
            ask_receipt: about.flags.has(Flags::RECEIPT_WANTED),
            attach_key: about.flags.has(Flags::PUBLIC_KEY),
            right_to_left,
        };
        Ok((saved, draft))
    }

    /// Adds a file to a draft.
    pub async fn add_file(
        &self,
        saved: &mut WholeMessage,
        file: FileForDraft,
    ) -> Result<Attachment, MailError> {
        let there: u64 = saved.attachments.iter().map(|file| file.size).sum();
        if there + file.content.len() as u64 > MAX_FILES_SIZE {
            return Err(MailError::TooLarge);
        }
        let key = self.address_keys(&saved.about.address_id)?.primary();
        let sealed = seal_file(&file.content, key)?;
        let new = NewAttachment {
            name: file.name,
            mime_type: file.mime_type,
            content_id: file.content_id,
            key_packets: sealed.key_packets,
            data_packet: sealed.data_packet.into(),
            signature: sealed.signature,
        };
        let added = self.api.add_attachment(&saved.about.id, new).await?;
        saved.attachments.push(added.clone());
        Ok(added)
    }

    /// Takes a file out of a draft.
    pub async fn remove_file(
        &self,
        saved: &mut WholeMessage,
        file: &AttachmentId,
    ) -> Result<(), MailError> {
        self.api.remove_attachment(file, &saved.about.id).await?;
        saved.attachments.retain(|one| &one.id != file);
        Ok(())
    }

    /// Deletes a draft, for good.
    pub async fn discard_draft(&self, id: &MessageId) -> Result<(), MailError> {
        let drafts = LabelId::new(folders::ALL_DRAFTS);
        let ids = std::slice::from_ref(id);
        for deleted in self.api.delete_messages(ids, &drafts).await? {
            deleted.result?;
        }
        Ok(())
    }
}

/// The keys of files, for another address of the account.
fn passed_on(
    files: &[Attachment],
    from: &AddressKeys,
    to: &AddressKeys,
) -> Result<BTreeMap<AttachmentId, String>, MailError> {
    let pass = |file: &Attachment| {
        let key = file_key(&file.key_packets, &from.keys)?;
        let packet = key_for_reader(&key, to.primary().as_public_key())?;
        Ok((file.id.clone(), packet))
    };
    files.iter().map(pass).collect()
}
