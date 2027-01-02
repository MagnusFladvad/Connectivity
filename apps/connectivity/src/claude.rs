//! The Claude app on this computer, and whether it may use the apps. It keeps
//! its local MCP servers in a file that also holds its own settings, so only
//! our entries in it are touched.
//!
//! Seen with version 20.12914.0 on Linux. The app reads the file when it starts.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use accounts_client::{App, names};
use serde_json::{Map, Value, json};

use crate::files;

/// Where the servers are in the file.
const SERVERS: &str = "mcpServers";
const APPS: [App; 4] = [App::Accounts, App::Mail, App::Calendar, App::Drive];

/// Whether the Claude app may use the apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// There is no Claude app, or it was never opened.
    Missing,
    /// It is there.
    Here {
        /// The apps it may use.
        added: Vec<App>,
        /// The installed apps it may not use.
        left: Vec<App>,
    },
    /// Its file can't be read, and why.
    Unreadable(String),
}

impl State {
    /// In a few words, for the user.
    #[must_use]
    pub fn text(&self) -> String {
        let list = |apps: &[App]| names(apps.iter().copied());
        match self {
            Self::Missing => "Not found on this computer.".to_owned(),
            Self::Unreadable(problem) => problem.clone(),
            Self::Here { added, .. } if added.is_empty() => "Not added".to_owned(),
            Self::Here { added, left } if left.is_empty() => {
                format!("Added, with {}", list(added))
            }
            Self::Here { added, left } => {
                format!("Added, with {}, but not {}", list(added), list(left))
            }
        }
    }
}

/// The app's folder for settings.
fn folder() -> Option<PathBuf> {
    let settings = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(settings.join("Claude")).filter(|folder| folder.is_dir())
}

/// The installed apps and their programs.
fn installed() -> Vec<(App, PathBuf)> {
    let apps = APPS.into_iter();
    apps.filter_map(|app| Some((app, app.find()?))).collect()
}

/// Whether the Claude app may use the apps now.
#[must_use]
pub fn state() -> State {
    folder().map_or(State::Missing, |folder| state_in(&folder, &installed()))
}

/// Lets the Claude app use every app that is installed.
pub fn add() -> io::Result<()> {
    add_in(&here()?, &installed())
}

/// Lets it use none of them any more.
pub fn remove() -> io::Result<()> {
    remove_in(&here()?)
}

fn here() -> io::Result<PathBuf> {
    let text = "The Claude app was not found on this computer. Install it and open it once.";
    folder().ok_or_else(|| io::Error::new(ErrorKind::NotFound, text))
}

/// The app's file, or what it links to.
fn file(folder: &Path) -> PathBuf {
    let file = folder.join("claude_desktop_config.json");
    fs::canonicalize(&file).unwrap_or(file)
}

fn read(folder: &Path) -> io::Result<Map<String, Value>> {
    let strange = || {
        let text =
            "The settings file of the Claude app is not as expected, so nothing in it was changed.";
        io::Error::new(ErrorKind::InvalidData, text)
    };
    let bytes = files::read(&file(folder))?.unwrap_or_default();
    if bytes.trim_ascii().is_empty() {
        return Ok(Map::new());
    }
    let settings: Map<String, Value> = serde_json::from_slice(&bytes).map_err(|_| strange())?;
    match settings.get(SERVERS) {
        None | Some(Value::Object(_)) => Ok(settings),
        Some(_) => Err(strange()),
    }
}

fn write(folder: &Path, settings: &Map<String, Value>) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;
    app_core::files::write_private(&file(folder), &bytes)
}

fn state_in(folder: &Path, installed: &[(App, PathBuf)]) -> State {
    let settings = match read(folder) {
        Ok(settings) => settings,
        Err(error) => return State::Unreadable(error.to_string()),
    };
    // An entry for a program that is somewhere else now doesn't work.
    let is_added = |(app, program): &&(App, PathBuf)| {
        let entry = settings.get(SERVERS).and_then(|all| all.get(app.program()));
        entry
            .and_then(|entry| entry["command"].as_str())
            .map(Path::new)
            == Some(program)
    };
    let (added, left): (Vec<_>, Vec<_>) = installed.iter().partition(is_added);
    let apps = |found: Vec<&(App, PathBuf)>| found.into_iter().map(|(app, _)| *app).collect();
    State::Here {
        added: apps(added),
        left: apps(left),
    }
}

fn add_in(folder: &Path, installed: &[(App, PathBuf)]) -> io::Result<()> {
    let mut settings = read(folder)?;
    let servers = settings.entry(SERVERS).or_insert_with(|| json!({}));
    for (app, program) in installed {
        servers[app.program()] = json!({ "command": program, "args": ["mcp"] });
    }
    write(folder, &settings)
}

fn remove_in(folder: &Path) -> io::Result<()> {
    let mut settings = read(folder)?;
    if let Some(Value::Object(servers)) = settings.get_mut(SERVERS) {
        for app in APPS {
            servers.shift_remove(app.program());
        }
    }
    write(folder, &settings)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const BEFORE: &str = r#"{
  "zoom": 1.5,
  "mcpServers": {
    "Other": {
      "command": "/opt/other",
      "args": [
        "--stdio"
      ]
    }
  },
  "preferences": {
    "a": null
  }
}"#;

    fn setup(text: &str) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("claude_desktop_config.json");
        fs::write(&file, text).expect("writes");
        (folder, file)
    }

    fn apps(apps: &[App]) -> Vec<(App, PathBuf)> {
        let program = |app: &App| (*app, Path::new("/usr/bin").join(app.program()));
        apps.iter().map(program).collect()
    }

    #[test]
    fn adding_and_removing_leaves_everything_else_as_it_was() {
        let (folder, file) = setup(BEFORE);
        let folder = folder.path();
        let first = apps(&[App::Accounts, App::Drive]);
        assert_eq!(state_in(folder, &first).text(), "Not added");
        add_in(folder, &first).expect("adds");
        assert_eq!(
            state_in(folder, &first).text(),
            "Added, with Connectivity and Drive"
        );
        let after: Value = serde_json::from_slice(&fs::read(&file).expect("reads")).expect("JSON");
        assert_eq!(
            after[SERVERS]["connectivity-drive"],
            json!({ "command": "/usr/bin/connectivity-drive", "args": ["mcp"] })
        );
        assert_eq!(after[SERVERS]["Other"]["command"], "/opt/other");
        let mode = fs::metadata(&file).expect("is there").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "only the user can read it");

        // An app that came later is named, and added the same way.
        let later = apps(&[App::Accounts, App::Calendar, App::Drive]);
        let text = "Added, with Connectivity and Drive, but not Calendar";
        assert_eq!(state_in(folder, &later).text(), text);
        add_in(folder, &later).expect("adds");
        let text = "Added, with Connectivity, Calendar and Drive";
        assert_eq!(state_in(folder, &later).text(), text);

        remove_in(folder).expect("removes");
        assert_eq!(fs::read_to_string(&file).expect("reads"), BEFORE);
    }

    #[test]
    fn a_program_that_is_gone_does_not_count_as_added() {
        let (folder, _) = setup("");
        add_in(folder.path(), &apps(&[App::Drive])).expect("adds to an empty file");
        let moved = [(App::Drive, PathBuf::from("/opt/connectivity-drive"))];
        assert_eq!(state_in(folder.path(), &moved).text(), "Not added");
    }

    #[test]
    fn a_file_that_is_not_understood_is_left_alone() {
        for text in ["{ not JSON", "[]", r#"{"mcpServers": []}"#] {
            let (folder, file) = setup(text);
            assert!(add_in(folder.path(), &apps(&[App::Drive])).is_err());
            assert!(remove_in(folder.path()).is_err());
            assert_eq!(fs::read_to_string(&file).expect("reads"), text);
            let state = state_in(folder.path(), &[]);
            assert!(matches!(state, State::Unreadable(_)));
        }
    }
}
