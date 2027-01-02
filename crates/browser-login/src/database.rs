//! The cookie databases, and Chromium's encryption of their values.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use aes::Aes128;
use aes::cipher::block_padding::Pkcs7;
use aes::cipher::{BlockModeDecrypt, KeyIvInit};
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, Row, params_from_iter};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zeroize::Zeroizing;

use crate::Cookie;
use crate::keyring::Passwords;

/// The password of `v10` values, which is built into Chromium.
const BUILT_IN: &str = "peanuts";

/// From this version of a database on, a value starts with its host's hash.
const HASHED_HOST: i64 = 24;

/// A private copy of a database, opened. The folder goes when this is dropped.
struct Copied {
    // Closed before its folder is removed: fields drop in this order.
    connection: Connection,
    _folder: TempDir,
}

/// Copies the database and its write-ahead log, so that a running browser's
/// lock does not matter and what is only in the log is seen.
fn copy(database: &Path) -> Result<Copied, ()> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let folder = builder.tempdir().map_err(drop)?;
    let copied = folder.path().join("cookies");
    fs::copy(database, &copied).map_err(drop)?;
    let mut log = database.as_os_str().to_owned();
    log.push("-wal");
    match fs::copy(log, folder.path().join("cookies-wal")) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(()),
        _ => {}
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(copied, flags).map_err(drop)?;
    Ok(Copied {
        connection,
        _folder: folder,
    })
}

/// A condition on a host column, and what to bind to it.
fn filter(column: &str, domains: &[String]) -> (String, Vec<String>) {
    let condition =
        vec![format!("{column} = ? COLLATE NOCASE OR {column} LIKE ?"); domains.len()].join(" OR ");
    let values = domains
        .iter()
        .flat_map(|domain| [domain.clone(), format!("%.{domain}")])
        .collect();
    (condition, values)
}

/// Every row of the wanted domains.
fn rows(
    connection: &Connection,
    query: &str,
    values: &[String],
    mut each: impl FnMut(&Row) -> Result<(), ()>,
) -> Result<(), ()> {
    let mut statement = connection.prepare(query).map_err(drop)?;
    let mut rows = statement.query(params_from_iter(values)).map_err(drop)?;
    while let Some(row) = rows.next().map_err(drop)? {
        each(row)?;
    }
    Ok(())
}

fn column<T: rusqlite::types::FromSql>(row: &Row, index: usize) -> Result<T, ()> {
    row.get(index).map_err(drop)
}

/// The cookies that Firefox has in its database.
pub(crate) fn firefox(database: &Path, domains: &[String]) -> Result<Vec<Cookie>, ()> {
    let copied = copy(database)?;
    let (condition, values) = filter("host", domains);
    let query = format!(
        "SELECT host, path, isSecure, expiry, name, value, isHttpOnly \
         FROM moz_cookies WHERE {condition}"
    );
    let mut cookies = Vec::new();
    rows(&copied.connection, &query, &values, |row| {
        let expiry: i64 = column(row, 3)?;
        cookies.push(Cookie {
            domain: column(row, 0)?,
            path: column(row, 1)?,
            secure: column(row, 2)?,
            expires: u64::try_from(expiry).ok().filter(|at| *at != 0),
            name: column(row, 4)?,
            value: Zeroizing::new(column(row, 5)?),
            http_only: column(row, 6)?,
        });
        Ok(())
    })?;
    Ok(cookies)
}

/// The cookies that a Chromium browser has in its database. `keyring` is only
/// asked if a value needs the keyring's password.
pub(crate) fn chromium(
    database: &Path,
    domains: &[String],
    keyring: &mut dyn FnMut() -> Result<Passwords, ()>,
) -> Result<Vec<Cookie>, ()> {
    let copied = copy(database)?;
    let version = version(&copied.connection)?;
    let (condition, values) = filter("host_key", domains);
    let query = format!(
        "SELECT host_key, path, is_secure, expires_utc, name, value, \
         CAST(encrypted_value AS BLOB), is_httponly FROM cookies WHERE {condition}"
    );
    let mut passwords = None;
    let mut cookies = Vec::new();
    rows(&copied.connection, &query, &values, |row| {
        let host: String = column(row, 0)?;
        let plain = Zeroizing::new(column::<String>(row, 5)?);
        let encrypted: Vec<u8> = column(row, 6)?;
        let value = if !plain.is_empty() {
            plain
        } else if encrypted.is_empty() {
            return Ok(());
        } else if let Some(text) = encrypted.strip_prefix(b"v10") {
            decrypt(text, &host, version, &[BUILT_IN])?
        } else if let Some(text) = encrypted.strip_prefix(b"v11") {
            if passwords.is_none() {
                passwords = Some(keyring()?);
            }
            let known: Vec<&str> = passwords.iter().flatten().map(|p| p.as_str()).collect();
            decrypt(text, &host, version, &known)?
        } else {
            // Not known here: the empty value says so.
            Zeroizing::default()
        };
        let expires: i64 = column(row, 3)?;
        cookies.push(Cookie {
            path: column(row, 1)?,
            secure: column(row, 2)?,
            expires: unix_time(expires),
            name: column(row, 4)?,
            value,
            http_only: column(row, 7)?,
            domain: host,
        });
        Ok(())
    })?;
    Ok(cookies)
}

/// The database's version, which it keeps as text.
fn version(connection: &Connection) -> Result<i64, ()> {
    let value: Value = connection
        .query_row("SELECT value FROM meta WHERE key = 'version'", [], |row| {
            row.get(0)
        })
        .map_err(drop)?;
    match value {
        Value::Integer(version) => Ok(version),
        Value::Text(version) => version.parse().map_err(drop),
        _ => Err(()),
    }
}

/// Chromium counts microseconds from the year 1601, and 0 is a session cookie.
fn unix_time(at: i64) -> Option<u64> {
    (at != 0).then(|| u64::try_from(at / 1_000_000 - 11_644_473_600).unwrap_or(0))
}

/// Decrypts a value, without its prefix, with the first password that fits. As
/// Chromium does, it tries the empty password last: some of its versions
/// encrypted with it.
pub(crate) fn decrypt(
    encrypted: &[u8],
    host: &str,
    version: i64,
    passwords: &[&str],
) -> Result<Zeroizing<String>, ()> {
    for password in passwords.iter().copied().chain([""]) {
        let mut buffer = Zeroizing::new(encrypted.to_vec());
        let cipher = cbc::Decryptor::<Aes128>::new(&(*key(password)).into(), &[b' '; 16].into());
        let Ok(mut plain) = cipher.decrypt_padded::<Pkcs7>(&mut buffer) else {
            continue;
        };
        if version >= HASHED_HOST {
            let hash = Sha256::digest(host.as_bytes());
            let Some(rest) = plain.strip_prefix(hash.as_slice()) else {
                continue;
            };
            plain = rest;
        }
        if let Ok(text) = std::str::from_utf8(plain) {
            return Ok(Zeroizing::new(text.to_owned()));
        }
    }
    Err(())
}

/// The key that Chromium makes from a password.
pub(crate) fn key(password: &str) -> Zeroizing<[u8; 16]> {
    let mut key = Zeroizing::new([0; 16]);
    pbkdf2::pbkdf2_hmac::<Sha1>(password.as_bytes(), b"saltysalt", 1, key.as_mut_slice());
    key
}
