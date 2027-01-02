//! A desktop for a test of a window: its own folders, and programs that only
//! note what they were asked to open, so that nothing opens for the user.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::process::Command;

use crate::Alone;

/// How long a program may take to be asked.
const PATIENCE: Duration = Duration::from_secs(30);

/// The desktop in the folder `home`. Downloads go to `home/Downloads`.
pub struct Desk {
    /// Where everything of it is.
    pub home: PathBuf,
}

impl Desk {
    /// Makes it, with stand-ins for `xdg-open` and Connectivity.
    ///
    /// # Panics
    ///
    /// If the folder can't be written to.
    #[must_use]
    pub fn new(home: &Path) -> Self {
        let config = home.join("config");
        std::fs::create_dir_all(&config).expect("makes");
        let downloads = home.join("Downloads").display().to_string();
        let set = format!("XDG_DOWNLOAD_DIR=\"{downloads}\"\n");
        std::fs::write(config.join("user-dirs.dirs"), set).expect("writes");
        let desk = Self {
            home: home.to_owned(),
        };
        for name in ["xdg-open", "connectivity"] {
            desk.program(name, &format!("echo \"asked: $1\" >'{name}.asked'"));
        }
        desk
    }

    /// Puts a program on this desktop, in place of any with its name. `does`
    /// is a shell script, run in the desktop's folder.
    ///
    /// # Panics
    ///
    /// If it can't be written.
    pub fn program(&self, name: &str, does: &str) {
        let script = format!("#!/bin/sh\ncd '{}'\n{does}\n", self.home.display());
        let program = self.home.join(name);
        std::fs::write(&program, script).expect("writes");
        let may_run = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(program, may_run).expect("may run");
    }

    /// The command that runs `app` on this desktop.
    ///
    /// # Panics
    ///
    /// Without a `PATH`.
    #[must_use]
    pub fn command(&self, app: Alone) -> Command {
        let path = std::env::var("PATH").expect("a path");
        let mut command = app.command(&self.home);
        command
            .env("PATH", format!("{}:{path}", self.home.display()))
            .env("XDG_CONFIG_HOME", self.home.join("config"))
            .env("XDG_DATA_HOME", self.home.join("data"));
        command
    }

    /// What the stand-in `name` was asked to open, once it was. The next call
    /// waits for the next time.
    ///
    /// # Panics
    ///
    /// If it isn't asked in time.
    pub async fn asked(&self, name: &str) -> String {
        let note = self.home.join(format!("{name}.asked"));
        let start = Instant::now();
        loop {
            let text = std::fs::read_to_string(&note).unwrap_or_default();
            if let Some(asked) = text.strip_prefix("asked:")
                && text.ends_with('\n')
            {
                std::fs::remove_file(&note).expect("forgets");
                return asked.trim().to_owned();
            }
            assert!(start.elapsed() < PATIENCE, "{name} is not asked");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stand_in_notes_what_it_was_asked() {
        let folder = tempfile::tempdir().expect("a folder");
        let desk = Desk::new(folder.path());
        let run = Command::new(desk.home.join("xdg-open"))
            .arg("https://example.org/a")
            .status()
            .await;
        assert!(run.expect("runs").success());
        assert_eq!(desk.asked("xdg-open").await, "https://example.org/a");
        assert!(!desk.home.join("xdg-open.asked").exists());
    }
}
