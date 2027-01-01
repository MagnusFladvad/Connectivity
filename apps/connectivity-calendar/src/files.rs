//! Files on this computer: where the app keeps its own, and what it exports.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// The app's folder for what it stores: `$XDG_DATA_HOME/connectivity/calendar`.
/// Nothing from the calendars is ever in it.
#[must_use]
pub fn data_folder() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| ".".into());
    base.join("connectivity/calendar")
}

/// Replaces a file with `bytes`, whole or not at all, for the user's eyes only.
pub(crate) fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    // Several apps may write at once, each to its own.
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&part)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    std::fs::rename(&part, file)
}

/// The name of a calendar's file. Someone else may have named the calendar, so
/// the name must not lead out of a folder.
#[must_use]
pub fn file_name(calendar: &str) -> String {
    let safe: String = calendar
        .chars()
        .map(|c| if c == '/' || c.is_control() { '_' } else { c })
        .take(60)
        .collect();
    let safe = safe.trim().trim_start_matches('.');
    format!("{}.ics", if safe.is_empty() { "Calendar" } else { safe })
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
    use super::*;

    #[test]
    fn an_export_never_leaves_its_folder_or_replaces_a_file() {
        assert_eq!(file_name("Work"), "Work.ics");
        assert_eq!(file_name("../../etc/x"), "_.._etc_x.ics");
        assert_eq!(file_name(" .. "), "Calendar.ics");
        let folder = tempfile::tempdir().expect("a folder");
        for expected in ["Work.ics", "Work (2).ics", "Work (3).ics"] {
            let path = save_new(folder.path(), "Work.ics", expected).expect("writes");
            assert_eq!(path, folder.path().join(expected));
            assert_eq!(std::fs::read_to_string(path).expect("reads"), expected);
        }
    }
}
