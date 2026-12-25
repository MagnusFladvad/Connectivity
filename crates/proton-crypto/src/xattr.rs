//! Extended attributes: size, modification time, block sizes and SHA1, encrypted
//! per revision (SDK `nodes/extendedAttributes.ts`, `encryptExtendedAttributes`).

use std::collections::BTreeMap;

use proton_rpgp::{
    AsPublicKeyRef, DEFAULT_PROFILE, DataEncoding, Decryptor, PrivateKey, PublicKey,
};
use serde::{Deserialize, Serialize};

use crate::caught::caught;
use crate::clock;
use crate::{CryptoError, Verification, Verified};

/// `Common.Digests`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Digests {
    /// Lowercase hex SHA1 of the plain content.
    #[serde(rename = "SHA1", default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
}

/// `Common`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Common {
    /// ISO 8601 modification time, e.g. `2026-10-22T12:34:56.789Z`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modification_time: Option<String>,
    /// Plain size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Plain size of each block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_sizes: Option<Vec<u64>>,
    /// Content digests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digests: Option<Digests>,
}

/// A file revision's extended attributes. Unknown top-level entries written by
/// other clients (media info, location, …) are kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FileXattr {
    /// The attributes every client understands.
    #[serde(default)]
    pub common: Common,
    /// Everything else.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

impl FileXattr {
    /// Attributes for an upload: mtime (Unix seconds and nanoseconds), size,
    /// block sizes and SHA1 (lowercase hex).
    #[must_use]
    pub fn new(
        mtime_secs: i64,
        mtime_nanos: u32,
        size: u64,
        block_sizes: Vec<u64>,
        sha1: String,
    ) -> Self {
        Self {
            common: Common {
                modification_time: Some(iso8601(mtime_secs, mtime_nanos)),
                size: Some(size),
                block_sizes: Some(block_sizes),
                digests: Some(Digests { sha1: Some(sha1) }),
            },
            other: BTreeMap::new(),
        }
    }

    /// Parses decrypted JSON.
    pub fn from_json(json: &str) -> Result<Self, CryptoError> {
        serde_json::from_str(json).map_err(|e| CryptoError::invalid("extended attributes", e))
    }

    /// Serializes to the JSON that gets encrypted.
    ///
    /// # Panics
    ///
    /// Never: the type only holds JSON-safe values.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("extended attributes always serialize")
    }

    /// Modification time as Unix seconds, if present and readable.
    #[must_use]
    pub fn modification_time(&self) -> Option<i64> {
        self.common
            .modification_time
            .as_deref()
            .and_then(parse_iso8601)
    }
}

/// Encrypts extended attributes to the node key, signed by `signer`, compressed,
/// never AEAD (the SDK sets `compress: true, enableAeadWithEncryptionKeys: false`).
pub fn encrypt_xattr(
    json: &str,
    node_key: &PrivateKey,
    signer: &PrivateKey,
) -> Result<String, CryptoError> {
    let message = clock::encryptor(DEFAULT_PROFILE.clone())
        .with_encryption_key(node_key.as_public_key())
        .with_signing_key(signer)
        .compress()
        .encrypt(json.as_bytes())
        .and_then(|m| m.armor())
        .map_err(|e| CryptoError::encrypt("encrypt extended attributes", e))?;
    String::from_utf8(message).map_err(|e| CryptoError::encrypt("encrypt extended attributes", e))
}

/// Decrypts extended attributes; the signature is checked against the signer's keys.
pub fn decrypt_xattr(
    armored: &str,
    node_key: &PrivateKey,
    verification_keys: &[PublicKey],
) -> Result<Verified<String>, CryptoError> {
    caught("extended attributes", || {
        let decrypted = Decryptor::new(DEFAULT_PROFILE.clone())
            .with_decryption_key(node_key)
            .with_verification_keys(verification_keys)
            .decrypt(armored.as_bytes(), DataEncoding::Armored)
            .map_err(|e| CryptoError::decrypt("extended attributes", e))?;
        let verification = Verification::from_result(&decrypted.verification_result);
        let json = String::from_utf8(decrypted.data)
            .map_err(|e| CryptoError::invalid("extended attributes", e))?;
        Ok(Verified {
            value: json,
            verification,
        })
    })
}

/// Formats a UTC time like JavaScript's `toISOString()`: `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn iso8601(secs: i64, nanos: u32) -> String {
    chrono::DateTime::from_timestamp(secs, nanos)
        .unwrap_or_default()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// Parses ISO 8601 date-times as other clients write them: `Z` or `±HH:MM`,
/// optional fraction. Returns Unix seconds.
fn parse_iso8601(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|time| time.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_matches_javascript_to_iso_string() {
        assert_eq!(iso8601(0, 0), "1970-01-01T00:00:00.000Z");
        // new Date(1761136496789).toISOString()
        assert_eq!(
            iso8601(1_761_136_496, 789_000_000),
            "2025-10-22T12:34:56.789Z"
        );
        assert_eq!(iso8601(951_782_400, 0), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn iso8601_parses_what_clients_write() {
        assert_eq!(
            parse_iso8601("2025-10-22T12:34:56.789Z"),
            Some(1_761_136_496)
        );
        assert_eq!(
            parse_iso8601("2025-10-22T14:34:56+02:00"),
            Some(1_761_136_496)
        );
        assert_eq!(parse_iso8601("1969-12-31T23:59:59Z"), Some(-1));
        assert_eq!(parse_iso8601("not a date"), None);
    }

    #[test]
    fn xattr_json_has_the_sdk_shape_and_keeps_unknown_entries() {
        let xattr = FileXattr::new(1_761_136_496, 789_000_000, 5, vec![5], "ab".to_owned());
        let json: serde_json::Value = serde_json::from_str(&xattr.to_json()).expect("JSON");
        assert_eq!(
            json["Common"]["ModificationTime"],
            "2025-10-22T12:34:56.789Z"
        );
        assert_eq!(json["Common"]["Size"], 5);
        assert_eq!(json["Common"]["BlockSizes"], serde_json::json!([5]));
        assert_eq!(json["Common"]["Digests"]["SHA1"], "ab");
        let other = r#"{"Common":{"Size":1},"Media":{"Width":10}}"#;
        let parsed = FileXattr::from_json(other).expect("parses");
        assert_eq!(parsed.common.size, Some(1));
        assert!(parsed.to_json().contains("\"Media\""));
    }
}
