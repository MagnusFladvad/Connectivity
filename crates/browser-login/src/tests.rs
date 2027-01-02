//! With made-up profiles. No real browser or keyring is read: each search is
//! given its own home folder and its own keyring.

use std::fmt::Write;

use aes::Aes128;
use aes::cipher::block_padding::Pkcs7;
use aes::cipher::{BlockModeEncrypt, KeyIvInit};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::*;
use crate::keyring::{Passwords, SafeStorage};

fn wanted() -> Wanted {
    Wanted {
        domains: vec!["example.com".to_owned()],
        signed_in: vec!["TOKEN".to_owned()],
    }
}

/// For searches that must not ask the keyring.
fn unasked(_: SafeStorage) -> Result<Passwords, ()> {
    panic!("the keyring was asked");
}

fn home(profiles: &[&str]) -> TempDir {
    let home = tempfile::tempdir().expect("a folder");
    let root = home.path().join(".mozilla/firefox");
    fs::create_dir_all(&root).expect("a folder");
    let mut list = "[General]\nStartWithLastProfile=1\n".to_owned();
    for (number, name) in profiles.iter().enumerate() {
        let _ = write!(
            list,
            "[Profile{number}]\nName={name}\nIsRelative=1\nPath={name}.p\n"
        );
        fs::create_dir_all(root.join(format!("{name}.p"))).expect("a folder");
    }
    fs::write(root.join("profiles.ini"), list).expect("a list");
    home
}

fn profile(home: &TempDir, name: &str) -> PathBuf {
    home.path().join(format!(".mozilla/firefox/{name}.p"))
}

/// A database in write-ahead mode. While it is open, its rows are in the log.
fn database(home: &TempDir, name: &str, cookies: &[(&str, &str, &str, u64)]) -> Connection {
    let db = Connection::open(profile(home, name).join("cookies.sqlite")).expect("a database");
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE moz_cookies (host TEXT, path TEXT, isSecure INTEGER, expiry INTEGER,
         name TEXT, value TEXT, isHttpOnly INTEGER, sameSite INTEGER)",
    )
    .expect("a table");
    for (host, name, value, expiry) in cookies {
        db.execute(
            "INSERT INTO moz_cookies VALUES (?1, '/', 1, ?2, ?3, ?4, 1, 0)",
            params![host, i64::try_from(*expiry).expect("fits"), name, value],
        )
        .expect("a row");
    }
    db
}

/// In milliseconds, as newer Firefox writes it, and in seconds.
const LATER_MS: u64 = 4_000_000_000_000;
const LATER: u64 = 4_000_000_000;

fn names(login: &Login) -> Vec<&str> {
    let mut names: Vec<_> = login.cookies.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names
}

#[test]
fn finds_the_signed_in_profiles_and_only_the_wanted_domains() {
    let home = home(&["work", "play"]);
    // Kept open, as by a running browser.
    let _open = database(
        &home,
        "work",
        &[
            (".example.com", "TOKEN", "made-up-secret", LATER_MS),
            ("WWW.Example.com", "other", "a", LATER),
            ("notexample.com", "TOKEN", "b", LATER),
            ("example.com.evil.net", "TOKEN", "c", LATER),
            (".example.com", "old", "d", 1),
        ],
    );
    let _other = database(&home, "play", &[(".example.com", "other", "e", LATER)]);
    assert!(profile(&home, "work").join("cookies.sqlite-wal").exists());
    let found = search(home.path(), &wanted(), &mut unasked);
    assert!(found.unreadable.is_empty());
    assert_eq!(found.logins.len(), 1);
    let login = &found.logins[0];
    assert_eq!(login.browser, Browser::Firefox);
    assert_eq!(login.profile.as_deref(), Some("work"));
    assert_eq!(names(login), ["TOKEN", "other"]);
    let token = login.cookies.iter().find(|c| c.name == "TOKEN");
    assert_eq!(token.and_then(|c| c.expires), Some(LATER));
    let printed = format!("{found:?} {:?}", login.cookies);
    assert!(!printed.contains("made-up-secret") && !printed.contains("work"));
}

#[test]
fn reads_session_cookies_and_names_no_single_profile() {
    let home = home(&["only"]);
    let _open = database(&home, "only", &[(".example.com", "TOKEN", "older", LATER)]);
    let folder = profile(&home, "only");
    fs::create_dir(folder.join("sessionstore-backups")).expect("a folder");
    let json = br#"{"cookies":[
        {"host":".example.com","name":"TOKEN","value":"newer","path":"/","secure":true},
        {"host":"notexample.com","name":"far","value":"y","path":"/"}],"windows":[]}"#;
    let mut packed = b"mozLz40\0".to_vec();
    packed.extend(u32::try_from(json.len()).expect("short").to_le_bytes());
    packed.extend(lz4_flex::block::compress(json));
    fs::write(folder.join("sessionstore-backups/recovery.jsonlz4"), packed).expect("a file");
    fs::write(
        folder.join("sessionstore.js"),
        r#"{"windows":[{"cookies":[{"host":".example.com","name":"by-window","value":"x","path":"/"}]}]}"#,
    )
    .expect("a session file");
    let found = search(home.path(), &wanted(), &mut unasked);
    assert_eq!(found.logins.len(), 1);
    let login = &found.logins[0];
    assert_eq!(login.profile, None);
    assert_eq!(names(login), ["TOKEN", "by-window"]);
    let token = login.cookies.iter().find(|c| c.name == "TOKEN");
    assert_eq!(token.map(|c| (c.value(), c.expires)), Some(("newer", None)));
}

#[test]
fn a_damaged_or_oversized_session_file_gives_no_cookies() {
    let home = home(&["only"]);
    let folder = profile(&home, "only");
    fs::create_dir(folder.join("sessionstore-backups")).expect("a folder");
    for packed in [
        &b"short"[..],
        b"mozLz40\0\xff\xff\xff\xff\x00",
        b"mozLz40\0\x10\0\0\0rubbish",
    ] {
        fs::write(folder.join("sessionstore-backups/recovery.jsonlz4"), packed).expect("a file");
        assert!(session::cookies(&folder).is_empty());
    }
}

#[test]
fn reports_what_cannot_be_read() {
    let home = home(&["broken"]);
    fs::write(
        profile(&home, "broken").join("cookies.sqlite"),
        "not a database, but long enough to be looked at as one",
    )
    .expect("a file");
    let found = search(home.path(), &wanted(), &mut unasked);
    assert!(found.logins.is_empty());
    assert_eq!(
        found.unreadable,
        [Unreadable {
            browser: Browser::Firefox,
            profile: None
        }]
    );
}

#[test]
fn no_browser_is_no_error_and_no_domain_reads_nothing() {
    let empty = tempfile::tempdir().expect("a folder");
    let found = search(empty.path(), &wanted(), &mut unasked);
    assert!(found.logins.is_empty() && found.unreadable.is_empty());

    let home = home(&["only"]);
    let _open = database(&home, "only", &[(".example.com", "TOKEN", "x", LATER)]);
    for domains in [
        vec![],
        vec!["%".to_owned()],
        vec!["a' OR 1=1 --.b".to_owned()],
    ] {
        let asked = Wanted {
            domains,
            ..wanted()
        };
        assert!(search(home.path(), &asked, &mut unasked).logins.is_empty());
    }
}

fn encrypted(prefix: &str, password: &str, host: &str, version: i64, value: &str) -> Vec<u8> {
    let mut plain = Vec::new();
    if version >= 24 {
        plain.extend(Sha256::digest(host.as_bytes()));
    }
    plain.extend(value.as_bytes());
    let cipher =
        cbc::Encryptor::<Aes128>::new(&(*database::key(password)).into(), &[b' '; 16].into());
    let mut buffer = vec![0; plain.len() + 16];
    buffer[..plain.len()].copy_from_slice(&plain);
    let written = cipher
        .encrypt_padded::<Pkcs7>(&mut buffer, plain.len())
        .expect("room")
        .to_vec();
    [prefix.as_bytes(), &written].concat()
}

/// A home with one Chromium profile, of cookies given as host, name, and
/// encrypted value.
fn chromium(version: i64, cookies: &[(&str, &str, Vec<u8>)]) -> TempDir {
    let home = tempfile::tempdir().expect("a folder");
    let folder = home.path().join(".config/chromium/Default");
    fs::create_dir_all(&folder).expect("a folder");
    let db = Connection::open(folder.join("Cookies")).expect("a database");
    db.execute_batch(
        "CREATE TABLE meta (key TEXT, value TEXT);
         CREATE TABLE cookies (host_key TEXT, path TEXT, is_secure INTEGER, expires_utc INTEGER,
         name TEXT, value TEXT, encrypted_value BLOB, is_httponly INTEGER)",
    )
    .expect("tables");
    db.execute(
        "INSERT INTO meta VALUES ('version', ?1)",
        [version.to_string()],
    )
    .expect("a version");
    for (host, name, value) in cookies {
        // The year 2100, counted from 1601.
        db.execute(
            "INSERT INTO cookies VALUES (?1, '/', 1, 15746918400000000, ?2, '', ?3, 1)",
            params![host, name, value],
        )
        .expect("a row");
    }
    home
}

fn keyring_with(password: &str) -> impl FnMut(SafeStorage) -> Result<Passwords, ()> {
    let password = password.to_owned();
    move |entry| {
        assert_eq!(entry, keyring::CHROMIUM);
        Ok(vec![Zeroizing::new(password.clone())])
    }
}

#[test]
fn decrypts_both_kinds_in_both_database_versions() {
    for version in [23, 24] {
        let host = ".example.com";
        let home = chromium(
            version,
            &[
                (
                    host,
                    "TOKEN",
                    encrypted("v11", "mine", host, version, "made-up"),
                ),
                (
                    host,
                    "old",
                    encrypted("v10", "peanuts", host, version, "nuts"),
                ),
                (
                    host,
                    "empty-key",
                    encrypted("v11", "", host, version, "bare"),
                ),
                // Not decrypted, so its nonsense does no harm.
                ("notexample.com", "TOKEN", b"v10nonsense".to_vec()),
            ],
        );
        let found = search(home.path(), &wanted(), &mut keyring_with("mine"));
        assert!(found.unreadable.is_empty(), "version {version}");
        let login = &found.logins[0];
        let mut values: Vec<_> = login
            .cookies
            .iter()
            .map(|c| (c.name.as_str(), c.value(), c.expires))
            .collect();
        values.sort_unstable();
        let later = Some(4_102_444_800);
        assert_eq!(
            values,
            [
                ("TOKEN", "made-up", later),
                ("empty-key", "bare", later),
                ("old", "nuts", later)
            ]
        );
    }
}

#[test]
fn asks_the_keyring_only_for_v11_and_reports_a_refusal() {
    let host = "example.com";
    let home = chromium(
        24,
        &[(host, "TOKEN", encrypted("v10", "peanuts", host, 24, "x"))],
    );
    assert_eq!(search(home.path(), &wanted(), &mut unasked).logins.len(), 1);

    let home = chromium(
        24,
        &[(host, "TOKEN", encrypted("v11", "mine", host, 24, "x"))],
    );
    for mut keyring in [
        Box::new(|_| Err(())) as Box<Keyring>,
        Box::new(keyring_with("not mine")),
        Box::new(|_| Ok(Vec::new())),
    ] {
        let found = search(home.path(), &wanted(), &mut keyring);
        assert!(found.logins.is_empty());
        assert_eq!(found.unreadable.len(), 1);
        assert_eq!(found.unreadable[0].browser, Browser::Chromium);
    }
}

#[test]
fn a_wrong_password_or_host_decrypts_nothing() {
    for version in [23, 24] {
        let all = encrypted("v11", "mine", "example.com", version, "made-up");
        let text = &all[3..];
        let open = |host, password| database::decrypt(text, host, version, &[password]);
        assert_eq!(
            open("example.com", "mine").as_deref().map(String::as_str),
            Ok("made-up")
        );
        assert!(open("example.com", "theirs").is_err());
        assert_eq!(open("other.com", "mine").is_err(), version >= 24);
    }
    assert!(database::decrypt(b"short", "example.com", 24, &["mine"]).is_err());
}

#[test]
fn a_damaged_chromium_database_is_unreadable() {
    let home = chromium(24, &[]);
    fs::write(
        home.path().join(".config/chromium/Default/Cookies"),
        "not a database, but long enough to be looked at as one",
    )
    .expect("a file");
    let found = search(home.path(), &wanted(), &mut unasked);
    assert!(found.logins.is_empty());
    assert_eq!(found.unreadable.len(), 1);
}
