//! Firefox's session cookies, which are not in its database but in its session
//! files. A file that is missing, too large or damaged gives none.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::Cookie;

/// No more is read or unpacked than this.
const LIMIT: usize = 128 * 1024 * 1024;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Session {
    cookies: Vec<Entry>,
    windows: Vec<Window>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Window {
    cookies: Vec<Entry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Entry {
    host: String,
    path: String,
    name: String,
    value: String,
    secure: bool,
    httponly: bool,
    expiry: Value,
}

impl From<Entry> for Cookie {
    fn from(entry: Entry) -> Self {
        Self {
            name: entry.name,
            domain: entry.host,
            path: entry.path,
            secure: entry.secure,
            http_only: entry.httponly,
            expires: entry.expiry.as_u64().filter(|at| *at != 0),
            value: Zeroizing::new(entry.value),
        }
    }
}

/// The cookies in a profile's session files.
pub(crate) fn cookies(profile: &Path) -> Vec<Cookie> {
    let mut entries = Vec::new();
    // The running session has its cookies at the top.
    if let Some(session) = read(&profile.join("sessionstore-backups/recovery.jsonlz4"))
        .and_then(|packed| unpack(&packed))
        .and_then(|plain| parse(&plain))
    {
        entries.extend(session.cookies);
    }
    // Older versions kept them by window.
    if let Some(session) = read(&profile.join("sessionstore.js")).and_then(|plain| parse(&plain)) {
        entries.extend(
            session
                .windows
                .into_iter()
                .flat_map(|window| window.cookies),
        );
    }
    entries.into_iter().map(Cookie::from).collect()
}

fn read(path: &Path) -> Option<Zeroizing<Vec<u8>>> {
    let file = File::open(path).ok()?;
    let length = usize::try_from(file.metadata().ok()?.len()).ok()?;
    if length > LIMIT {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(length));
    file.take(LIMIT as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Unpacks Mozilla's `mozLz4`: its mark, the size, and an LZ4 block.
fn unpack(packed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let rest = packed.strip_prefix(b"mozLz40\0")?;
    let (size, block) = rest.split_first_chunk::<4>()?;
    let size = usize::try_from(u32::from_le_bytes(*size)).ok()?;
    if size > LIMIT {
        return None;
    }
    lz4_flex::block::decompress(block, size)
        .ok()
        .map(Zeroizing::new)
}

fn parse(plain: &[u8]) -> Option<Session> {
    serde_json::from_slice(plain).ok()
}
