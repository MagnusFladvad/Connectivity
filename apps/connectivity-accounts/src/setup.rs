//! Where the installed service keeps its things.

use std::path::PathBuf;
use std::time::Duration;

use proton_api::PROTON;

use crate::hub::Config;
use crate::secrets::Secrets;

/// `files` keeps the sign-ins in files instead of the keyring.
const SECRETS_VARIABLE: &str = "CONNECTIVITY_SECRETS";
/// A fake Proton on this computer, for tests.
const PROTON_VARIABLE: &str = "CONNECTIVITY_TEST_PROTON";
/// How long a service nobody uses goes on.
pub const IDLE: Duration = Duration::from_mins(10);

/// The user's data folder for Accounts.
#[must_use]
pub fn folder() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        });
    data.join("connectivity").join("accounts")
}

/// Only a server on this computer may stand in for Proton: anything else would
/// be sent the user's session.
fn is_local(url: &str) -> bool {
    let port = url
        .strip_prefix("http://127.0.0.1:")
        .map(|rest| rest.trim_end_matches('/'));
    port.is_some_and(|port| port.parse::<u16>().is_ok())
}

/// The setup of the installed service.
#[must_use]
pub fn config() -> Config {
    let folder = folder();
    let in_files = std::env::var(SECRETS_VARIABLE).is_ok_and(|value| value == "files");
    let test = std::env::var(PROTON_VARIABLE)
        .ok()
        .filter(|url| is_local(url));
    let sign_in_poll = if test.is_some() {
        Duration::from_millis(200)
    } else {
        proton_auth::POLL_INTERVAL
    };
    Config {
        secrets: if in_files {
            Secrets::Files(folder.join("secrets"))
        } else {
            Secrets::Keyring
        },
        folder,
        proton: test.unwrap_or_else(|| PROTON.to_owned()),
        sign_in_poll,
        notices: true,
    }
}

#[cfg(test)]
mod tests {
    use super::is_local;

    #[test]
    fn only_this_computer_can_stand_in_for_proton() {
        assert!(is_local("http://127.0.0.1:8080/"));
        for other in [
            "http://127.0.0.1.example.org/",
            "http://127.0.0.1:80@example.org/",
            "http://localhost:80/",
            "https://example.org/",
            "",
        ] {
            assert!(!is_local(other), "{other}");
        }
    }
}
