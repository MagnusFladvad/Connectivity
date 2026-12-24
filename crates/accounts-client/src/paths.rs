//! Where the service listens.

use std::path::PathBuf;

/// Names another socket, for tests and for a second, separate set of accounts.
const SOCKET_VARIABLE: &str = "CONNECTIVITY_ACCOUNTS_SOCKET";

/// The socket of the Accounts service: `$XDG_RUNTIME_DIR/connectivity/accounts.sock`,
/// or in the user's own cache folder where there is no runtime folder.
#[must_use]
pub fn socket_path() -> PathBuf {
    if let Some(path) = std::env::var_os(SOCKET_VARIABLE) {
        return path.into();
    }
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(
        || {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".cache")
        },
        PathBuf::from,
    );
    folder.join("connectivity").join("accounts.sock")
}
