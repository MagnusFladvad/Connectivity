//! Showing something in the user's file explorer.

use std::path::{Path, PathBuf};
use std::time::Duration;

use accounts_client::AccountInfo;
use futures_util::future::try_join_all;

use super::Folders;
use super::tree::named;
use crate::web::encoded;
use crate::{DriveService, ItemId, Problem};

/// How long a file explorer may take to start.
const START: Duration = Duration::from_secs(15);

impl Folders {
    /// Where an item is in the account's folder on this computer. `None` for
    /// what is not under the account's own files, such as what others share:
    /// the folder doesn't have it.
    pub(crate) async fn place_of(
        &self,
        account: &AccountInfo,
        files: &dyn DriveService,
        id: &ItemId,
    ) -> Result<Option<PathBuf>, Problem> {
        let mut place = self.place(account);
        if *id == files.top() {
            return Ok(Some(place));
        }
        let above = files.above(id).await?;
        if above.first().is_none_or(|first| first.id != files.top()) {
            return Ok(None);
        }
        // A name in the folder may have got a number, which depends on what is
        // beside it.
        let below = above.iter().skip(1).map(|folder| &folder.id).chain([id]);
        let names = above.iter().zip(below).map(|(folder, id)| async move {
            let beside = named(files.list(&folder.id).await?);
            let found = beside.into_iter().find(|(_, item)| item.id == *id);
            found.map(|(name, _)| name).ok_or(Problem::Gone)
        });
        place.extend(try_join_all(names).await?);
        Ok(Some(place))
    }
}

/// Opens a folder in the file explorer.
pub(crate) fn open_folder(folder: &Path) -> Result<(), Problem> {
    if app_ui::desktop::open(&folder.to_string_lossy()) {
        Ok(())
    } else {
        Err(Problem::Local("there is no file explorer".to_owned()))
    }
}

/// Opens the folder of these files and folders, with them selected if the file
/// explorer can do that.
pub(crate) async fn select(places: &[PathBuf]) -> Result<(), Problem> {
    let asked = tokio::time::timeout(START, ask_to_select(places)).await;
    if matches!(asked, Ok(Ok(()))) {
        return Ok(());
    }
    match places.first().and_then(|place| place.parent()) {
        Some(folder) => open_folder(folder),
        None => Ok(()),
    }
}

/// Asks the way that the desktops agreed on (freedesktop.org's
/// `FileManager1`).
async fn ask_to_select(places: &[PathBuf]) -> zbus::Result<()> {
    let places: Vec<String> = places.iter().map(|place| address(place)).collect();
    let bus = zbus::Connection::session().await?;
    let name = "org.freedesktop.FileManager1";
    bus.call_method(
        Some(name),
        "/org/freedesktop/FileManager1",
        Some(name),
        "ShowItems",
        &(places, ""),
    )
    .await?;
    Ok(())
}

fn address(place: &Path) -> String {
    let place = place.to_string_lossy();
    let parts: Vec<String> = place.split('/').map(encoded).collect();
    format!("file://{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use crate::testing::{Samples, account, item};

    #[test]
    fn a_place_is_an_address() {
        let place = Path::new("/run/Any (a@example.org)/a b.txt");
        assert_eq!(
            address(place),
            "file:///run/Any%20%28a%40example.org%29/a%20b.txt"
        );
    }

    #[tokio::test]
    async fn an_item_is_found_in_the_folder() {
        let at = Path::new("/run/drive");
        let folders = Folders::at(at, at, at, None);
        let (account, files) = (account("one"), Samples::default());
        let top = folders.place_of(&account, &files, &files.top()).await;
        let top = top.expect("asks").expect("is there");
        assert_eq!(top, folders.place(&account));
        let id = item("budget.ods", Kind::File).id;
        let file = folders.place_of(&account, &files, &id).await;
        assert_eq!(file, Ok(Some(top.join("budget.ods"))));
    }
}
