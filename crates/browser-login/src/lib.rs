//! The logins that the browsers on this computer already have for a service.
//!
//! The crate knows no service by name: the caller says which cookie domains and
//! which cookie names mean "signed in" ([`Wanted`]). Browsers are read only
//! when [`find`] or [`find_blocking`] is called, only for those domains, and
//! nothing is ever written to them.
//!
//! Limits:
//!
//! - Only Linux. Nothing is found on macOS or Windows.
//! - A database is read from a private copy, made in the temporary folder and
//!   removed afterwards, so a running browser's lock does not matter.
//! - The cookies of Firefox containers are not told apart.
//! - A Chromium browser may keep its key in the keyring. It is read from the
//!   Secret Service or `KWallet`, only when a cookie needs it.
//!
//! The places where browsers keep their files, and the names of their keyring
//! entries, are those that `rookie` lists (MIT license,
//! <https://github.com/thewh1teagle/rookie>).

mod database;
mod keyring;
mod session;

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use zeroize::Zeroizing;

/// What to look for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Cookie domains of the service, such as `example.com`. Their subdomains
    /// are included.
    pub domains: Vec<String>,
    /// Names of cookies of which one at least means "signed in".
    pub signed_in: Vec<String>,
}

/// One cookie. The value is wiped when dropped and never printed.
#[derive(Clone)]
pub struct Cookie {
    /// Name.
    pub name: String,
    /// Domain, with its leading dot if it covers subdomains.
    pub domain: String,
    /// Path.
    pub path: String,
    /// Only sent over HTTPS.
    pub secure: bool,
    /// Hidden from scripts.
    pub http_only: bool,
    /// Unix time in seconds, or `None` for a session cookie.
    pub expires: Option<u64>,
    value: Zeroizing<String>,
}

impl Cookie {
    /// A cookie for all paths, secure, that lasts for the session.
    #[must_use]
    pub fn new(name: impl Into<String>, value: String, domain: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            domain: domain.into(),
            path: "/".to_owned(),
            secure: true,
            http_only: false,
            expires: None,
            value: Zeroizing::new(value),
        }
    }

    /// The secret value.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Debug for Cookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The name and domain come from the service, not from the user.
        f.debug_struct("Cookie")
            .field("name", &self.name)
            .field("domain", &self.domain)
            .finish_non_exhaustive()
    }
}

/// A browser this crate can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Browser {
    /// Mozilla Firefox.
    Firefox,
    /// Brave.
    Brave,
    /// Google Chrome.
    Chrome,
    /// Chromium.
    Chromium,
    /// Microsoft Edge.
    Edge,
    /// Vivaldi.
    Vivaldi,
    /// Opera.
    Opera,
}

impl Browser {
    /// Every browser, in the order they are read.
    pub const ALL: [Self; 7] = [
        Self::Firefox,
        Self::Brave,
        Self::Chrome,
        Self::Chromium,
        Self::Edge,
        Self::Vivaldi,
        Self::Opera,
    ];

    /// The name for the user.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Firefox => "Firefox",
            Self::Brave => "Brave",
            Self::Chrome => "Chrome",
            Self::Chromium => "Chromium",
            Self::Edge => "Edge",
            Self::Vivaldi => "Vivaldi",
            Self::Opera => "Opera",
        }
    }

    /// Where it keeps the cookie databases of its profiles, or, for Firefox,
    /// its list of profiles. `{channel}` stands for each of [`CHANNELS`].
    fn paths(self) -> &'static [&'static str] {
        match self {
            Self::Firefox => &[
                "~/snap/firefox/common/.mozilla/firefox",
                "~/.mozilla/firefox",
                "~/.var/app/org.mozilla.firefox/.mozilla/firefox",
                // Where Firefox 147 and later put new profiles.
                "~/.config/mozilla/firefox",
            ],
            Self::Brave => &[
                "~/snap/brave/*/.config/BraveSoftware/Brave-Browser/Default/Cookies",
                "~/.config/BraveSoftware/Brave-Browser{channel}/Default/Cookies",
                "~/.config/BraveSoftware/Brave-Browser{channel}/Profile */Cookies",
                "~/.var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser{channel}/Default/Cookies",
                "~/.var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser{channel}/Profile */Cookies",
            ],
            Self::Chrome => &[
                "~/.config/google-chrome{channel}/Default/Cookies",
                "~/.config/google-chrome{channel}/Profile */Cookies",
                "~/.var/app/com.google.Chrome/config/google-chrome{channel}/Default/Cookies",
                "~/.var/app/com.google.Chrome/config/google-chrome{channel}/Profile */Cookies",
            ],
            Self::Chromium => &[
                "~/snap/chromium/common/chromium/Default/Cookies",
                "~/.config/chromium/Default/Cookies",
                "~/.config/chromium/Profile */Cookies",
                "~/.var/app/org.chromium.Chromium/config/chromium/Default/Cookies",
                "~/.var/app/org.chromium.Chromium/config/chromium/Profile */Cookies",
            ],
            Self::Edge => &[
                "~/.config/microsoft-edge{channel}/Default/Cookies",
                "~/.config/microsoft-edge{channel}/Profile */Cookies",
                "~/.var/app/com.microsoft.Edge/config/microsoft-edge{channel}/Default/Cookies",
                "~/.var/app/com.microsoft.Edge/config/microsoft-edge{channel}/Profile */Cookies",
            ],
            Self::Vivaldi => &[
                "~/.config/vivaldi/Default/Cookies",
                "~/.config/vivaldi/Profile */Cookies",
                "~/.config/vivaldi-snapshot/Default/Cookies",
                "~/.config/vivaldi-snapshot/Profile */Cookies",
                "~/.var/app/com.vivaldi.Vivaldi/config/vivaldi/Default/Cookies",
                "~/.var/app/com.vivaldi.Vivaldi/config/vivaldi/Profile */Cookies",
            ],
            Self::Opera => &[
                "~/snap/opera/*/.config/opera/Default/Cookies",
                "~/snap/opera/*/.config/opera/Cookies",
                "~/.config/opera/Default/Cookies",
                "~/.config/opera/Cookies",
                "~/.var/app/com.opera.Opera/config/opera/Default/Cookies",
                "~/.var/app/com.opera.Opera/config/opera/Cookies",
                "~/snap/opera-beta/*/.config/opera/Default/Cookies",
                "~/snap/opera-beta/*/.config/opera/Cookies",
                "~/.config/opera-beta/Default/Cookies",
                "~/.config/opera-beta/Cookies",
                "~/.var/app/com.opera.Opera/config/opera-beta/Default/Cookies",
                "~/.var/app/com.opera.Opera/config/opera-beta/Cookies",
                "~/snap/opera-developer/*/.config/opera/Default/Cookies",
                "~/snap/opera-developer/*/.config/opera/Cookies",
                "~/.config/opera-developer/Default/Cookies",
                "~/.config/opera-developer/Cookies",
                "~/.var/app/com.opera.Opera/config/opera-developer/Default/Cookies",
                "~/.var/app/com.opera.Opera/config/opera-developer/Cookies",
            ],
        }
    }

    /// What its key is filed under in the keyring, for Chromium's family.
    fn safe_storage(self) -> Option<keyring::SafeStorage> {
        use keyring::{BRAVE, CHROME, CHROMIUM};
        match self {
            Self::Firefox => None,
            Self::Brave => Some(BRAVE),
            Self::Chrome | Self::Vivaldi => Some(CHROME),
            Self::Chromium | Self::Edge | Self::Opera => Some(CHROMIUM),
        }
    }
}

/// The release channels that some browsers have a folder each for.
const CHANNELS: [&str; 4] = ["", "-beta", "-dev", "-nightly"];

/// A browser profile that is signed in to the service.
#[derive(Clone)]
pub struct Login {
    /// The browser.
    pub browser: Browser,
    /// The profile's name, where the browser has several.
    pub profile: Option<String>,
    /// All its cookies for the wanted domains.
    pub cookies: Vec<Cookie>,
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A profile's name is often the user's.
        f.debug_struct("Login")
            .field("browser", &self.browser)
            .field("cookies", &self.cookies.len())
            .finish_non_exhaustive()
    }
}

/// A browser that is there but could not be read, to tell the user. It holds
/// no reason, since that could hold a path or a value.
#[derive(Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The browser.
    pub browser: Browser,
    /// The profile's name, where the browser has several.
    pub profile: Option<String>,
}

impl fmt::Debug for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Unreadable")
            .field("browser", &self.browser)
            .finish_non_exhaustive()
    }
}

/// What a search found.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// The profiles that are signed in.
    pub logins: Vec<Login>,
    /// What could not be read.
    pub unreadable: Vec<Unreadable>,
}

/// [`find_blocking`], on tokio's thread for blocking work.
pub async fn find(wanted: Wanted) -> Found {
    match tokio::task::spawn_blocking(move || find_blocking(&wanted)).await {
        Ok(found) => found,
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        // The runtime is shutting down.
        Err(_) => Found::default(),
    }
}

/// Reads the browsers on this computer. It blocks, and it may make the system
/// ask the user to unlock the keyring.
#[must_use]
pub fn find_blocking(wanted: &Wanted) -> Found {
    match std::env::var_os("HOME") {
        Some(home) if cfg!(target_os = "linux") => {
            search(Path::new(&home), wanted, &mut keyring::passwords)
        }
        _ => Found::default(),
    }
}

/// A cookie database, and what to call its profile.
struct Profile {
    database: PathBuf,
    name: String,
}

/// The passwords that the keyring has for a browser, or `Err` if it is locked
/// or refuses.
type Keyring<'a> = dyn FnMut(keyring::SafeStorage) -> Result<keyring::Passwords, ()> + 'a;

fn search(home: &Path, wanted: &Wanted, keyring: &mut Keyring) -> Found {
    let mut found = Found::default();
    // Without a domain every cookie would be read.
    let domains: Vec<String> = wanted
        .domains
        .iter()
        .map(|domain| domain.trim_start_matches('.').to_ascii_lowercase())
        .filter(|domain| is_domain(domain))
        .collect();
    if domains.is_empty() || wanted.signed_in.is_empty() {
        return found;
    }
    // Each entry is asked for once, so that a refusal is not asked again.
    let mut answers = BTreeMap::new();
    for browser in Browser::ALL {
        let (profiles, failed) = profiles(browser, home);
        if failed {
            found.unreadable.push(Unreadable {
                browser,
                profile: None,
            });
        }
        let several = profiles.len() > 1;
        for Profile { database, name } in profiles {
            let profile = several.then_some(name);
            // The errors can hold a path or a value, so they are dropped.
            let read = match browser.safe_storage() {
                None => database::firefox(&database, &domains).map(|mut cookies| {
                    // After the database, so that they win.
                    if let Some(folder) = database.parent() {
                        cookies.extend(session::cookies(folder));
                    }
                    cookies
                }),
                Some(entry) => database::chromium(&database, &domains, &mut || {
                    answers
                        .entry(entry.application)
                        .or_insert_with(|| keyring(entry))
                        .clone()
                }),
            };
            let Ok(cookies) = read else {
                found.unreadable.push(Unreadable { browser, profile });
                continue;
            };
            let cookies = keep(cookies, &domains, now());
            let mut marks = cookies
                .iter()
                .filter(|cookie| wanted.signed_in.contains(&cookie.name))
                .peekable();
            if marks.peek().is_none() {
                continue;
            }
            if marks.any(|cookie| !cookie.value().is_empty()) {
                found.logins.push(Login {
                    browser,
                    profile,
                    cookies,
                });
            } else {
                // Encrypted in a way that is not known here.
                found.unreadable.push(Unreadable { browser, profile });
            }
        }
    }
    found
}

/// Whether a cookie's host is one of the domains or below one.
fn wanted_host(host: &str, domains: &[String]) -> bool {
    let host = host.trim_start_matches('.').to_ascii_lowercase();
    domains.iter().any(|domain| {
        host.strip_suffix(domain.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    })
}

/// Drops other domains and expired cookies, and keeps the last of those that
/// share a domain, path and name.
fn keep(cookies: Vec<Cookie>, domains: &[String], now: u64) -> Vec<Cookie> {
    let mut kept = BTreeMap::new();
    for mut cookie in cookies {
        // Newer Firefox counts in milliseconds.
        cookie.expires = cookie
            .expires
            .map(|at| if at > 100_000_000_000 { at / 1000 } else { at });
        if !wanted_host(&cookie.domain, domains) || cookie.expires.is_some_and(|at| at <= now) {
            continue;
        }
        let key = (
            cookie.domain.clone(),
            cookie.path.clone(),
            cookie.name.clone(),
        );
        kept.insert(key, cookie);
    }
    kept.into_values().collect()
}

fn is_domain(domain: &str) -> bool {
    domain.contains('.')
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The profiles with a cookie database, and whether some place could not be
/// looked into.
fn profiles(browser: Browser, home: &Path) -> (Vec<Profile>, bool) {
    let mut profiles = Vec::new();
    let mut seen = HashSet::new();
    let mut failed = false;
    for path in browser.paths() {
        for channel in CHANNELS {
            let path = path.replace("{channel}", channel);
            for place in expand(home, &path, &mut failed) {
                let in_place = if browser == Browser::Firefox {
                    firefox_profiles(&place, &mut failed)
                } else {
                    chromium_profile(place, &mut failed).into_iter().collect()
                };
                for mut profile in in_place {
                    let real = fs::canonicalize(&profile.database)
                        .unwrap_or_else(|_| profile.database.clone());
                    if seen.insert(real) {
                        if let Some(variant) = variant(&path) {
                            profile.name = format!("{} ({variant})", profile.name);
                        }
                        profiles.push(profile);
                    }
                }
            }
        }
    }
    (profiles, failed)
}

/// Tells apart installations of one browser.
fn variant(path: &str) -> Option<&'static str> {
    [
        ("/.var/app/", "Flatpak"),
        ("/snap/", "Snap"),
        ("beta", "Beta"),
        ("-dev", "Dev"),
        ("developer", "Developer"),
        ("-nightly", "Nightly"),
        ("snapshot", "Snapshot"),
    ]
    .into_iter()
    .find_map(|(part, name)| path.contains(part).then_some(name))
}

/// The places that a path of a browser stands for, whether they exist or not.
/// A part with a `*` stands for the folders that fit.
fn expand(home: &Path, path: &str, failed: &mut bool) -> Vec<PathBuf> {
    let Some(path) = path.strip_prefix("~/") else {
        return Vec::new();
    };
    let mut places = vec![home.to_path_buf()];
    for part in path.split('/') {
        // Snap keeps copies for older versions beside `current`.
        let part = if part == "*" { "current" } else { part };
        let Some((start, end)) = part.split_once('*') else {
            for place in &mut places {
                place.push(part);
            }
            continue;
        };
        let mut next = Vec::new();
        for place in places {
            match fs::read_dir(&place) {
                Ok(entries) => next.extend(entries.filter_map(Result::ok).filter_map(|entry| {
                    let name = entry.file_name();
                    let name = name.to_str()?;
                    (name.starts_with(start) && name.ends_with(end)).then(|| entry.path())
                })),
                Err(error) => *failed |= !absent(error.kind()),
            }
        }
        next.sort();
        places = next;
    }
    places
}

fn absent(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn exists(path: &Path, failed: &mut bool) -> bool {
    match fs::metadata(path) {
        Ok(_) => true,
        Err(error) => {
            *failed |= !absent(error.kind());
            false
        }
    }
}

fn chromium_profile(database: PathBuf, failed: &mut bool) -> Option<Profile> {
    if !exists(&database, failed) {
        return None;
    }
    let folder = database.parent()?;
    let key = folder.file_name()?.to_str()?.to_owned();
    // The name that the user sees is in the browser's settings.
    let name = folder
        .parent()
        .and_then(|data| fs::read(data.join("Local State")).ok())
        .and_then(|state| serde_json::from_slice::<serde_json::Value>(&state).ok())
        .and_then(|state| {
            state["profile"]["info_cache"][&key]["name"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or(key);
    Some(Profile { database, name })
}

/// The profiles that `profiles.ini` lists.
fn firefox_profiles(root: &Path, failed: &mut bool) -> Vec<Profile> {
    let list = match fs::read_to_string(root.join("profiles.ini")) {
        Ok(list) => list,
        Err(error) => {
            *failed |= !absent(error.kind());
            return Vec::new();
        }
    };
    let mut sections: Vec<BTreeMap<&str, &str>> = Vec::new();
    let mut in_profile = false;
    for line in list.lines().map(str::trim) {
        if line.starts_with('[') {
            in_profile = line.starts_with("[Profile");
            if in_profile {
                sections.push(BTreeMap::new());
            }
        } else if in_profile
            && let Some((key, value)) = line.split_once('=')
            && let Some(section) = sections.last_mut()
        {
            section.insert(key, value);
        }
    }
    sections
        .iter()
        .filter_map(|section| {
            let path = section.get("Path")?;
            // `join` keeps an absolute path as it is.
            let database = root.join(path).join("cookies.sqlite");
            let name = (*section.get("Name").unwrap_or(path)).to_owned();
            exists(&database, failed).then_some(Profile { database, name })
        })
        .collect()
}

#[cfg(test)]
mod tests;
