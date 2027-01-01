//! Light or dark: the user's choice for every app on the computer.

use std::io::{self, ErrorKind};
use std::path::PathBuf;

use dioxus::document;

/// What the apps look like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// As the computer, or the browser, is set.
    #[default]
    Automatic,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// The one file, for every app: `connectivity/look` in the folder for settings.
fn file() -> Option<PathBuf> {
    let folder = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(folder.join("connectivity").join("look"))
}

impl Look {
    /// Every look, in the order they are shown.
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Light, Self::Dark];

    /// Its name, for the user.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// The word for it in the file and in the page.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The look with this word.
    #[must_use]
    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|look| look.word() == word)
    }

    /// The user's choice. Without one, or if it can't be read: automatic.
    #[must_use]
    pub fn read() -> Self {
        file()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|word| Self::of(word.trim()))
            .unwrap_or_default()
    }

    /// Keeps the user's choice. Other windows take it over when they are used
    /// next.
    pub fn keep(self) -> io::Result<()> {
        let file = file().ok_or_else(|| {
            io::Error::new(ErrorKind::NotFound, "there is no folder for settings")
        })?;
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("new");
        std::fs::write(&new, self.word())?;
        std::fs::rename(new, file)
    }

    /// The attribute of the page's root, which the style sheet goes by.
    pub(crate) fn attribute(self) -> String {
        format!(" data-look=\"{}\"", self.word())
    }

    /// Gives this window the look.
    pub fn show(self) {
        document::eval(&format!(
            "document.documentElement.dataset.look = '{}';",
            self.word()
        ));
    }
}

/// Takes the choice over whenever the user comes back to this window, because
/// it may have been changed in another one.
pub(crate) async fn follow() {
    let mut used = document::eval(
        "window.addEventListener('focus', () => dioxus.send(true)); await new Promise(() => {});",
    );
    while used.recv::<bool>().await.is_ok() {
        Look::read().show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_has_a_word_of_its_own() {
        for look in Look::ALL {
            assert_eq!(Look::of(look.word()), Some(look));
        }
        assert_eq!(Look::of("blue"), None);
    }
}
