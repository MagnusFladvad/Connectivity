//! Files on this computer: where the app keeps its own, and safe names for
//! what it downloads.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

/// An app's folder for what it stores: `$XDG_DATA_HOME/connectivity/{app}`.
#[must_use]
pub fn data_folder(app: &str) -> PathBuf {
    let set = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty());
    let base = set.map_or_else(
        || {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".local/share")
        },
        PathBuf::from,
    );
    base.join("connectivity").join(app)
}

/// Replaces a file with `bytes`, whole or not at all, for the user's eyes only.
pub fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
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

/// The name a downloaded item gets on this computer. Someone else may have
/// chosen its name, so it must not lead out of the folder.
#[must_use]
pub fn local_name(name: &str) -> String {
    let mut safe: String = name
        .chars()
        .map(|c| if c == '/' || c == '\0' { '_' } else { c })
        .collect();
    if matches!(safe.as_str(), "" | "." | "..") {
        safe = format!("_{safe}");
    }
    // Most file systems take 255 bytes at most; the ending is kept.
    let (start, ending) = split_ending(&safe);
    let room = 240usize.saturating_sub(ending.len());
    if start.len() > room {
        let mut cut = room;
        while !start.is_char_boundary(cut) {
            cut -= 1;
        }
        safe = format!("{}{ending}", &start[..cut]);
    }
    safe
}

/// Another name for a copy: "plan.pdf" becomes "plan (2).pdf".
#[must_use]
pub fn numbered(name: &str, number: u32) -> String {
    let (start, ending) = split_ending(name);
    format!("{start} ({number}){ending}")
}

/// A name and its ending with the dot, if it has a short one.
fn split_ending(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= 12 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// `folder/name`, numbered if something is there already.
#[must_use]
pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    (2..=u32::MAX)
        .map(|number| folder.join(numbered(name, number)))
        .find(|path| path.symlink_metadata().is_err())
        .expect("there are more numbers than files")
}

/// Where a file from a browser goes in `folder`: only ever inside it.
#[must_use]
pub fn inside(folder: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    let safe = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (safe && relative.file_name().is_some()).then(|| folder.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_leads_out_of_the_folder() {
        assert_eq!(local_name("../../.bashrc"), ".._.._.bashrc");
        assert_eq!(local_name(".."), "_..");
        assert_eq!(local_name("/etc/passwd"), "_etc_passwd");
        assert_eq!(local_name(""), "_");
        assert_eq!(local_name("plan.pdf"), "plan.pdf");
    }

    #[test]
    fn a_long_name_is_cut_and_keeps_its_ending() {
        let name = local_name(&format!("{}.pdf", "å".repeat(300)));
        assert!(name.len() <= 240, "{}", name.len());
        assert_eq!(&name[name.len() - 4..], ".pdf");
    }

    #[test]
    fn copies_are_numbered_before_the_ending() {
        assert_eq!(numbered("plan.pdf", 2), "plan (2).pdf");
        assert_eq!(numbered("Letters", 3), "Letters (3)");
        assert_eq!(numbered(".hidden", 2), ".hidden (2)");
    }

    #[test]
    fn nothing_is_overwritten() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(
            free_path(folder.path(), "a.txt"),
            folder.path().join("a.txt")
        );
        std::fs::write(folder.path().join("a.txt"), "1").expect("writes");
        std::os::unix::fs::symlink("nowhere", folder.path().join("a (2).txt")).expect("links");
        assert_eq!(
            free_path(folder.path(), "a.txt"),
            folder.path().join("a (3).txt")
        );
    }

    #[test]
    fn stored_files_are_for_the_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("deep/index.json");
        write_private(&file, b"one").expect("writes");
        write_private(&file, b"two").expect("replaces");
        assert_eq!(std::fs::read(&file).expect("reads"), b"two");
        let mode = file.metadata().expect("is there").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            std::fs::read_dir(file.parent().expect("a folder"))
                .expect("reads")
                .count(),
            1
        );
    }

    #[test]
    fn a_browser_writes_only_in_its_folder() {
        let folder = Path::new("/tmp/x");
        assert_eq!(
            inside(folder, "Trip/a.txt"),
            Some(folder.join("Trip/a.txt"))
        );
        for bad in ["", "/etc/passwd", "../a", "Trip/../../a", "./a"] {
            assert_eq!(inside(folder, bad), None, "{bad}");
        }
    }
}
