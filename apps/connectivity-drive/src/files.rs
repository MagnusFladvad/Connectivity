//! Where Drive keeps its own files on this computer.

use std::path::PathBuf;

pub(crate) use app_ui::files::{free_path, local_name, numbered, write_private};

/// The app's folder for what it stores.
#[must_use]
pub fn data_folder() -> PathBuf {
    app_ui::files::data_folder("drive")
}
