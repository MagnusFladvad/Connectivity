//! Reading what a page shows.

use accounts_client::AccountInfo;
use dioxus::prelude::*;

use super::{Here, Order, Page, Shared};
use crate::services::{Feature, has};
use crate::{Each, Hub, Invitation, Item, ItemId, Problem, Ready, SavedLink, Together, View};

/// A page with items.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Loaded {
    /// Where it is: names, and the pages they open. The last is this one.
    pub crumbs: Vec<(String, Option<Page>)>,
    /// The items, in groups with a title if there are several.
    pub groups: Vec<(Option<&'static str>, Vec<Here>)>,
    /// The folder, if it is one.
    pub folder: Option<Here>,
    /// The account, if it has computers and this is its top.
    pub computers: Option<AccountInfo>,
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

    fn add(&mut self, title: Option<&'static str>, answer: Together<Item>) {
        self.groups.push((title, here(answer.found)));
        self.fail(answer.failed);
    }

    fn fail(&mut self, failed: Vec<(AccountInfo, Problem)>) {
        for (account, problem) in failed {
            let failed = (account.title(), problem.to_string());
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
                Order::Changed => items.sort_by_key(|here| {
                    // In the trash, the column says when it was deleted.
                    std::cmp::Reverse(here.item.deleted.unwrap_or(here.item.changed))
                }),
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
        Page::Recent => all("Recent", View::Recent).await,
        Page::Trash => all("Trash", View::Deleted).await,
        Page::Search(text) => {
            // The next letter may follow.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            all(&format!("Search: {text}"), View::Search(text)).await
        }
        Page::Shared => {
            let (by, with) = (View::SharedByMe, View::SharedWithMe);
            let (by, with, invitations, links) = futures_util::join!(
                hub.view(&by),
                hub.view(&with),
                hub.invitations(),
                hub.saved_links()
            );
            let mut loaded = Loaded::named("Shared");
            loaded.add(Some("Shared by me"), by?);
            loaded.add(Some("Shared with me"), with?);
            let (invitations, links) = (invitations?, links?);
            loaded.fail(invitations.failed);
            loaded.fail(links.failed);
            loaded.invitations = invitations.found;
            loaded.links = links.found;
            Ok(loaded)
        }
        Page::Folder(account, folder) => load_folder(hub, &account, folder).await,
        _ => Ok(Loaded::default()),
    }
}

async fn load_folder(
    hub: &Hub,
    account: &accounts_client::AccountId,
    folder: Option<ItemId>,
) -> Result<Loaded, Problem> {
    let account = hub.find_account(&account.0).await?;
    let files = hub.files(&account.id).await?;
    let top = files.top();
    let id = folder.unwrap_or_else(|| top.clone());
    let with_computers = has(account.service, Feature::Computers);
    let (item, inside, above, computers) =
        futures_util::join!(files.item(&id), files.list(&id), files.above(&id), async {
            if with_computers && id == top {
                files.computers().await
            } else {
                Ok(Vec::new())
            }
        });
    let (item, above) = (item?, above?);
    let of = |id: &ItemId| Page::Folder(account.id.clone(), Some(id.clone()));
    let mut crumbs = vec![
        ("All files".to_owned(), Some(Page::All)),
        (
            account.name.clone(),
            Some(Page::Folder(account.id.clone(), None)),
        ),
    ];
    let mut path = above.iter().chain([&item]);
    let root = path.next().map_or(&id, |first| &first.id);
    if *root != top {
        // It is on a computer, or it is someone else's.
        let computers = if with_computers {
            files.computers().await?
        } else {
            Vec::new()
        };
        if let Some(computer) = computers.iter().find(|computer| computer.folder == *root) {
            let page = Page::Computers(account.id.clone());
            crumbs.push(("Computers".to_owned(), Some(page)));
            crumbs.push((computer.name.clone(), Some(of(root))));
        } else {
            let name = above.first().unwrap_or(&item).name.clone();
            crumbs.push(("Shared".to_owned(), Some(Page::Shared)));
            crumbs.push((name, Some(of(root))));
        }
    }
    crumbs.extend(path.map(|folder| (folder.name.clone(), Some(of(&folder.id)))));
    // This page itself is no link.
    if let Some((_, page)) = crumbs.last_mut() {
        *page = None;
    }
    // What fails is said where they are listed.
    let has_computers =
        with_computers && id == top && computers.map_or(true, |computers| !computers.is_empty());
    let inside = inside?.into_iter().map(|item| (account.clone(), item));
    Ok(Loaded {
        crumbs,
        groups: vec![(None, here(inside.collect()))],
        computers: has_computers.then(|| account.clone()),
        folder: Some(Here { account, item }),
        ..Loaded::default()
    })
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
pub(super) fn by_account(items: &[Here]) -> Vec<(AccountInfo, Vec<ItemId>)> {
    let mut groups: Vec<(AccountInfo, Vec<ItemId>)> = Vec::new();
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
    use crate::Kind;
    use crate::testing::{account, item};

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
