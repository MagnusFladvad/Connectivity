//! Files on this computer: where an app keeps its own, and what it saves for
//! the user.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// An app's folder for what it stores: `$XDG_DATA_HOME/connectivity/<app>`.
#[must_use]
pub fn data_folder(app: &str) -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| ".".into());
    base.join("connectivity").join(app)
}

/// Replaces a file with `bytes`, whole or not at all, for the user's eyes only.
pub fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    // Several may write at once, each to its own.
    static WRITTEN: AtomicUsize = AtomicUsize::new(0);
    let number = WRITTEN.fetch_add(1, Ordering::Relaxed);
    let part = file.with_extension(format!("{}.{number}.part", std::process::id()));
    // A new file every time: one left behind could be readable by others, or a
    // link to somewhere else, and the mode only applies to a new file.
    match std::fs::remove_file(&part) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&part)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    std::fs::rename(&part, file)
}

/// A file's name made of a name that someone else may have given, so that it
/// can't lead out of a folder. `otherwise` is for one that has nothing left.
#[must_use]
pub fn safe_name(name: &str, ending: &str, otherwise: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| if c == '/' || c.is_control() { '_' } else { c })
        .take(60)
        .collect();
    let safe = safe.trim().trim_start_matches('.');
    format!(
        "{}.{ending}",
        if safe.is_empty() { otherwise } else { safe }
    )
}

/// Writes a new file that only the user can read. Never over another: a number
/// is added.
pub fn save_new(folder: &Path, name: &str, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let (start, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut number = 1;
    loop {
        let path = folder.join(match number {
            1 => name.to_owned(),
            _ => format!("{start} ({number}).{ending}"),
        });
        let new = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);
        match new {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_saved_file_never_leaves_its_folder_or_replaces_another() {
        let safe = |name| safe_name(name, "ics", "Calendar");
        assert_eq!(safe("Work"), "Work.ics");
        assert_eq!(safe("../../etc/x"), "_.._etc_x.ics");
        assert_eq!(safe(" .. "), "Calendar.ics");
        let folder = tempfile::tempdir().expect("a folder");
        for expected in ["Work.ics", "Work (2).ics", "Work (3).ics"] {
            let path = save_new(folder.path(), "Work.ics", expected).expect("writes");
            assert_eq!(path, folder.path().join(expected));
            assert_eq!(std::fs::read_to_string(path).expect("reads"), expected);
        }
    }

    #[test]
    fn only_the_user_can_read_what_is_stored() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("calendar/settings.json");
        write_private(&file, b"one").expect("writes");
        write_private(&file, b"two").expect("replaces");
        assert_eq!(std::fs::read(&file).expect("reads"), b"two");
        let mode = |path: &Path| path.metadata().expect("is there").permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(file.parent().expect("a folder")), 0o700);
        let inside = std::fs::read_dir(file.parent().expect("a folder")).expect("lists");
        assert_eq!(inside.count(), 1, "nothing is left behind");
    }
}
