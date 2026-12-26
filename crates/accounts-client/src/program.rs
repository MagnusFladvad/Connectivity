//! The apps' programs: where they are, opening them, and a service that an
//! update left behind.

use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use tokio::net::UnixStream;

use crate::App;

/// How long a service gets to end.
const END_TIMEOUT: Duration = Duration::from_secs(5);

impl App {
    /// Its program: next to this one, which is how they are installed and how
    /// they lie after a build, or else in `PATH`. `None` if it isn't installed.
    #[must_use]
    pub fn find(self) -> Option<PathBuf> {
        let beside = std::env::current_exe()
            .ok()
            .map(|here| here.with_file_name(self.program()));
        let path = std::env::var_os("PATH").unwrap_or_default();
        let in_path = std::env::split_paths(&path).map(|folder| folder.join(self.program()));
        beside.into_iter().chain(in_path).find(|at| at.is_file())
    }

    /// Opens its window, on the desktop this program runs on.
    pub fn open(self) -> io::Result<()> {
        let program = self.find().ok_or_else(|| {
            let text = format!("{} is not installed on this computer.", self.name());
            io::Error::new(io::ErrorKind::NotFound, text)
        })?;
        let mut child = Command::new(program)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?;
        // Reaped when it ends, so it leaves no zombie behind.
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

/// Ends the service at the other end if an update has replaced its program.
/// Returns whether it did: then a new one must be started.
pub(crate) async fn end_outdated(service: &UnixStream) -> bool {
    let Some(pid) = service.peer_cred().ok().and_then(|peer| peer.pid()) else {
        return false;
    };
    if !is_outdated(pid) || kill(Pid::from_raw(pid), Signal::SIGTERM).is_err() {
        return false;
    }
    tracing::info!("the service is from before an update: starting the new one");
    let ended = async {
        while kill(Pid::from_raw(pid), None).is_ok() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(END_TIMEOUT, ended).await.is_ok()
}

/// Whether the file a process runs is gone. An update puts a new file in its
/// place, and the process goes on with the old one.
fn is_outdated(pid: i32) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::fs::read_link(format!("/proc/{pid}/exe"))
        .is_ok_and(|file| file.as_os_str().as_bytes().ends_with(b" (deleted)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_a_program_whose_file_is_gone_is_outdated() {
        let folder = tempfile::tempdir().expect("a folder");
        let copy = folder.path().join("sleep");
        std::fs::copy("/usr/bin/sleep", &copy).expect("copies");
        let mut child = Command::new(&copy).arg("60").spawn().expect("starts");
        let pid = i32::try_from(child.id()).expect("fits");
        assert!(!is_outdated(pid));
        std::fs::remove_file(&copy).expect("removes");
        assert!(is_outdated(pid));
        child.kill().expect("ends");
        child.wait().expect("ends");
    }
}
