//! Where the installed service keeps its things.

use std::path::PathBuf;
use std::time::Duration;

use proton_api::{PROTON, PROTON_MAIL};

use crate::hub::Config;
use crate::secrets::Secrets;

/// `files` keeps the sign-ins in files instead of the keyring.
const SECRETS_VARIABLE: &str = "CONNECTIVITY_SECRETS";
/// How long a service nobody uses goes on.
pub const IDLE: Duration = Duration::from_mins(10);

/// The user's data folder. Its name is from when the app was called Accounts.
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

/// The setup of the installed service.
#[must_use]
pub fn config() -> Config {
    let folder = folder();
    let in_files = std::env::var(SECRETS_VARIABLE).is_ok_and(|value| value == "files");
    Config {
        secrets: if in_files {
            Secrets::Files(folder.join("secrets"))
        } else {
            Secrets::Keyring
        },
        folder,
        proton: PROTON.to_owned(),
        proton_mail: PROTON_MAIL.to_owned(),
        sign_in_poll: proton_auth::POLL_INTERVAL,
        notices: true,
    }
}
