//! A file that is open in another program.
//!
//! The copy on this computer has no name, so nothing but this module's own
//! process can reach it, and the system deletes it when that process ends,
//! whatever the reason. `connectivity-drive opened` is that process: one for
//! each file. It shows the copy, read only, at a place in memory, opens it in
//! the user's program for it, and ends when that program has closed it.
//!
//! Many programs read a file once and let go of it while they still show it. So
//! a file counts as closed when every program that opened it has ended, and not
//! when nobody reads it.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use accounts_client::App;
use fuser::{
    AccessFlags, Config, Errno, FileAttr, FileHandle, FileType, Filesystem, FopenFlags, Generation,
    INodeNo, LockOwner, MountOption, OpenAccMode, OpenFlags, ReplyAttr, ReplyData, ReplyDirectory,
    ReplyEmpty, ReplyEntry, ReplyOpen, Request, SessionACL,
};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::Problem;
use crate::files::local_name;

/// How often to look whether the programs still run.
const LOOK: Duration = Duration::from_millis(300);
/// How long a file stays after the last program ended: the one that ended may
/// have started another one with it.
const AFTER: Duration = Duration::from_secs(2);
/// How long to wait for a first program. The user may be asked which.
const FIRST: Duration = Duration::from_mins(3);
/// What the process says once the file is there.
const READY: &str = "ready";
/// How it ends when the desktop has no program for the file.
const NO_PROGRAM: u8 = 3;
/// How long a file stays at least. A program may look at it first, and only
/// then start the one that shows it.
const LEAST: Duration = Duration::from_secs(10);
/// Programs that only pass a file on, or look what kind it is. Some of them go
/// on for as long as the user is signed in. They count only while they have it
/// open.
const PASSING: &[&str] = &[
    "exo-open",
    "file",
    "gio",
    "gnome-shell",
    "kfmclient",
    "klauncher",
    "mimeopen",
    "mimetype",
    "plasmashell",
    "xdg-desktop-por",
    "xdg-document-po",
    "xdg-mime",
    "xdg-open",
];

/// How files are opened: where they are shown, and by which program.
#[derive(Clone, Debug)]
pub struct Opener {
    under: PathBuf,
    program: Option<PathBuf>,
}

/// A file that is open. Dropping it changes nothing: the user's program has it.
pub(crate) struct Opened {
    child: tokio::process::Child,
}

impl Opener {
    /// The one of this user.
    #[must_use]
    pub fn of_user() -> Self {
        // Next to the accounts' socket: a folder in memory.
        let under = accounts_client::socket_path().with_file_name("drive-open");
        Self::at(&under, App::Drive.find())
    }

    /// One that shows files under this folder, and is this program.
    #[must_use]
    pub fn at(under: &Path, program: Option<PathBuf>) -> Self {
        Self {
            under: under.to_owned(),
            program,
        }
    }

    /// The folder that files are shown in.
    pub(crate) fn under(&self) -> &Path {
        &self.under
    }

    /// Opens a file without a name in the user's program for files that are
    /// called `name`.
    pub(crate) async fn open(&self, name: &str, copy: File) -> Result<Opened, Problem> {
        let program = self
            .program
            .as_ref()
            .ok_or_else(|| Problem::local("Drive's program is gone.".to_owned()))?;
        let mut command = Command::new(program);
        command
            .arg("opened")
            .arg(&self.under)
            .arg(name)
            .stdin(copy)
            .stdout(Stdio::piped())
            // A group of its own: the file stays open when Drive is closed.
            .process_group(0);
        let mut child = tokio::process::Command::from(command).spawn()?;
        let mut said = String::new();
        if let Some(out) = child.stdout.take() {
            BufReader::new(out).read_line(&mut said).await?;
        }
        if said.trim() == READY {
            return Ok(Opened { child });
        }
        let _ = child.wait().await;
        Err(Problem::other(
            "The file can't be shown to other programs. Drive needs the system's FUSE (the \
             package fuse3) for it."
                .to_owned(),
        ))
    }
}

impl Opened {
    /// Waits until the user closed it.
    pub(crate) async fn closed(mut self) -> Result<(), Problem> {
        let status = self.child.wait().await?;
        if status.code() == Some(i32::from(NO_PROGRAM)) {
            return Err(Problem::local(
                "there is no program to open it with".to_owned(),
            ));
        }
        Ok(())
    }
}

/// What `connectivity-drive opened` does. The file is its input. Returns how
/// the process ends.
pub fn serve(under: &Path, name: &str) -> Result<u8, Problem> {
    use std::os::fd::AsFd;
    let copy = File::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    std::fs::create_dir_all(under)?;
    clean(under);
    // Its name has the number of this process, so that it is known later
    // whether anything still shows it.
    let at = tempfile::Builder::new()
        .prefix(&format!("{}-", std::process::id()))
        .tempdir_in(under)?;
    let users = Arc::new(Mutex::new(Users::default()));
    let one = One {
        name: local_name(name),
        size: copy.metadata()?.len(),
        copy,
        when: SystemTime::now(),
        users: Arc::clone(&users),
    };
    let path = at.path().join(&one.name);
    let mut config = Config::default();
    config.acl = SessionACL::Owner;
    config.n_threads = Some(2);
    config.mount_options = vec![
        MountOption::FSName("connectivity-drive".to_owned()),
        MountOption::RO,
        MountOption::NoDev,
        MountOption::NoSuid,
        MountOption::NoExec,
        MountOption::DefaultPermissions,
    ];
    let mount = fuser::spawn_mount(one, at.path(), &config)?;
    println!("{READY}");
    std::io::stdout().flush()?;
    let opening = Command::new("xdg-open")
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut opening) = opening else {
        return Ok(NO_PROGRAM);
    };
    let started = Instant::now();
    let mut unused = None;
    let ended = loop {
        std::thread::sleep(LOOK);
        // Without a desktop that starts programs itself, this is the program.
        let passed_on = opening.try_wait()?;
        let mut users = lock(&users);
        if users.is_any() || (users.had_one && passed_on.is_none()) {
            unused = None;
            continue;
        }
        if users.had_one {
            if unused.get_or_insert_with(Instant::now).elapsed() > AFTER
                && started.elapsed() > LEAST
            {
                break 0;
            }
        } else if passed_on.is_some_and(|status| !status.success()) {
            break NO_PROGRAM;
        } else if started.elapsed() > FIRST {
            break 0;
        }
    };
    drop(mount);
    Ok(ended)
}

/// Removes the places that a crash left behind.
pub(crate) fn clean(under: &Path) {
    for left in std::fs::read_dir(under).into_iter().flatten().flatten() {
        let name = left.file_name();
        let pid = name.to_str().and_then(|name| name.split('-').next());
        let pid = pid.and_then(|pid| pid.parse().ok()).map(Pid::from_raw);
        if pid.is_some_and(|pid| kill(pid, None::<Signal>).is_ok()) {
            continue;
        }
        let _ = Command::new("fusermount3")
            .args(["-u", "-z", "-q", "--"])
            .arg(left.path())
            .status();
        let _ = std::fs::remove_dir(left.path());
    }
}

/// A process, and when it started: numbers are used again.
type Process = (u32, u64);

/// Who uses the file.
#[derive(Default)]
struct Users {
    /// The programs that opened it.
    programs: HashSet<Process>,
    /// The handles that are open now.
    open: HashSet<u64>,
    next: u64,
    had_one: bool,
}

impl Users {
    fn opened(&mut self, thread: u32) -> u64 {
        let user = program(thread);
        if let Some((process, name)) = user
            && !passes_on(&name)
        {
            self.programs.insert(process);
            self.had_one = true;
        }
        self.next += 1;
        self.open.insert(self.next);
        self.next
    }

    fn closed(&mut self, handle: u64) {
        self.open.remove(&handle);
    }

    fn is_any(&mut self) -> bool {
        self.programs
            .retain(|(id, started)| about(*id).is_some_and(|now| now.started == *started));
        !self.programs.is_empty() || !self.open.is_empty()
    }
}

/// Whether a program doesn't show files itself. The system cuts names after 15
/// letters.
fn passes_on(name: &str) -> bool {
    // Those with several, such as `gvfsd-fuse` and `kioworker6`.
    let several = ["gvfs", "kde-open", "kded", "kio"];
    PASSING.contains(&name) || several.iter().any(|start| name.starts_with(start))
}

fn lock(users: &Mutex<Users>) -> MutexGuard<'_, Users> {
    users.lock().unwrap_or_else(PoisonError::into_inner)
}

struct About {
    name: String,
    started: u64,
}

/// What `/proc/<id>/stat` says. `None` if the process is gone, or ended and
/// only waits for its parent to notice.
fn about(id: u32) -> Option<About> {
    let text = std::fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    let (start, rest) = text.rsplit_once(") ")?;
    let mut fields = rest.split(' ');
    if matches!(fields.next()?, "Z" | "X") {
        return None;
    }
    Some(About {
        name: start.split_once('(')?.1.to_owned(),
        // The 22nd, and the state was the third.
        started: fields.nth(18)?.parse().ok()?,
    })
}

/// The process of a thread, and its name.
fn program(thread: u32) -> Option<(Process, String)> {
    let status = std::fs::read_to_string(format!("/proc/{thread}/status")).ok()?;
    let id = status
        .lines()
        .find_map(|line| line.strip_prefix("Tgid:"))?
        .trim()
        .parse()
        .ok()?;
    let about = about(id)?;
    Some(((id, about.started), about.name))
}

/// A folder with one file in it.
struct One {
    name: String,
    size: u64,
    copy: File,
    when: SystemTime,
    users: Arc<Mutex<Users>>,
}

const FOLDER: INodeNo = INodeNo(1);
const FILE: INodeNo = INodeNo(2);
/// Nothing ever changes.
const TTL: Duration = Duration::from_hours(1);

impl One {
    fn attributes(&self, number: INodeNo) -> FileAttr {
        let is_file = number == FILE;
        let owner = self.copy.metadata().ok();
        FileAttr {
            ino: number,
            size: if is_file { self.size } else { 0 },
            blocks: if is_file { self.size.div_ceil(512) } else { 0 },
            atime: self.when,
            mtime: self.when,
            ctime: self.when,
            crtime: self.when,
            kind: if is_file {
                FileType::RegularFile
            } else {
                FileType::Directory
            },
            perm: if is_file { 0o400 } else { 0o500 },
            nlink: 1,
            uid: owner.as_ref().map_or(0, MetadataExt::uid),
            gid: owner.as_ref().map_or(0, MetadataExt::gid),
            rdev: 0,
            blksize: 4096,
            flags: 0,
        }
    }
}

impl Filesystem for One {
    fn lookup(&self, _: &Request, folder: INodeNo, name: &OsStr, reply: ReplyEntry) {
        if folder == FOLDER && name == OsStr::new(&self.name) {
            reply.entry(&TTL, &self.attributes(FILE), Generation(0));
        } else {
            reply.error(Errno::ENOENT);
        }
    }

    fn getattr(&self, _: &Request, number: INodeNo, _: Option<FileHandle>, reply: ReplyAttr) {
        reply.attr(&TTL, &self.attributes(number));
    }

    fn readdir(
        &self,
        _: &Request,
        _: INodeNo,
        _: FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        let entries = [
            (FOLDER, FileType::Directory, "."),
            (FOLDER, FileType::Directory, ".."),
            (FILE, FileType::RegularFile, &self.name),
        ];
        let from = usize::try_from(offset).unwrap_or(usize::MAX);
        for (next, (number, kind, name)) in (offset + 1..).zip(entries.into_iter().skip(from)) {
            if reply.add(number, next, kind, name) {
                break;
            }
        }
        reply.ok();
    }

    fn open(&self, asks: &Request, _: INodeNo, flags: OpenFlags, _: bool, reply: ReplyOpen) {
        if flags.acc_mode() != OpenAccMode::O_RDONLY {
            return reply.error(Errno::EROFS);
        }
        // They would keep a copy of it, or of a picture of it.
        if crate::readers::saves_copies(asks.pid()) {
            return reply.error(Errno::EACCES);
        }
        let handle = lock(&self.users).opened(asks.pid());
        reply.opened(FileHandle(handle), FopenFlags::FOPEN_KEEP_CACHE);
    }

    fn read(
        &self,
        _: &Request,
        _: INodeNo,
        _: FileHandle,
        offset: u64,
        size: u32,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyData,
    ) {
        let left = usize::try_from(self.size.saturating_sub(offset)).unwrap_or(usize::MAX);
        let mut bytes = vec![0; left.min(size as usize)];
        match self.copy.read_exact_at(&mut bytes, offset) {
            Ok(()) => reply.data(&bytes),
            Err(error) => reply.error(error.into()),
        }
    }

    fn release(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        _: OpenFlags,
        _: Option<LockOwner>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        lock(&self.users).closed(open.0);
        reply.ok();
    }

    fn access(&self, _: &Request, _: INodeNo, _: AccessFlags, reply: ReplyEmpty) {
        // The kernel checks the permissions itself.
        reply.ok();
    }
}
