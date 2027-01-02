//! What the user has chosen in Drive: the download rules, what is mounted, and
//! the columns of the lists.
//!
//! The window and the server for an assistant are two processes that use the
//! same file, so it is read again whenever it has changed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::Problem;
use crate::rules::{Rules, Spot};

/// How often to look whether another process changed something.
const LOOK: Duration = Duration::from_secs(2);

/// A column after the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Column {
    /// Whose it is, where several accounts are listed together.
    Account,
    /// Its download rule.
    Rule,
    /// When it changed.
    Changed,
    /// Its size.
    Size,
}

impl Column {
    const ALL: [Self; 4] = [Self::Account, Self::Rule, Self::Changed, Self::Size];

    /// What it is called.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Rule => "Download rule",
            Self::Changed => "Changed",
            Self::Size => "Size",
        }
    }
}

/// The columns in the user's order, and whether each is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<(Column, bool)>", into = "Vec<(Column, bool)>")]
pub struct Columns(Vec<(Column, bool)>);

impl Default for Columns {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl From<Vec<(Column, bool)>> for Columns {
    /// Each is there once, also when the file misses one.
    fn from(stored: Vec<(Column, bool)>) -> Self {
        let usual = Column::ALL.map(|column| (column, true));
        let mut columns: Vec<(Column, bool)> = Vec::new();
        for (column, shown) in stored.into_iter().chain(usual) {
            if !columns.iter().any(|(there, _)| *there == column) {
                columns.push((column, shown));
            }
        }
        Self(columns)
    }
}

impl From<Columns> for Vec<(Column, bool)> {
    fn from(columns: Columns) -> Self {
        columns.0
    }
}

impl Columns {
    /// All of them, in order.
    #[must_use]
    pub fn all(&self) -> &[(Column, bool)] {
        &self.0
    }

    /// Whether the user wants to see it.
    #[must_use]
    pub fn shows(&self, column: Column) -> bool {
        self.0.contains(&(column, true))
    }

    /// Shows or hides it.
    pub fn show(&mut self, column: Column, shown: bool) {
        for one in self.0.iter_mut().filter(|one| one.0 == column) {
            one.1 = shown;
        }
    }

    /// Moves it one place up or down, if there is one.
    pub fn shift(&mut self, column: Column, down: bool) {
        let Some(at) = self.0.iter().position(|one| one.0 == column) else {
            return;
        };
        let other = if down {
            Some(at + 1)
        } else {
            at.checked_sub(1)
        };
        if let Some(other) = other.filter(|other| *other < self.0.len()) {
            self.0.swap(at, other);
        }
    }
}

/// Something of Drive that is shown at a place on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mount {
    /// What. Nothing is mounted twice.
    pub what: Spot,
    /// Where: a full path.
    pub at: PathBuf,
}

/// All of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chosen {
    /// The download rules.
    pub rules: Rules,
    /// What is mounted.
    pub mounts: Vec<Mount>,
    /// The columns of the lists.
    pub columns: Columns,
}

/// The user's choices, kept in the app's folder.
#[derive(Clone)]
pub struct Choices(Arc<Inner>);

struct Inner {
    folder: PathBuf,
    now: watch::Sender<Chosen>,
    seen: Mutex<Option<SystemTime>>,
}

impl Choices {
    /// Those kept in this folder.
    #[must_use]
    pub fn of(folder: &Path) -> Self {
        let choices = Self(Arc::new(Inner {
            folder: folder.to_owned(),
            now: watch::Sender::default(),
            seen: Mutex::default(),
        }));
        choices.look();
        choices
    }

    /// What they are now.
    #[must_use]
    pub fn now(&self) -> Chosen {
        self.look();
        self.0.now.borrow().clone()
    }

    /// Tells when they change here. What another process changes is told only
    /// while [`Self::follow`] runs.
    #[must_use]
    pub fn watch(&self) -> watch::Receiver<Chosen> {
        self.0.now.subscribe()
    }

    /// Looks for what other processes change, for ever.
    pub async fn follow(&self) {
        loop {
            tokio::time::sleep(LOOK).await;
            self.look();
        }
    }

    /// Changes and keeps them. Nothing is changed if they can't be kept, or if
    /// `change` refuses.
    pub fn change<T>(
        &self,
        change: impl FnOnce(&mut Chosen) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        std::fs::create_dir_all(&self.0.folder)?;
        // Two processes may change something at once.
        let alone = std::fs::File::create(self.0.folder.join("settings.lock"))?;
        alone.lock()?;
        self.look();
        let mut seen = self.seen();
        let mut chosen = self.0.now.borrow().clone();
        let changed = change(&mut chosen)?;
        app_core::settings::write(&chosen, &self.0.folder)?;
        *seen = self.written();
        self.0.now.send_if_modified(|now| {
            let is_new = *now != chosen;
            *now = chosen;
            is_new
        });
        Ok(changed)
    }

    fn seen(&self) -> MutexGuard<'_, Option<SystemTime>> {
        self.0.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// When the file was written last.
    fn written(&self) -> Option<SystemTime> {
        let about = std::fs::metadata(self.0.folder.join("settings.json"));
        about.and_then(|about| about.modified()).ok()
    }

    /// Reads the file if it has changed.
    fn look(&self) {
        let mut seen = self.seen();
        let written = self.written();
        if written.is_none() || written == *seen {
            return;
        }
        *seen = written;
        let chosen: Chosen = app_core::settings::read(&self.0.folder);
        self.0.now.send_if_modified(|now| {
            let is_new = *now != chosen;
            *now = chosen;
            is_new
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rule;

    #[test]
    fn two_processes_share_the_choices() {
        let folder = tempfile::tempdir().expect("a folder");
        let (one, other) = (Choices::of(folder.path()), Choices::of(folder.path()));
        let told = other.watch();
        let set = |choices: &Choices, rule| {
            choices.change(|chosen| {
                chosen.rules.set(Spot::Everything, Some(rule));
                Ok(())
            })
        };
        set(&one, Rule::AlwaysKeep).expect("keeps");
        other
            .change(|chosen| {
                chosen.columns.show(Column::Size, false);
                Ok(())
            })
            .expect("keeps");
        assert!(told.has_changed().expect("is there"));
        for choices in [&one, &other, &Choices::of(folder.path())] {
            let now = choices.now();
            assert_eq!(now.rules.own(&Spot::Everything), Some(Rule::AlwaysKeep));
            assert!(!now.columns.shows(Column::Size) && now.columns.shows(Column::Rule));
        }
    }

    #[test]
    fn what_is_refused_changes_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let choices = Choices::of(folder.path());
        let refused: Result<(), Problem> = choices.change(|chosen| {
            chosen.columns.show(Column::Size, false);
            Err(Problem::BadName)
        });
        assert_eq!(refused, Err(Problem::BadName));
        assert_eq!(choices.now(), Chosen::default());
    }

    #[test]
    fn columns_change_places() {
        use Column::{Account, Changed, Rule, Size};
        let mut columns = Columns::from(vec![(Size, false)]);
        let names = |columns: &Columns| -> Vec<Column> {
            columns.all().iter().map(|(column, _)| *column).collect()
        };
        assert_eq!(names(&columns), [Size, Account, Rule, Changed]);
        columns.shift(Size, false);
        columns.shift(Size, true);
        columns.shift(Changed, true);
        columns.shift(Changed, false);
        assert_eq!(names(&columns), [Account, Size, Changed, Rule]);
        assert!(!columns.shows(Size));
    }
}
