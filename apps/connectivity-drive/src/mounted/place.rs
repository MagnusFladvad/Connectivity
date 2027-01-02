//! Places for mounts on this computer: which may be used, and how they are
//! cleaned up.

use std::fs::Metadata;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};

use nix::unistd::{AccessFlags, access, getuid};

use super::fuse::NAME;
use crate::{Mount, Problem, Spot};

/// Mounts something at a place, or moves its mount there.
pub fn set_mount(
    mounts: &mut Vec<Mount>,
    what: Spot,
    is_folder: bool,
    at: PathBuf,
) -> Result<(), Problem> {
    let old = mounts.iter().position(|mount| mount.what == what);
    // Its own place holds what is mounted there, so it isn't checked again.
    if old.is_some_and(|old| mounts[old].at == at) {
        return Ok(());
    }
    let mut others = mounts.clone();
    if let Some(old) = old {
        others.remove(old);
    }
    check_place(is_folder, &at, &others)?;
    let mount = Mount { what, at };
    match old {
        Some(old) => mounts[old] = mount,
        None => mounts.push(mount),
    }
    Ok(())
}

/// Whether something can be mounted at a place: a folder, or else a file.
/// `mounts` are the other ones. A place must be free, or an empty folder (or an
/// empty file) of the user's own.
pub fn check_place(what_is_folder: bool, at: &Path, mounts: &[Mount]) -> Result<(), Problem> {
    let no = |why: String| Err(Problem::other(why));
    let is_plain = |part| matches!(part, Component::RootDir | Component::Normal(_));
    let (Some(parent), true) = (at.parent(), at.is_absolute()) else {
        return no("The place must be a full path, such as /home/me/Drive.".to_owned());
    };
    if !at.components().all(is_plain) {
        return no("The place must be a full path without \"..\" in it.".to_owned());
    }
    not_taken(at, mounts)?;
    let place = at.display();
    let kind = if what_is_folder { "folder" } else { "file" };
    let about = match at.symlink_metadata() {
        Ok(about) => Some(about),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return no(format!("{place} can't be used: {error}.")),
    };
    let parent_about = match parent.metadata() {
        Ok(about) if about.is_dir() => about,
        Ok(_) => return no(format!("{} is not a folder.", parent.display())),
        Err(_) => {
            return no(format!(
                "There is no folder {}. Make it first, or choose another place.",
                parent.display()
            ));
        }
    };
    // The same place can have several names.
    if let Ok(real) = parent.canonicalize()
        && let Some(name) = at.file_name()
    {
        not_taken(&real.join(name), mounts)?;
    }
    let Some(about) = about else {
        if access(parent, AccessFlags::W_OK | AccessFlags::X_OK).is_ok() {
            return Ok(());
        }
        let make = if what_is_folder { "mkdir" } else { "touch" };
        let place = quoted(at);
        return no(format!(
            "You may not make a {kind} in {}. Make it in a terminal, and then try again: \
             sudo {make} {place} && sudo chown \"$USER\" {place}",
            parent.display()
        ));
    };
    if about.is_symlink() {
        return no(format!("{place} is a link. Choose the place it leads to."));
    }
    if what_is_folder != about.is_dir() || !(about.is_dir() || about.is_file()) {
        return no(format!("There is something else than a {kind} at {place}."));
    }
    if about.is_dir() && about.dev() != parent_about.dev() {
        return no(format!("Something else is mounted at {place}."));
    }
    if about.uid() != getuid().as_raw() {
        return no(format!(
            "The {kind} {place} is not yours. Change that in a terminal, and then try again: \
             sudo chown \"$USER\" {}",
            quoted(at)
        ));
    }
    if !is_empty(at, &about)? {
        return no(format!(
            "There is something in {place}. Choose an empty {kind}, or a place where nothing is."
        ));
    }
    Ok(())
}

/// Whether a place is apart from the mounts.
fn not_taken(at: &Path, mounts: &[Mount]) -> Result<(), Problem> {
    for mount in mounts {
        let other = mount.at.display();
        if mount.at == at {
            return Err(Problem::other(format!(
                "Something of Drive is at {other} already."
            )));
        }
        if at.starts_with(&mount.at) {
            return Err(Problem::other(format!(
                "{} is inside {other}, where Drive shows something already.",
                at.display()
            )));
        }
        if mount.at.starts_with(at) {
            return Err(Problem::other(format!(
                "Drive shows something at {other} already, which is inside {}.",
                at.display()
            )));
        }
    }
    Ok(())
}

fn is_empty(at: &Path, about: &Metadata) -> std::io::Result<bool> {
    if about.is_dir() {
        Ok(std::fs::read_dir(at)?.next().is_none())
    } else {
        Ok(about.len() == 0)
    }
}

/// A path as a shell takes it.
fn quoted(path: &Path) -> String {
    let path = path.display().to_string();
    let is_simple = |c: char| c.is_alphanumeric() || "/._-".contains(c);
    if path.chars().all(is_simple) {
        path
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// Makes the place if nothing is there. Returns whether it did.
pub(super) fn make(is_folder: bool, at: &Path) -> std::io::Result<bool> {
    let made = if is_folder {
        std::fs::create_dir(at)
    } else {
        std::fs::File::create_new(at).map(drop)
    };
    match made {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// Removes a place that we made, if it is still empty.
pub(super) fn remove(at: &Path) {
    let Ok(about) = at.symlink_metadata() else {
        return;
    };
    if about.is_dir() {
        let _ = std::fs::remove_dir(at);
    } else if about.is_file() && about.len() == 0 {
        let _ = std::fs::remove_file(at);
    }
}

/// Waits beside this program, and takes a mount away when it crashes: its input
/// closes then. Another program may have mounted something there since, so it
/// looks first whether the mount is dead. A place with a mount can't be removed.
pub(super) fn helper(at: &Path, is_made: bool) -> std::io::Result<Child> {
    const WAIT: &str = r#"read -r _
        stat -- "$1" >/dev/null 2>&1 || fusermount3 -u -z -q -- "$1"
        [ "$2" = made ] || exit
        if [ -d "$1" ]; then rmdir -- "$1"; elif [ ! -s "$1" ]; then rm -f -- "$1"; fi"#;
    Command::new("sh")
        .args(["-c", WAIT, "sh"])
        .arg(at)
        .arg(if is_made { "made" } else { "found" })
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // It goes on when a terminal stops the program.
        .process_group(0)
        .spawn()
}

/// Takes away the mounts of ours whose program is gone.
pub(super) fn clean() {
    let Ok(mounts) = std::fs::read("/proc/self/mountinfo") else {
        return;
    };
    for line in mounts.split(|&byte| byte == b'\n') {
        let Some(at) = ours(line) else { continue };
        let is_dead = std::fs::metadata(&at)
            .is_err_and(|error| error.raw_os_error() == Some(nix::errno::Errno::ENOTCONN as i32));
        if is_dead {
            let _ = Command::new("fusermount3")
                .args(["-u", "-z", "-q", "--"])
                .arg(&at)
                .status();
        }
    }
}

/// The place of a mount of ours, by a line of the system's list.
fn ours(line: &[u8]) -> Option<PathBuf> {
    let words: Vec<&[u8]> = line.split(|&byte| byte == b' ').collect();
    let after = words.iter().position(|word| *word == b"-")?;
    let is_ours = words.get(after + 2).copied() == Some(NAME.as_bytes());
    // Spaces and the like are written as numbers of three digits.
    let written = words.get(4).filter(|_| is_ours)?;
    let mut at = Vec::new();
    let mut rest = *written;
    while let Some((&byte, next)) = rest.split_first() {
        let digits = next.get(..3).filter(|_| byte == b'\\');
        let number = digits.and_then(|digits| std::str::from_utf8(digits).ok());
        if let Some(number) = number.and_then(|number| u8::from_str_radix(number, 8).ok()) {
            at.push(number);
            rest = &next[3..];
        } else {
            at.push(byte);
            rest = next;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(at)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Spot;

    fn refused(what_is_folder: bool, at: &Path, mounts: &[Mount]) -> String {
        check_place(what_is_folder, at, mounts)
            .expect_err("is refused")
            .to_string()
    }

    #[test]
    fn only_free_and_empty_places_are_taken() {
        let folder = tempfile::tempdir().expect("a folder");
        let under = folder.path();
        let drive = under.join("drive");
        assert_eq!(check_place(true, &drive, &[]), Ok(()));
        assert_eq!(check_place(false, &drive, &[]), Ok(()));
        assert!(!drive.exists());
        std::fs::create_dir(&drive).expect("makes");
        assert_eq!(check_place(true, &drive, &[]), Ok(()));
        assert!(refused(false, &drive, &[]).contains("something else than a file"));
        std::fs::write(drive.join("a"), "").expect("writes");
        assert!(refused(true, &drive, &[]).contains("There is something in"));
        let file = under.join("a.txt");
        std::fs::write(&file, "").expect("writes");
        assert_eq!(check_place(false, &file, &[]), Ok(()));
        std::fs::write(&file, "x").expect("writes");
        assert!(refused(false, &file, &[]).contains("There is something in"));
        assert!(refused(true, Path::new("drive"), &[]).contains("full path"));
        assert!(refused(true, &under.join("../x"), &[]).contains(".."));
        assert!(refused(true, &under.join("no/x"), &[]).contains("There is no folder"));
        let link = under.join("link");
        std::os::unix::fs::symlink(&drive, &link).expect("links");
        assert!(refused(true, &link, &[]).contains("is a link"));
        assert!(refused(true, Path::new("/proc"), &[]).contains("Something else is mounted"));
    }

    #[test]
    fn mounts_stay_apart() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path().join("drive");
        let mounts = [Mount {
            what: Spot::Everything,
            at: at.clone(),
        }];
        assert!(refused(true, &at, &mounts).contains("already"));
        assert!(refused(true, &at.join("x"), &mounts).contains("is inside"));
        assert!(refused(true, folder.path(), &mounts).contains("is inside"));
        let link = folder.path().join("link");
        std::os::unix::fs::symlink(folder.path(), &link).expect("links");
        assert!(refused(true, &link.join("drive"), &mounts).contains("already"));
    }

    #[test]
    fn a_path_is_quoted_for_the_shell() {
        assert_eq!(quoted(Path::new("/mnt/drive")), "/mnt/drive");
        assert_eq!(quoted(Path::new("/mnt/it's me")), r"'/mnt/it'\''s me'");
    }

    #[test]
    fn our_mounts_are_known_in_the_systems_list() {
        let line =
            br"36 35 0:31 / /mnt/my\040drive rw,nosuid shared:1 - fuse.sshfs connectivity-drive rw";
        assert_eq!(ours(line), Some(PathBuf::from("/mnt/my drive")));
        let other = b"36 35 0:31 / /mnt/x rw - fuse.sshfs someone@host: rw";
        assert_eq!(ours(other), None);
    }
}
