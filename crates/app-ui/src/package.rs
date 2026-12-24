//! The files an app needs on a desktop: its entry in the menu, its icon
//! and its license.
//! `<app> package-files <folder>` writes them, so the packages for each system
//! don't repeat them.

use std::fs;
use std::io;
use std::path::Path;

/// The license of every app.
const LICENSE: &str = include_str!("../../../LICENSE");

/// An app, as the desktop shows it.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    /// Its ID, which is also its icon's name.
    pub id: &'static str,
    /// Its name in the menu.
    pub name: &'static str,
    /// What it is, in a few words.
    pub comment: &'static str,
    /// The program.
    pub program: &'static str,
    /// Its categories, as the desktop entry specification lists them.
    pub categories: &'static str,
    /// Words people may search for.
    pub keywords: &'static str,
    /// The icon, as SVG.
    pub icon: &'static str,
}

impl Entry {
    /// The desktop entry's text.
    #[must_use]
    pub fn desktop_file(&self) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nVersion=1.5\nName={}\nComment={}\nExec={}\n\
             Icon={}\nTerminal=false\nCategories={}\nKeywords={}\nStartupNotify=true\n",
            self.name, self.comment, self.program, self.id, self.categories, self.keywords
        )
    }

    /// Writes the files under `root`, as a package lays them out.
    pub fn write(&self, root: &Path) -> io::Result<()> {
        let share = root.join("usr/share");
        let files = [
            (
                share
                    .join("applications")
                    .join(format!("{}.desktop", self.id)),
                self.desktop_file(),
            ),
            (
                share
                    .join("icons/hicolor/scalable/apps")
                    .join(format!("{}.svg", self.id)),
                self.icon.to_owned(),
            ),
            (
                share.join("licenses").join(self.program).join("LICENSE"),
                LICENSE.to_owned(),
            ),
        ];
        for (path, text) in files {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(path, text)?;
        }
        Ok(())
    }
}
