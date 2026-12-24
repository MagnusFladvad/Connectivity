//! Reading what a page shows.

use accounts_client::AccountInfo;
use dioxus::prelude::*;

use super::{Here, Order, Page, Shared};
use crate::{Each, Hub, Invitation, Item, Problem, Ready, SavedLink, Together, View};

/// A page with items.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Loaded {
    /// Where it is: names, and the pages they open. The last is this one.
    pub crumbs: Vec<(String, Option<Page>)>,
    /// The items, in groups with a title if there are several.
    pub groups: Vec<(Option<&'static str>, Vec<Here>)>,
    /// The folder, if it is one.
    pub folder: Option<Here>,
    pub invitations: Vec<(AccountInfo, Invitation)>,
    pub links: Vec<(AccountInfo, SavedLink)>,
    /// Accounts that couldn't answer, and why.
    pub failed: Vec<(String, String)>,
}

fn here(found: Vec<(AccountInfo, Item)>) -> Vec<Here> {
    let found = found.into_iter();
    found
        .map(|(account, item)| Here { account, item })
        .collect()
}

impl Loaded {
    fn named(name: &str) -> Self {
        Self {
            crumbs: vec![(name.to_owned(), None)],
            ..Self::default()
        }
    }

    fn of_account(account: &AccountInfo, name: &str, items: Vec<Item>) -> Self {
        let top = Page::Folder(account.id.clone(), None);
        let account = account.clone();
        Self {
            crumbs: vec![(account.name.clone(), Some(top)), (name.to_owned(), None)],
            groups: vec![(
                None,
                here(
                    items
                        .into_iter()
                        .map(|item| (account.clone(), item))
                        .collect(),
                ),
            )],
            ..Self::default()
        }
    }

    fn add(&mut self, title: Option<&'static str>, answer: Together<Item>) {
        self.groups.push((title, here(answer.found)));
        for (account, problem) in answer.failed {
            let failed = (account.name, problem.to_string());
            if !self.failed.contains(&failed) {
                self.failed.push(failed);
            }
        }
    }

    /// Every item, in the order shown.
    pub fn items(&self) -> impl Iterator<Item = &Here> {
        self.groups.iter().flat_map(|(_, items)| items)
    }

    /// Folders first, then as the user chose.
    pub fn sort(&mut self, order: Order) {
        for (_, items) in &mut self.groups {
            items.sort_by_key(|here| here.item.name.to_lowercase());
            match order {
                Order::Changed => items.sort_by_key(|here| std::cmp::Reverse(here.item.changed)),
                Order::Size => items.sort_by_key(|here| std::cmp::Reverse(here.item.size)),
                Order::Name => {}
            }
            items.sort_by_key(|here| !here.item.is_folder());
        }
    }
}

/// Reads a page.
pub(super) async fn load(ready: Ready, page: Page) -> Result<Loaded, Problem> {
    let hub = &ready.hub;
    let all = async |name: &str, view: View| {
        let mut loaded = Loaded::named(name);
        loaded.add(None, hub.view(&view).await?);
        Ok(loaded)
    };
    match page {
        Page::Recent => all("Recent, all accounts", View::Recent).await,
        Page::Deleted => all("Deleted, all accounts", View::Deleted).await,
        Page::Search(text) => {
            // The next letter may follow.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            all(&format!("Search: {text}"), View::Search(text)).await
        }
        Page::Shared => {
            let (by, with) = (View::SharedByMe, View::SharedWithMe);
            let (by, with, invitations) =
                futures_util::join!(hub.view(&by), hub.view(&with), hub.invitations());
            let mut loaded = Loaded::named("Shared, all accounts");
            loaded.add(Some("Shared by me"), by?);
            loaded.add(Some("Shared with me"), with?);
            loaded.invitations = invitations?.found;
            Ok(loaded)
        }
        Page::Folder(account, folder) => {
            let account = hub.find_account(&account.0).await?;
            let files = hub.files(&account.id).await?;
            let id = folder.unwrap_or_else(|| files.top());
            let (item, inside, above) =
                futures_util::join!(files.item(&id), files.list(&id), files.above(&id));
            let item = item?;
            let mut loaded = Loaded::of_account(&account, "", inside?);
            let of = |id| Page::Folder(account.id.clone(), Some(id));
            loaded.crumbs = vec![(
                account.name.clone(),
                Some(Page::Folder(account.id.clone(), None)),
            )];
            for folder in above? {
                let top = folder.id == files.top();
                loaded
                    .crumbs
                    .push((name_of(&folder, top), Some(of(folder.id))));
            }
            loaded
                .crumbs
                .push((name_of(&item, item.id == files.top()), None));
            loaded.folder = Some(Here { account, item });
            Ok(loaded)
        }
        Page::SharedByMe(id) => {
            let (account, files) = open(hub, &id).await?;
            let items = files.shared_by_me().await?;
            Ok(Loaded::of_account(&account, "Shared by me", items))
        }
        Page::Trash(id) => {
            let (account, files) = open(hub, &id).await?;
            Ok(Loaded::of_account(
                &account,
                "Trash",
                files.trashed().await?,
            ))
        }
        Page::SharedWithMe(id) => {
            let (account, files) = open(hub, &id).await?;
            let (items, invitations, links) = futures_util::join!(
                files.shared_with_me(),
                files.invitations(),
                files.saved_links()
            );
            let mut loaded = Loaded::of_account(&account, "Shared with me", items?);
            let with = |one| (account.clone(), one);
            loaded.invitations = invitations?.into_iter().map(with).collect();
            loaded.links = links?
                .into_iter()
                .map(|one| (account.clone(), one))
                .collect();
            Ok(loaded)
        }
        _ => Ok(Loaded::default()),
    }
}

fn name_of(item: &Item, top: bool) -> String {
    if top {
        "My files".to_owned()
    } else {
        item.name.clone()
    }
}

async fn open(
    hub: &Hub,
    id: &accounts_client::AccountId,
) -> Result<(AccountInfo, std::sync::Arc<dyn crate::DriveService>), Problem> {
    let account = hub.find_account(&id.0).await?;
    let files = hub.files(&account.id).await?;
    Ok((account, files))
}

/// An item's page at its service.
pub(super) fn web_page(shared: Shared, here: &Here) -> Option<String> {
    let ready = shared.ready.peek().clone()?;
    ready.hub.web_page(&here.account.id, &here.item)
}

/// One answer for what happened to several items.
pub(super) fn settle(each: Each) -> Result<(), Problem> {
    let all = each.len();
    let mut problems: Vec<Problem> = each.into_iter().filter_map(|(_, r)| r.err()).collect();
    match problems.len() {
        0 => Ok(()),
        1 if all == 1 => Err(problems.remove(0)),
        failed => Err(Problem::Other(format!(
            "{failed} of {all} did not work. The first: {}",
            problems[0]
        ))),
    }
}

/// Groups items by account, for one call to each.
pub(super) fn by_account(items: &[Here]) -> Vec<(AccountInfo, Vec<crate::ItemId>)> {
    let mut groups: Vec<(AccountInfo, Vec<crate::ItemId>)> = Vec::new();
    for here in items {
        let id = here.item.id.clone();
        match groups
            .iter_mut()
            .find(|(account, _)| account.id == here.account.id)
        {
            Some((_, ids)) => ids.push(id),
            None => groups.push((here.account.clone(), vec![id])),
        }
    }
    groups
}

/// Reads something now, and again after every change. What was read last stays
/// until the new answer is there.
pub(super) fn use_loaded<T: 'static, F>(
    read: impl Fn(Ready) -> F + 'static,
) -> Resource<Result<T, Problem>>
where
    F: Future<Output = Result<T, Problem>> + 'static,
{
    let shared = Shared::use_it();
    use_resource(move || {
        let _ = shared.changes.read();
        let ready = shared.ready.read().clone();
        let answer = ready.map(&read);
        async move {
            match answer {
                Some(answer) => answer.await,
                None => std::future::pending().await,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{account, item};
    use crate::{ItemId, Kind};

    fn named(of: &str, name: &str, kind: Kind) -> Here {
        Here {
            account: account(of),
            item: item(name, kind),
        }
    }

    #[test]
    fn folders_come_first_in_every_order() {
        let mut small = named("one", "b", Kind::File);
        small.item.changed = 9;
        let mut large = named("one", "a", Kind::File);
        large.item.size = Some(5);
        let mut loaded = Loaded {
            groups: vec![(None, vec![large, small, named("one", "Z", Kind::Folder)])],
            ..Loaded::default()
        };
        for (order, expected) in [
            (Order::Name, ["Z", "a", "b"]),
            (Order::Changed, ["Z", "b", "a"]),
            (Order::Size, ["Z", "a", "b"]),
        ] {
            loaded.sort(order);
            let names: Vec<&str> = loaded.items().map(|here| &*here.item.name).collect();
            assert_eq!(names, expected, "{order:?}");
        }
    }

    #[test]
    fn each_account_is_asked_once() {
        let items = [
            named("one", "a", Kind::File),
            named("two", "b", Kind::File),
            named("one", "c", Kind::File),
        ];
        let groups = by_account(&items);
        let ids = |names: &[&str]| -> Vec<ItemId> {
            names.iter().map(|name| ItemId::new("my", name)).collect()
        };
        assert_eq!(groups[0], (account("one"), ids(&["a", "c"])));
        assert_eq!(groups[1], (account("two"), ids(&["b"])));
    }

    #[test]
    fn several_results_make_one_answer() {
        let of = |result| (ItemId::new("my", "a"), result);
        assert_eq!(settle(vec![of(Ok(())), of(Ok(()))]), Ok(()));
        assert_eq!(settle(vec![of(Err(Problem::Gone))]), Err(Problem::Gone));
        let some = settle(vec![of(Ok(())), of(Err(Problem::Full))]);
        assert_eq!(
            some.expect_err("a problem").to_string(),
            "1 of 2 did not work. The first: The account has no storage left."
        );
    }
}
