//! The account's mailbox.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use proton_api::{AddressId, ApiClient, ContactEmail, MailSettings};
use proton_auth::{AccountKeys, AddressKeys};
use proton_crypto::{AsPublicKeyRef, PrivateKey, PublicKey, import_public_key};
use tokio::sync::RwLock;

use crate::MailError;

/// An address of the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnAddress {
    /// Which one.
    pub id: AddressId,
    /// The email address.
    pub email: String,
    /// The name others see.
    pub name: String,
    /// What goes under its mails (HTML).
    pub signature: String,
    /// Whether it can send mail.
    pub can_send: bool,
    /// The fingerprint of its key.
    pub fingerprint: String,
}

/// One account's mail.
pub struct Mailbox {
    pub(crate) api: Arc<ApiClient>,
    pub(crate) keys: AccountKeys,
    addresses: RwLock<Option<Vec<OwnAddress>>>,
    settings: RwLock<Option<MailSettings>>,
    pub(crate) contacts: RwLock<Option<Vec<ContactEmail>>>,
    /// Keys that check who signed a mail, by address.
    senders: Mutex<HashMap<String, Vec<PublicKey>>>,
}

/// The flag of a key that can still check signatures.
const MAY_VERIFY: u8 = 1;

impl Mailbox {
    /// Opens the mail of an account. Sends nothing.
    #[must_use]
    pub fn new(api: Arc<ApiClient>, keys: AccountKeys) -> Self {
        Self {
            api,
            keys,
            addresses: RwLock::default(),
            settings: RwLock::default(),
            contacts: RwLock::default(),
            senders: Mutex::default(),
        }
    }

    /// The calls behind it, for what needs no encryption.
    #[must_use]
    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    /// Reads addresses, settings and contacts again when they are needed next.
    pub async fn forget_settings(&self) {
        *self.addresses.write().await = None;
        *self.settings.write().await = None;
        *self.contacts.write().await = None;
    }

    /// The account's settings. Read once, then remembered.
    pub async fn settings(&self) -> Result<MailSettings, MailError> {
        if let Some(settings) = &*self.settings.read().await {
            return Ok(settings.clone());
        }
        let mut slot = self.settings.write().await;
        if slot.is_none() {
            *slot = Some(self.api.mail_settings().await?);
        }
        Ok(slot.clone().unwrap_or_default())
    }

    /// The account's addresses that work, in the user's order. Read once, then
    /// remembered.
    pub async fn addresses(&self) -> Result<Vec<OwnAddress>, MailError> {
        if let Some(addresses) = &*self.addresses.read().await {
            return Ok(addresses.clone());
        }
        let mut slot = self.addresses.write().await;
        if slot.is_none() {
            let listed = self.api.addresses().await?.into_iter();
            let usable = listed.filter_map(|address| {
                let keys = self.keys.address(&address.id)?;
                Some(OwnAddress {
                    fingerprint: proton_crypto::fingerprint(keys.primary().as_public_key()),
                    can_send: address.status == 1 && address.send == 1,
                    name: address.display_name.unwrap_or_default(),
                    signature: address.signature.unwrap_or_default(),
                    email: address.email,
                    id: address.id,
                })
            });
            *slot = Some(usable.collect());
        }
        Ok(slot.clone().unwrap_or_default())
    }

    /// The keys of one of the account's addresses.
    pub(crate) fn address_keys(&self, id: &AddressId) -> Result<&AddressKeys, MailError> {
        self.keys.address(id).ok_or(MailError::NoAddress)
    }

    /// The key that contacts are kept with.
    pub(crate) fn user_key(&self) -> Result<&PrivateKey, MailError> {
        self.keys.user_keys.first().ok_or(MailError::NoAddress)
    }

    /// The keys that this person signs with, as far as Proton knows. Asked once
    /// for each person. A person without any has none, and so has one whose
    /// keys can't be read.
    pub(crate) async fn sender_keys(&self, email: &str) -> Result<Vec<PublicKey>, MailError> {
        if let Some(own) = self.keys.own_public_keys(email) {
            return Ok(own);
        }
        let name = email.to_lowercase();
        if let Some(known) = self.senders().get(&name) {
            return Ok(known.clone());
        }
        let listed = self.api.public_keys(email).await?.into_iter();
        let keys: Vec<PublicKey> = listed
            .filter(|key| key.flags & MAY_VERIFY != 0)
            .filter_map(|key| import_public_key(&key.public_key).ok())
            .collect();
        self.senders().insert(name, keys.clone());
        Ok(keys)
    }

    fn senders(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<PublicKey>>> {
        self.senders.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
