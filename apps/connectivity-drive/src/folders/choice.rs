//! Which accounts the user wants as folders, and the program that shows them.

use std::fs::{File, TryLockError};
use std::io::{Read, Seek, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use accounts_client::{AccountId, AccountInfo, App};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use crate::files::write_private;
use crate::{Hub, Problem};

/// How long a folder may take to appear or go.
const WAIT: Duration = Duration::from_secs(15);

/// The user's choice, and where things are.
#[derive(Clone, Debug)]
pub struct Folders {
    /// The IDs of the chosen accounts.
    file: PathBuf,
    /// The folder with a folder for each account.
    under: PathBuf,
    /// Held while the program runs. It has its number.
    lock: PathBuf,
    /// Makes the desktop start the program at sign-in.
    autostart: PathBuf,
    /// Drive's own program, where it is installed: an update may have replaced
    /// the file that runs.
    program: Option<PathBuf>,
}

/// Who holds the lock.
#[derive(Debug, PartialEq, Eq)]
enum Holder {
    Nobody,
    /// It is starting or ending.
    Unknown,
    Program(Pid),
}

impl Folders {
    /// The ones of this user, with Drive's own files in `hub`'s folder.
    #[must_use]
    pub fn of(hub: &Hub) -> Self {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map_or_else(
                || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"),
                PathBuf::from,
            );
        // Next to the accounts' socket: a folder in memory, which is gone when
        // the user signs out.
        let runtime = accounts_client::socket_path();
        let under = runtime.with_file_name("drive");
        Self::at(hub.folder(), &under, &config, App::Drive.find())
    }

    pub(crate) fn at(data: &Path, under: &Path, config: &Path, program: Option<PathBuf>) -> Self {
        Self {
            file: data.join("folders.json"),
            under: under.to_owned(),
            lock: under.with_extension("lock"),
            autostart: config.join(format!("autostart/{}.folders.desktop", crate::APP_ID)),
            program,
        }
    }

    fn program(&self) -> Result<&Path, Problem> {
        let gone = || Problem::Local("Drive's program is gone.".to_owned());
        self.program.as_deref().ok_or_else(gone)
    }

    pub(super) fn under(&self) -> &Path {
        &self.under
    }

    /// The accounts that are chosen.
    #[must_use]
    pub fn chosen(&self) -> Vec<AccountId> {
        let text = std::fs::read(&self.file).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    /// Where the account's folder is.
    #[must_use]
    pub fn place(&self, account: &AccountInfo) -> PathBuf {
        self.under.join(super::name(account))
    }

    /// Whether the account's folder is there now.
    #[must_use]
    pub fn is_shown(&self, account: &AccountInfo) -> bool {
        let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
        is_mounted(&mounts, &self.place(account))
    }

    /// Shows or hides an account, now and from the next sign-in on. Returns
    /// when it is done.
    pub async fn choose(&self, account: &AccountInfo, on: bool) -> Result<(), Problem> {
        let mut chosen = self.chosen();
        chosen.retain(|id| *id != account.id);
        if on {
            chosen.push(account.id.clone());
        }
        self.save(&chosen)?;
        if on || self.holder()? != Holder::Nobody {
            self.tell()?;
        }
        let started = Instant::now();
        while self.is_shown(account) != on {
            if started.elapsed() > WAIT {
                if on {
                    chosen.retain(|id| *id != account.id);
                    self.save(&chosen)?;
                    self.tell()?;
                    return Err(Problem::Other(
                        "The folder did not appear. Drive needs the system's FUSE (the package \
                         fuse3) for it."
                            .to_owned(),
                    ));
                }
                return Err(Problem::Other(
                    "The folder is still in use. It goes when the last program closes it."
                        .to_owned(),
                ));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }

    /// Forgets the accounts that are gone.
    pub(crate) fn forget_gone(&self, is_here: impl Fn(&AccountId) -> bool) -> Result<(), Problem> {
        let mut chosen = self.chosen();
        let before = chosen.len();
        chosen.retain(is_here);
        if chosen.len() != before {
            self.save(&chosen)?;
        }
        Ok(())
    }

    fn save(&self, chosen: &[AccountId]) -> Result<(), Problem> {
        let text = serde_json::to_vec(chosen).map_err(std::io::Error::from)?;
        write_private(&self.file, &text)?;
        if chosen.is_empty() {
            match std::fs::remove_file(&self.autostart) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => return Ok(()),
            }
        }
        if let Some(folder) = self.autostart.parent() {
            std::fs::create_dir_all(folder)?;
        }
        Ok(std::fs::write(&self.autostart, entry(self.program()?))?)
    }

    /// Has the program look at the choice, and starts it if it doesn't run.
    fn tell(&self) -> Result<(), Problem> {
        for _ in 0..20 {
            match self.holder()? {
                Holder::Nobody => {
                    let mut child = Command::new(self.program()?)
                        .arg("folders")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        // A group of its own, so that it outlives the window.
                        .process_group(0)
                        .spawn()?;
                    // Reaped when it ends, so it leaves no zombie behind.
                    std::thread::spawn(move || child.wait());
                    return Ok(());
                }
                Holder::Program(pid) if kill(pid, Signal::SIGHUP).is_ok() => return Ok(()),
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        Err(Problem::Other(
            "The program that shows the folders does not answer.".to_owned(),
        ))
    }

    fn holder(&self) -> Result<Holder, Problem> {
        let Ok(mut file) = File::open(&self.lock) else {
            return Ok(Holder::Nobody);
        };
        match file.try_lock_shared() {
            Ok(()) => return Ok(Holder::Nobody),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        let pid = text.trim().parse().map(Pid::from_raw);
        Ok(pid.map_or(Holder::Unknown, Holder::Program))
    }
}

/// The program that shows the folders, of which there is one.
pub(super) struct Alone {
    file: File,
}

impl Alone {
    /// `None` if another one runs.
    pub(super) fn new(folders: &Folders) -> Result<Option<Self>, Problem> {
        if let Some(folder) = folders.lock.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&folders.lock)?;
        // Someone may be looking whether it is held.
        let mut tries = 0;
        while let Err(error) = file.try_lock() {
            match error {
                TryLockError::WouldBlock if tries < 10 => tries += 1,
                TryLockError::WouldBlock => return Ok(None),
                TryLockError::Error(error) => return Err(error.into()),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        file.set_len(0)?;
        file.rewind()?;
        write!(file, "{}", std::process::id())?;
        Ok(Some(Self { file }))
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        // Or its number could be read after it is someone else's.
        let _ = self.file.set_len(0);
    }
}

/// What the desktop reads at sign-in.
fn entry(program: &Path) -> String {
    // The rules for `Exec`, and then those for text.
    let mut quoted = String::new();
    for c in program.display().to_string().chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push_str(r"\\");
                quoted.push(c);
                if c == '\\' {
                    quoted.push('\\');
                }
            }
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=Connectivity Drive folders\n\
         Comment=Shows the accounts you chose in the file explorer\n\
         Exec=\"{quoted}\" folders\nIcon={}\nNoDisplay=true\n",
        crate::APP_ID
    )
}

/// Whether `/proc/self/mounts` has something at this place. Some characters are
/// written there as octal numbers.
fn is_mounted(mounts: &str, place: &Path) -> bool {
    let mut written = String::new();
    for c in place.display().to_string().chars() {
        match c {
            ' ' | '\t' | '\n' | '\\' | '#' => {
                // Writing to a string can't fail.
                let _ = std::fmt::Write::write_fmt(
                    &mut written,
                    format_args!("\\{:03o}", u32::from(c)),
                );
            }
            c => written.push(c),
        }
    }
    mounts
        .lines()
        .any(|line| line.split(' ').nth(1) == Some(&*written))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_spaces_is_found_among_the_mounts() {
        let mounts = "tmpfs /run tmpfs rw 0 0\n\
            connectivity-drive /run/drive/Any\\040(a@example.org) fuse.sshfs ro 0 0\n";
        assert!(is_mounted(
            mounts,
            Path::new("/run/drive/Any (a@example.org)")
        ));
        assert!(!is_mounted(mounts, Path::new("/run/drive/Any")));
    }

    #[test]
    fn the_entry_for_sign_in_quotes_the_program() {
        let text = entry(Path::new("/opt/my $apps/100%/drive"));
        assert!(
            text.contains("\nExec=\"/opt/my \\\\$apps/100%%/drive\" folders\n"),
            "{text}"
        );
    }

    #[test]
    fn the_choice_is_kept_and_starts_at_sign_in_only_while_there_is_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let folders = Folders::at(
            &at.join("data"),
            &at.join("run/drive"),
            &at.join("config"),
            Some("/usr/bin/drive".into()),
        );
        assert!(folders.chosen().is_empty());
        let ids = [AccountId("a".to_owned()), AccountId("b".to_owned())];
        folders.save(&ids).expect("saves");
        assert_eq!(folders.chosen(), ids);
        assert!(folders.autostart.is_file());
        folders.forget_gone(|id| id.0 == "b").expect("forgets");
        assert_eq!(folders.chosen(), ids[1..]);
        folders.forget_gone(|_| false).expect("forgets");
        assert!(folders.chosen().is_empty() && !folders.autostart.exists());
    }

    #[test]
    fn only_one_runs_and_it_can_be_found() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let folders = Folders::at(at, &at.join("run/drive"), at, None);
        assert_eq!(folders.holder(), Ok(Holder::Nobody));
        let alone = Alone::new(&folders).expect("locks").expect("is alone");
        assert!(Alone::new(&folders).expect("tries").is_none());
        assert_eq!(folders.holder(), Ok(Holder::Program(Pid::this())));
        drop(alone);
        assert_eq!(folders.holder(), Ok(Holder::Nobody));
    }
}
