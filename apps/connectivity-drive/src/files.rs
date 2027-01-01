//! Files on this computer: where the app keeps its own, and safe names for
//! what it downloads.

use std::collections::HashSet;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// The app's folder for what it stores: `$XDG_DATA_HOME/connectivity/drive`.
#[must_use]
pub fn data_folder() -> PathBuf {
    let set = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty());
    let base = set.map_or_else(
        || {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".local/share")
        },
        PathBuf::from,
    );
    base.join("connectivity/drive")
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

/// Another name for a copy, which counts on: "plan.pdf" becomes "plan (2).pdf",
/// and that "plan (3).pdf". The first is given for which `is_taken` says no. It
/// is asked in small letters, so that no two names differ only in those.
#[must_use]
pub fn numbered(name: &str, is_folder: bool, is_taken: impl Fn(&str) -> bool) -> String {
    let (start, ending) = if is_folder {
        (name, "")
    } else {
        split_ending(name)
    };
    let (start, last) = split_number(start);
    (last + 1..=u32::MAX)
        .map(|number| format!("{start} ({number}){ending}"))
        .find(|name| !is_taken(&name.to_lowercase()))
        .expect("there are more numbers than files")
}

/// A name without the number of a copy, and that number; 1 if it has none. Four
/// digits are a year or the like.
fn split_number(name: &str) -> (&str, u32) {
    let number = || {
        let (start, number) = name.strip_suffix(')')?.rsplit_once(" (")?;
        let is_number = (1..=3).contains(&number.len())
            && number.bytes().all(|byte| byte.is_ascii_digit())
            && !start.is_empty();
        is_number.then_some((start, number.parse().ok()?))
    };
    number()
        .filter(|(_, number)| *number > 0)
        .unwrap_or((name, 1))
}

/// A name and its ending with the dot, if it has a short one. "old.tar.gz" has
/// two.
fn split_ending(name: &str) -> (&str, &str) {
    let dot = match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= 12 => dot,
        _ => return (name, ""),
    };
    let packed = name[..dot]
        .rfind('.')
        .filter(|&first| first > 0 && name[first..dot].eq_ignore_ascii_case(".tar"));
    name.split_at(packed.unwrap_or(dot))
}

/// `folder/name`, numbered if something is there already.
#[must_use]
pub fn free_path(folder: &Path, name: &str, is_folder: bool) -> PathBuf {
    let first = folder.join(name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    let taken: HashSet<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
        .collect();
    folder.join(numbered(name, is_folder, |name| {
        taken.contains(name) || folder.join(name).symlink_metadata().is_ok()
    }))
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
    fn copies_count_on_before_the_ending() {
        for (name, is_folder, taken, copy) in [
            ("ideas.txt", false, &[][..], "ideas (2).txt"),
            ("ideas.txt", false, &["ideas (2).txt"], "ideas (3).txt"),
            ("ideas (2).txt", false, &[], "ideas (3).txt"),
            (
                "ideas (9).txt",
                false,
                &["ideas (10).txt"],
                "ideas (11).txt",
            ),
            ("Ideas.TXT", false, &["ideas (2).txt"], "Ideas (3).TXT"),
            ("cv (2026).pdf", false, &[], "cv (2026) (2).pdf"),
            ("a (0).txt", false, &[], "a (0) (2).txt"),
            (" (2).txt", false, &[], " (2) (2).txt"),
            ("old.tar.gz", false, &[], "old (2).tar.gz"),
            (".hidden", false, &[], ".hidden (2)"),
            (".tar.gz", false, &[], ".tar (2).gz"),
            ("Letters", true, &["letters (2)"], "Letters (3)"),
            ("Plan v1.2", true, &[], "Plan v1.2 (2)"),
            ("Plan v1.2 (2)", true, &[], "Plan v1.2 (3)"),
        ] {
            let now = numbered(name, is_folder, |name| taken.contains(&name));
            assert_eq!(now, copy, "{name}");
        }
    }

    #[test]
    fn nothing_is_overwritten() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(
            free_path(folder.path(), "a.txt", false),
            folder.path().join("a.txt")
        );
        std::fs::write(folder.path().join("a.txt"), "1").expect("writes");
        std::os::unix::fs::symlink("nowhere", folder.path().join("a (2).txt")).expect("links");
        assert_eq!(
            free_path(folder.path(), "a.txt", false),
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
}
