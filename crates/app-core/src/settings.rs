//! The user's choices in an app, in one file of its folder.

use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::files::write_private;

const FILE: &str = "settings.json";

/// The choices stored in a folder. Without any, or if they can't be read: the
/// usual ones. Mark the type `#[serde(default)]`, so that a file from before a
/// choice existed keeps the others.
#[must_use]
pub fn read<T: DeserializeOwned + Default>(folder: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(folder.join(FILE)) else {
        return T::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        tracing::warn!(%error, "can't read the settings");
        T::default()
    })
}

/// Stores the choices in a folder.
pub fn write<T: Serialize>(choices: &T, folder: &Path) -> std::io::Result<()> {
    write_private(&folder.join(FILE), &serde_json::to_vec_pretty(choices)?)
}
