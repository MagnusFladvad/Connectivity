//! Download rules, mounts and columns: what the lists, the top of a folder and
//! the settings say of them.

use std::path::Path;
use std::sync::Arc;

use accounts_client::{AccountId, AccountInfo};
use app_ui::parts::{Button, Icon, Mark, Section, Switch};
use dioxus::prelude::*;

use super::dialogs::Question;
use super::said::{Offer, Said};
use super::{Here, Shared};
use crate::{
    Chosen, Column, Drive, DriveService, Item, ItemId, Kind, Mount, MountState, Problem, Rule, Spot,
};

/// A spot and everything above it with their names, the nearest first. The last
/// is everything, `/`.
pub(super) type Trail = Vec<(Spot, String)>;

/// The trail of an item, of which `above` are the folders from the top.
pub(super) fn trail(account: &AccountInfo, top: &ItemId, above: &[Item], item: &Item) -> Trail {
    let ids: Vec<ItemId> = above.iter().map(|folder| folder.id.clone()).collect();
    let spots = Spot::way_up(&account.id, top, &ids, &item.id);
    let names = std::iter::once(item)
        .chain(above.iter().rev())
        .filter(|one| one.id != *top)
        .map(|one| one.name.clone())
        .chain([account.name.clone(), "/".to_owned()]);
    spots.into_iter().zip(names).collect()
}

fn account_trail(spot: &Spot, accounts: &[AccountInfo]) -> Trail {
    let mut way = Vec::new();
    if let Some(id) = spot.account() {
        let account = accounts.iter().find(|one| one.id == *id);
        let name = account.map_or_else(|| id.to_string(), |one| one.name.clone());
        way.push((Spot::Account(id.clone()), name));
    }
    way.push((Spot::Everything, "/".to_owned()));
    way
}

/// The trail of any spot. The service is asked for the names.
pub(super) async fn trail_of(drive: Arc<Drive>, accounts: &[AccountInfo], spot: Spot) -> Trail {
    let Spot::Item(id, item) = &spot else {
        return account_trail(&spot, accounts);
    };
    let account = accounts.iter().find(|one| one.id == *id);
    let found = async {
        let files = drive.hub.files(id).await?;
        let (one, above) = futures_util::join!(files.item(item), files.above(item));
        Ok::<_, crate::Problem>((files.top(), above?, one?))
    };
    if let (Some(account), Ok((top, above, one))) = (account, found.await) {
        return trail(account, &top, &above, &one);
    }
    let mut way = account_trail(&spot, accounts);
    way.insert(0, (spot, "Something that can't be read".to_owned()));
    way
}

/// Where it is, as in `/Work/Letters`.
pub(super) fn spath(trail: &[(Spot, String)]) -> String {
    let names = trail.iter().rev().skip(1).map(|(_, name)| name.as_str());
    format!("/{}", names.collect::<Vec<_>>().join("/"))
}

/// The rule that counts for a trail, and where in it that rule is.
pub(super) fn rule_in(chosen: &Chosen, trail: &[(Spot, String)]) -> (Rule, usize) {
    let spots: Vec<Spot> = trail.iter().map(|(spot, _)| spot.clone()).collect();
    let (rule, from) = chosen.rules.nearest(&spots);
    let at = spots.iter().position(|spot| *spot == from);
    (rule, at.unwrap_or(spots.len().saturating_sub(1)))
}

/// Whether an item can have a rule or be mounted.
pub(super) fn can_rule(here: &Here) -> bool {
    here.item.deleted.is_none() && matches!(here.item.kind, Kind::File | Kind::Folder)
}

pub(super) fn spot_of(here: &Here) -> Spot {
    Spot::Item(here.account.id.clone(), here.item.id.clone())
}

/// The trail of an item in a list. `within` is that of the folder shown, if the
/// items are in it.
pub(super) fn use_trail(here: &Here, within: &Trail) -> Option<Trail> {
    let shared = Shared::use_it();
    let here = here.clone();
    let here = use_memo(use_reactive!(|here| here));
    let within = within.clone();
    let within = use_memo(use_reactive!(|within| within));
    let found = use_resource(move || {
        let here = here();
        let mut way = within();
        let choices = shared.choices.read();
        let has_items = choices
            .rules
            .all()
            .iter()
            .any(|(spot, _)| matches!(spot, Spot::Item(of, _) if *of == here.account.id));
        drop(choices);
        let drive = shared.hub.peek().clone();
        async move {
            let name = here.item.name.clone();
            if way.is_empty() {
                // Else it makes no difference where in the account it is.
                if has_items && let Some(drive) = drive {
                    let files: Arc<dyn DriveService> =
                        drive.hub.files(&here.account.id).await.ok()?;
                    let above = files.above(&here.item.id).await.ok()?;
                    return Some(trail(&here.account, &files.top(), &above, &here.item));
                }
                way = account_trail(&spot_of(&here), std::slice::from_ref(&here.account));
            }
            way.insert(0, (spot_of(&here), name));
            Some(way)
        }
    });
    found.read().clone().flatten()
}

/// The rule that counts for something, as a button that changes it.
#[component]
pub(super) fn RuleButton(trail: Trail) -> Element {
    let shared = Shared::use_it();
    let (rule, at) = rule_in(&shared.choices.read(), &trail);
    let Some((spot, name)) = trail.first().cloned() else {
        return rsx! {};
    };
    let name = if spot == Spot::Everything {
        "everything".to_owned()
    } else {
        name
    };
    let from = spath(&trail[at..]);
    let own = at == 0;
    let title = if own {
        "Its own rule".to_owned()
    } else {
        format!("From {from}")
    };
    let whose = if own {
        "its own".to_owned()
    } else {
        format!("from {from}")
    };
    rsx! {
        button {
            class: if own { "rule own" } else { "rule" },
            r#type: "button",
            title,
            "aria-label": "Download rule of {name}: {rule.name()}, {whose}",
            onclick: move |event| {
                event.stop_propagation();
                shared.ask(Question::Rule(vec![(spot.clone(), name.clone())]));
            },
            "{rule.name()}"
        }
    }
}

/// A path, with the home folder as `~`.
pub(super) fn short(at: &Path) -> String {
    let home = std::env::var_os("HOME");
    match home.and_then(|home| at.strip_prefix(home).ok().map(Path::to_owned)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => at.display().to_string(),
    }
}

/// What is to know of the mount of a spot, if it has one.
pub(super) fn mounted(shared: Shared, spot: &Spot) -> Option<String> {
    let choices = shared.choices.read();
    let mount = choices.mounts.iter().find(|one| one.what == *spot)?;
    let states = shared.states.read();
    let at = short(&mount.at);
    Some(match states.iter().find(|(one, _)| one == mount) {
        Some((_, MountState::Problem(problem))) => format!("Not mounted at {at}: {problem}"),
        _ => format!("Mounted at {at}"),
    })
}

/// Asks where something is mounted.
pub(super) fn ask_mount(shared: Shared, spot: Spot, name: String, is_folder: bool) {
    shared.ask(Question::Mount(Some((spot, name, is_folder))));
}

/// Takes a mount away, which can be undone.
pub(super) fn unmount(shared: Shared, spot: &Spot) {
    let Some(mount) = shared
        .choices
        .peek()
        .mounts
        .iter()
        .find(|one| one.what == *spot)
        .cloned()
    else {
        return;
    };
    let text = format!(
        "{} is not there any more. Nothing is deleted in Drive.",
        short(&mount.at)
    );
    let what = mount.what.clone();
    if shared.choose(move |chosen| chosen.mounts.retain(|one| one.what != what)) {
        shared.say(Said::offering(text, Offer::Mount(mount)));
    }
}

/// The rule and the mount of the folder that is shown.
#[component]
pub(super) fn Strip(trail: Trail) -> Element {
    let shared = Shared::use_it();
    let Some((spot, name)) = trail.first().cloned() else {
        return rsx! {};
    };
    let choices = shared.choices.read();
    let shows = choices.columns.shows(Column::Rule);
    let (_, at) = rule_in(&choices, &trail);
    let over = trail.iter().skip(1).find_map(|(above, name)| {
        let is = choices.mounts.iter().any(|one| one.what == *above);
        is.then(|| match above {
            Spot::Everything => "everything".to_owned(),
            _ => name.clone(),
        })
    });
    drop(choices);
    let here = mounted(shared, &spot);
    if !shows && here.is_none() && over.is_none() {
        return rsx! {};
    }
    let name = if spot == Spot::Everything {
        "all accounts".to_owned()
    } else {
        name
    };
    let is_mounted = here.is_some();
    rsx! {
        div { class: "strip",
            if shows {
                span { class: "quiet",
                    if spot == Spot::Everything { "Download rule for everything" } else { "Download rule here" }
                }
                RuleButton { trail: trail.clone() }
                if at > 0 {
                    span { class: "quiet", "from {spath(&trail[at..])}" }
                }
            }
            span { class: "grow" }
            if let Some(here) = here {
                span { "{here}" }
            } else if let Some(over) = over {
                span { class: "quiet", "Mounted with {over}" }
            }
            Button {
                label: if is_mounted { "Change mount" } else { "Mount" },
                onclick: move |()| ask_mount(shared, spot.clone(), name.clone(), true),
            }
        }
    }
}

impl Shared {
    /// Changes and keeps the user's choices.
    pub(super) fn choose(self, change: impl FnOnce(&mut Chosen)) -> bool {
        let changed = self.try_choose(|chosen| {
            change(chosen);
            Ok(())
        });
        if let Err(problem) = &changed {
            let window = self.window;
            window.fail(problem.to_string());
        }
        changed.is_ok()
    }

    /// The same for a change that can be refused.
    pub(super) fn try_choose(
        mut self,
        change: impl FnOnce(&mut Chosen) -> Result<(), Problem>,
    ) -> Result<(), Problem> {
        let Some(drive) = self.hub.peek().clone() else {
            return Err(Problem::other(
                "Drive is still starting. Try again.".to_owned(),
            ));
        };
        drive.choices.change(change)?;
        self.choices.set(drive.choices.now());
        Ok(())
    }
}

/// The settings for the columns, the download rules and the mounts.
#[component]
pub(super) fn ChosenSettings() -> Element {
    rsx! {
        ColumnList {}
        RuleList {}
        MountList {}
    }
}

#[component]
fn ColumnList() -> Element {
    let shared = Shared::use_it();
    let columns = shared.choices.read().columns.all().to_vec();
    let last = columns.len() - 1;
    rsx! {
        Section { title: "Columns in the list of files",
            for (at , (column , shown)) in columns.into_iter().enumerate() {
                Switch {
                    key: "{column.name()}",
                    label: column.name(),
                    on: shown,
                    onchange: move |on| {
                        shared.choose(move |chosen| chosen.columns.show(column, on));
                    },
                    span { class: "moves",
                        Button {
                            label: "Move up",
                            about: "{column.name()}",
                            icon: Icon::Up,
                            icon_only: true,
                            disabled: at == 0,
                            onclick: move |()| {
                                shared.choose(move |chosen| chosen.columns.shift(column, false));
                            },
                        }
                        Button {
                            label: "Move down",
                            about: "{column.name()}",
                            icon: Icon::Down,
                            icon_only: true,
                            disabled: at == last,
                            onclick: move |()| {
                                shared.choose(move |chosen| chosen.columns.shift(column, true));
                            },
                        }
                    }
                }
            }
            p { class: "quiet",
                "The name always comes first. The account shows only where files of several accounts are listed together. A narrow window leaves some columns out."
            }
        }
    }
}

/// The trails of several spots.
fn use_trails(spots: impl Fn() -> Vec<Spot> + 'static) -> Vec<Trail> {
    let shared = Shared::use_it();
    let loaded = shared.use_loaded(move |drive| {
        let spots = spots();
        let accounts = shared.accounts.read().clone();
        async move {
            let mut trails = Vec::new();
            for spot in spots {
                trails.push(trail_of(Arc::clone(&drive), &accounts, spot).await);
            }
            Ok(trails)
        }
    });
    let trails = loaded.read();
    match &*trails {
        Some(Ok(trails)) => trails.clone(),
        _ => Vec::new(),
    }
}

/// The account's letters before a spot, or `/` for everything.
fn mark(shared: Shared, account: Option<&AccountId>) -> Element {
    let letters = account.map_or_else(|| "/".to_owned(), |id| shared.letters(id));
    rsx! { Mark { letters } }
}

fn service(shared: Shared, account: Option<&AccountId>) -> Option<String> {
    let account = account.and_then(|id| shared.account(id))?;
    Some(account.service.name().to_owned())
}

#[component]
fn RuleList() -> Element {
    let shared = Shared::use_it();
    let trails = use_trails(move || {
        let rules = shared.choices.read().rules.all();
        rules.into_iter().map(|(spot, _)| spot).collect()
    });
    let choices = shared.choices.read();
    rsx! {
        Section { title: "Download rules",
            p { class: "quiet",
                "The nearest rule on the way up counts. A rule for a folder goes before the rule of its account, and that goes before the rule of \"/\"."
            }
            for trail in trails {
                if let Some((spot , rule)) = trail.first().and_then(|(spot, _)| {
                    Some((spot.clone(), choices.rules.own(spot)?))
                }) {
                    div { class: "rule-line", key: "{spot}",
                        {mark(shared, spot.account())}
                        span { class: "what",
                            "{spath(&trail)}"
                            small {
                                if spot == Spot::Everything {
                                    "Everything without a nearer rule. This one can't be removed."
                                } else {
                                    {service(shared, spot.account())}
                                }
                            }
                        }
                        select {
                            class: "input",
                            "aria-label": "Download rule of {spath(&trail)}",
                            onchange: {
                                let spot = spot.clone();
                                move |event: FormEvent| {
                                    let chosen = Rule::ALL.into_iter().find(|one| one.name() == event.value());
                                    let spot = spot.clone();
                                    shared.choose(move |all| all.rules.set(spot, chosen));
                                }
                            },
                            for one in Rule::ALL {
                                option { key: "{one.name()}", selected: one == rule, "{one.name()}" }
                            }
                        }
                        if spot != Spot::Everything {
                            Button {
                                label: "Remove",
                                about: "the rule of {spath(&trail)}",
                                onclick: {
                                    let (spot, path) = (spot.clone(), spath(&trail));
                                    move |()| {
                                        let gone = spot.clone();
                                        if shared.choose(move |all| all.rules.set(gone, None)) {
                                            let text = format!("The rule of {path} is removed.");
                                            shared.say(Said::offering(text, Offer::Rule(spot.clone(), rule)));
                                        }
                                    }
                                },
                            }
                        }
                    }
                }
            }
            div { class: "buttons",
                Button { label: "Add a rule", onclick: move |()| shared.ask(Question::Rule(Vec::new())) }
            }
        }
    }
}

#[component]
fn MountList() -> Element {
    let shared = Shared::use_it();
    let trails = use_trails(move || {
        let mounts = shared.choices.read().mounts.clone();
        mounts.into_iter().map(|mount| mount.what).collect()
    });
    let mounts = shared.choices.read().mounts.clone();
    let is_empty = mounts.is_empty();
    rsx! {
        Section { title: "Mounted on this computer",
            for mount in mounts {
                if let Some(trail) = trails.iter().find(|trail| {
                    trail.first().is_some_and(|(spot, _)| *spot == mount.what)
                }) {
                    MountLine { key: "{mount.what}", mount, trail: trail.clone() }
                }
            }
            if is_empty {
                p { class: "quiet", "Nothing is mounted." }
            }
            div { class: "buttons",
                Button { label: "Mount something", onclick: move |()| shared.ask(Question::Mount(None)) }
            }
        }
    }
}

#[component]
fn MountLine(mount: Mount, trail: Trail) -> Element {
    let shared = Shared::use_it();
    let path = spath(&trail);
    let (rule, _) = rule_in(&shared.choices.read(), &trail);
    let spot = mount.what.clone();
    let whose = if spot == Spot::Everything {
        "All accounts".to_owned()
    } else {
        service(shared, spot.account()).unwrap_or_default()
    };
    let rule = rule.name().to_lowercase();
    let state = mounted(shared, &spot).unwrap_or_default();
    // A file that can't be read is taken for a folder: mounting tells.
    let is_folder = shared
        .choices
        .read()
        .mounts
        .iter()
        .find(|one| one.what == spot)
        .is_none_or(|one| !one.at.is_file());
    let name = trail
        .first()
        .map(|(_, name)| name.clone())
        .unwrap_or_default();
    let name = if spot == Spot::Everything {
        "all accounts".to_owned()
    } else {
        name
    };
    rsx! {
        div { class: "rule-line mount-line",
            {mark(shared, spot.account())}
            span { class: "what",
                "{path}"
                small { "{whose}, {rule}" }
            }
            span { class: "where", "{state}" }
            span { class: "buttons",
                Button {
                    label: "Change",
                    about: "where {path} is mounted",
                    onclick: {
                        let spot = spot.clone();
                        move |()| ask_mount(shared, spot.clone(), name.clone(), is_folder)
                    },
                }
                Button {
                    label: "Unmount",
                    about: "{path}",
                    onclick: move |()| unmount(shared, &spot),
                }
            }
        }
    }
}
