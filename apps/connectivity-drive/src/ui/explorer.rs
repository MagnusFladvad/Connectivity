//! The user's file explorer, from the window.

use accounts_client::AccountInfo;
use dioxus::prelude::*;

use super::load::by_account;
use super::{Here, Offer, Question, Said, Shared};
use crate::folders::{open_folder, select};
use crate::{ItemId, Problem, Ready};

/// Shows or hides an account in the file explorer.
pub(super) fn choose(shared: Shared, account: &AccountInfo, on: bool) {
    let done = if on {
        let offer = Offer::OpenFolder(account.clone());
        Said::offering("The folder is in the file explorer now.", offer)
    } else {
        "The folder is gone from the file explorer.".into()
    };
    let account = account.clone();
    shared.act(done, async move |ready| {
        ready.folders.choose(&account, on).await
    });
}

/// Turns the account's folder on if it is off. Returns whether it was.
async fn turn_on(ready: &Ready, account: &AccountInfo) -> Result<bool, Problem> {
    if ready.folders.is_shown(account) {
        return Ok(false);
    }
    ready.folders.choose(account, true).await?;
    Ok(true)
}

/// Does something with the folders of accounts, and says which it turned on.
fn with<F>(shared: Shared, action: impl FnOnce(Ready) -> F + 'static)
where
    F: Future<Output = Result<Option<AccountInfo>, Problem>> + 'static,
{
    let Some(ready) = shared.ready.peek().clone() else {
        return;
    };
    let mut problem = shared.problem;
    shared.quiet();
    dioxus::core::spawn_forever(async move {
        match action(ready).await {
            Ok(None) => {}
            Ok(Some(account)) => {
                let text = format!("{} is in the file explorer now.", account.title());
                shared.say(Said::offering(text, Offer::TurnOff(account)));
            }
            Err(why) => problem.set(Some(why.to_string())),
        }
    });
}

/// Opens a folder of an account, or its top one. One that is not among the
/// account's own files is not there, and leads to the top one too.
pub(super) fn show_folder(shared: Shared, account: &AccountInfo, folder: Option<ItemId>) {
    let account = account.clone();
    with(shared, async move |ready| {
        let was_off = turn_on(&ready, &account).await?;
        let place = match folder {
            Some(id) => {
                let files = ready.hub.files(&account.id).await?;
                ready.folders.place_of(&account, &*files, &id).await?
            }
            None => None,
        };
        open_folder(&place.unwrap_or_else(|| ready.folders.place(&account)))?;
        Ok(was_off.then_some(account))
    });
}

/// Shows items where they are, one window for each account.
pub(super) fn show_items(shared: Shared, items: &[Here]) {
    let groups = by_account(items);
    with(shared, async move |ready| {
        let mut turned_on = None;
        for (account, ids) in groups {
            if turn_on(&ready, &account).await? {
                turned_on = Some(account.clone());
            }
            let files = ready.hub.files(&account.id).await?;
            let mut places = Vec::new();
            for id in ids {
                places.extend(ready.folders.place_of(&account, &*files, &id).await?);
            }
            if places.is_empty() {
                open_folder(&ready.folders.place(&account))?;
            } else {
                select(&places).await?;
            }
        }
        Ok(turned_on)
    });
}

/// Shows the folder of this page. On a page of several accounts, asks which.
pub(super) fn show_here(shared: Shared) {
    let accounts = shared.accounts.peek().clone();
    let folder = shared.folder.peek().clone();
    match (shared.account_here(), accounts.as_slice()) {
        (Some(account), _) => show_folder(shared, &account, folder.map(|here| here.item.id)),
        (None, [only]) => show_folder(shared, only, None),
        _ => shared.ask(Question::WhichAccount),
    }
}
