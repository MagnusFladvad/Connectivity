//! Unlocking the account's keys.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_api::{Address, AddressId, ApiClient, User};
use proton_crypto::{
    AsPublicKeyRef, PrivateKey, PublicKey, Secret, unlock_address_key, unlock_user_key,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::AuthError;

/// One passphrase per user key ID. This is what is stored, never a password.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyPassphrases(BTreeMap<String, Secret>);

impl KeyPassphrases {
    /// The passphrase of a user key.
    #[must_use]
    pub fn get(&self, key_id: &str) -> Option<&Secret> {
        self.0.get(key_id)
    }

    /// The same passphrase for every key: the key password a browser sign-in
    /// hands over.
    #[must_use]
    pub fn same_for(key_ids: impl IntoIterator<Item = String>, passphrase: &Secret) -> Self {
        Self(
            key_ids
                .into_iter()
                .map(|id| (id, passphrase.clone()))
                .collect(),
        )
    }

    /// The passphrases of these keys, by ID.
    pub(crate) fn of(passphrases: impl IntoIterator<Item = (String, Secret)>) -> Self {
        Self(passphrases.into_iter().collect())
    }

    /// Number of passphrases.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for KeyPassphrases {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let encoded: BTreeMap<&String, String> = self
            .0
            .iter()
            .map(|(id, secret)| (id, BASE64.encode(secret.as_bytes())))
            .collect();
        encoded.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for KeyPassphrases {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let encoded = BTreeMap::<String, String>::deserialize(deserializer)?;
        let mut decoded = BTreeMap::new();
        for (id, value) in encoded {
            let bytes = BASE64.decode(value).map_err(serde::de::Error::custom)?;
            decoded.insert(id, Secret::new(bytes));
        }
        Ok(Self(decoded))
    }
}

/// An address and its unlocked keys, primary first.
#[derive(Clone, Debug)]
pub struct AddressKeys {
    /// Address ID.
    pub id: AddressId,
    /// The email address.
    pub email: String,
    /// Unlocked keys; the first is the primary (the one that signs).
    pub keys: Vec<PrivateKey>,
}

impl AddressKeys {
    /// The key that signs changes made with this address.
    ///
    /// # Panics
    ///
    /// Never: addresses without an unlocked key aren't kept.
    #[must_use]
    pub fn primary(&self) -> &PrivateKey {
        self.keys
            .first()
            .expect("an address without keys is never kept")
    }

    /// Public keys, to check this address's signatures.
    #[must_use]
    pub fn public_keys(&self) -> Vec<PublicKey> {
        self.keys
            .iter()
            .map(|k| k.as_public_key().clone())
            .collect()
    }
}

/// The account's unlocked keys.
#[derive(Clone, Debug)]
pub struct AccountKeys {
    /// User keys that unlocked.
    pub user_keys: Vec<PrivateKey>,
    /// Addresses with at least one unlocked key.
    pub addresses: Vec<AddressKeys>,
}

impl AccountKeys {
    /// The address with this ID.
    #[must_use]
    pub fn address(&self, id: &AddressId) -> Option<&AddressKeys> {
        self.addresses.iter().find(|a| &a.id == id)
    }

    /// Public keys of one of the account's own addresses, matched case-insensitively.
    #[must_use]
    pub fn own_public_keys(&self, email: &str) -> Option<Vec<PublicKey>> {
        self.addresses
            .iter()
            .find(|a| a.email.eq_ignore_ascii_case(email))
            .map(AddressKeys::public_keys)
    }
}

/// Loads the user and addresses (2 calls) and unlocks them with stored
/// passphrases.
pub async fn unlock_account(
    api: &ApiClient,
    passphrases: &KeyPassphrases,
) -> Result<AccountKeys, AuthError> {
    let user = api.user().await?;
    let addresses = api.addresses().await?;
    unlock(&user, &addresses, passphrases)
}

/// Unlocks user keys, then address keys. Keys that don't unlock (old, inactive)
/// are skipped; at least one user key must unlock.
pub fn unlock(
    user: &User,
    addresses: &[Address],
    passphrases: &KeyPassphrases,
) -> Result<AccountKeys, AuthError> {
    let mut user_keys = Vec::new();
    let mut primary_passphrase = None;
    for key in &user.keys {
        let Some(passphrase) = passphrases.get(&key.id) else {
            continue;
        };
        match unlock_user_key(&key.private_key, passphrase) {
            Ok(unlocked) => {
                if key.primary == 1 || primary_passphrase.is_none() {
                    primary_passphrase = Some(passphrase.clone());
                }
                if key.primary == 1 {
                    user_keys.insert(0, unlocked);
                } else {
                    user_keys.push(unlocked);
                }
            }
            Err(error) => tracing::debug!(key = %key.id, %error, "user key didn't unlock"),
        }
    }
    if user_keys.is_empty() {
        return Err(AuthError::KeysLocked);
    }

    let mut unlocked_addresses = Vec::new();
    for address in addresses.iter().filter(|a| a.status == 1) {
        let mut keys = Vec::new();
        for key in &address.keys {
            let result = unlock_address_key(
                &key.private_key,
                key.token.as_deref(),
                key.signature.as_deref(),
                &user_keys,
                primary_passphrase.as_ref(),
            );
            match result {
                Ok(unlocked) if key.primary == 1 => keys.insert(0, unlocked),
                Ok(unlocked) => keys.push(unlocked),
                Err(error) => tracing::debug!(key = %key.id, %error, "address key didn't unlock"),
            }
        }
        if !keys.is_empty() {
            unlocked_addresses.push(AddressKeys {
                id: address.id.clone(),
                email: address.email.clone(),
                keys,
            });
        }
    }
    Ok(AccountKeys {
        user_keys,
        addresses: unlocked_addresses,
    })
}
