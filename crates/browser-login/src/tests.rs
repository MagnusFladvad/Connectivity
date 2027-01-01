//! With made-up Firefox profiles. Chromium's are not made up: reading one asks
//! the computer's real keyring.

use std::fmt::Write;

use rusqlite::Connection;
use tempfile::TempDir;

use super::*;

fn wanted() -> Wanted {
    Wanted {
        domains: vec!["example.com".to_owned()],
        signed_in: vec!["TOKEN".to_owned()],
    }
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

fn database(home: &TempDir, profile: &str, cookies: &[(&str, &str, &str, u64)]) {
    let path = home
        .path()
        .join(format!(".mozilla/firefox/{profile}.p/cookies.sqlite"));
    let db = Connection::open(path).expect("a database");
    db.execute_batch(
        "CREATE TABLE moz_cookies (host TEXT, path TEXT, isSecure INTEGER, expiry INTEGER,
         name TEXT, value TEXT, isHttpOnly INTEGER, sameSite INTEGER)",
    )
    .expect("a table");
    for (host, name, value, expiry) in cookies {
        db.execute(
            "INSERT INTO moz_cookies VALUES (?1, '/', 1, ?2, ?3, ?4, 1, 0)",
            rusqlite::params![host, expiry, name, value],
        )
        .expect("a row");
    }
}

/// In milliseconds, as newer Firefox writes it, and in seconds.
const LATER_MS: u64 = 4_000_000_000_000;
const LATER: u64 = 4_000_000_000;

#[test]
fn finds_the_signed_in_profiles_and_only_the_wanted_domains() {
    let home = home(&["work", "play"]);
    database(
        &home,
        "work",
        &[
            (".example.com", "TOKEN", "made-up-secret", LATER_MS),
            ("www.example.com", "other", "a", LATER),
            ("evilexample.com", "TOKEN", "b", LATER),
            ("example.com.evil.net", "TOKEN", "c", LATER),
            (".example.com", "old", "d", 1),
        ],
    );
    database(&home, "play", &[(".example.com", "other", "e", LATER)]);
    let found = search(home.path(), &wanted());
    assert!(found.unreadable.is_empty());
    assert_eq!(found.logins.len(), 1);
    let login = &found.logins[0];
    assert_eq!(login.browser, Browser::Firefox);
    assert_eq!(login.profile.as_deref(), Some("work"));
    let mut names: Vec<_> = login.cookies.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["TOKEN", "other"]);
    let token = login.cookies.iter().find(|c| c.name == "TOKEN");
    assert_eq!(token.and_then(|c| c.expires), Some(LATER));
    let printed = format!("{found:?} {:?}", login.cookies);
    assert!(!printed.contains("made-up-secret") && !printed.contains("work"));
}

#[test]
fn reads_session_cookies_and_names_no_single_profile() {
    let home = home(&["only"]);
    database(&home, "only", &[]);
    fs::write(
        home.path().join(".mozilla/firefox/only.p/sessionstore.js"),
        r#"{"windows":[{"cookies":[{"host":".example.com","name":"TOKEN","value":"x","path":"/"}]}]}"#,
    )
    .expect("a session file");
    let found = search(home.path(), &wanted());
    assert_eq!(found.logins.len(), 1);
    assert_eq!(found.logins[0].profile, None);
    assert_eq!(found.logins[0].cookies[0].expires, None);
}

#[test]
fn reports_what_cannot_be_read() {
    let home = home(&["broken"]);
    fs::write(
        home.path().join(".mozilla/firefox/broken.p/cookies.sqlite"),
        "not a database, but long enough to be looked at as one",
    )
    .expect("a file");
    let found = search(home.path(), &wanted());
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
    let found = search(empty.path(), &wanted());
    assert!(found.logins.is_empty() && found.unreadable.is_empty());

    let home = home(&["only"]);
    database(&home, "only", &[(".example.com", "TOKEN", "x", LATER)]);
    for domains in [
        vec![],
        vec!["%".to_owned()],
        vec!["a' OR 1=1 --.b".to_owned()],
    ] {
        let asked = Wanted {
            domains,
            ..wanted()
        };
        assert!(search(home.path(), &asked).logins.is_empty());
    }
}
