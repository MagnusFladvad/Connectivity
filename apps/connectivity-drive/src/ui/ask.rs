//! The questions about download rules and mounts.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_ui::parts::{Button, Choice, Dialog, Look, TextField};
use dioxus::prelude::*;

use super::Shared;
use super::choosing::{rule_in, short, spath, trail_of, unmount};
use super::dialogs::{PickFolder, Target, close};
use crate::{Mount, Rule, Spot, check_place};

/// Sets the rule of these, or of one that is picked, if none is named.
#[component]
pub(super) fn RuleDialog(items: Vec<(Spot, String)>) -> Element {
    let shared = Shared::use_it();
    let adds = items.is_empty();
    let target = use_signal(move || adds.then(|| Target::near(shared, None)).flatten());
    let spots: Vec<Spot> = items.iter().map(|(spot, _)| spot.clone()).collect();
    let single = adds || spots.len() == 1;
    let first = spots.first().cloned();
    let is_everything = first == Some(Spot::Everything);
    let mut rule = use_signal(|| {
        let own = first.and_then(|spot| shared.choices.peek().rules.own(&spot));
        let usual = (adds || !single).then_some(Rule::AlwaysKeep);
        own.or(usual)
    });
    let one = (spots.len() == 1).then(|| spots[0].clone());
    let chosen_spot = use_memo(use_reactive!(|one| {
        one.or_else(|| target.read().as_ref().map(Target::spot))
    }));
    // The way up of the one spot, and of every spot with a rule.
    let loaded = shared.use_loaded(move |drive| {
        let spot = chosen_spot();
        let accounts = shared.accounts.read().clone();
        let others = shared.choices.read().rules.all();
        async move {
            let mut way = Vec::new();
            let mut inside = 0;
            if let Some(spot) = spot {
                way = trail_of(Arc::clone(&drive), &accounts, spot.clone()).await;
                for (other, _) in others {
                    if other != spot {
                        let trail = trail_of(Arc::clone(&drive), &accounts, other).await;
                        inside += usize::from(trail.iter().any(|(above, _)| *above == spot));
                    }
                }
            }
            Ok((way, inside))
        }
    });
    let (way, inside) = match &*loaded.read() {
        Some(Ok(found)) => found.clone(),
        _ => Default::default(),
    };
    let title = match items.as_slice() {
        [] => "Add a download rule".to_owned(),
        [(Spot::Everything, _)] => "Download rule for everything".to_owned(),
        [(_, name)] => format!("Download rule for {name}"),
        many => format!("Download rule for {} items", many.len()),
    };
    let choices = shared.choices.read().clone();
    let no_own = way.get(1..).filter(|above| !above.is_empty()).map_or_else(
        || "Uses the nearest rule on the way up.".to_owned(),
        |above| {
            let (found, at) = rule_in(&choices, above);
            format!(
                "Uses the nearest rule on the way up: {}, from {}",
                found.name().to_lowercase(),
                spath(&above[at..])
            )
        },
    );
    // The ladder, from the top, and which of its rules counts.
    let ladder: Vec<(String, Option<Rule>)> = way
        .iter()
        .rev()
        .map(|(spot, name)| {
            let own = if Some(spot) == way.first().map(|one| &one.0) {
                rule()
            } else {
                choices.rules.own(spot)
            };
            (name.clone(), own)
        })
        .collect();
    let winner = ladder.iter().rposition(|(_, own)| own.is_some());
    let may_have_none = !adds && !is_everything;
    let mut options: Vec<(Option<Rule>, &str, String)> = Rule::ALL
        .into_iter()
        .map(|rule| (Some(rule), rule.name(), rule.about().to_owned()))
        .collect();
    if may_have_none {
        options.push((None, "No own rule", no_own));
    }
    let save = {
        let items = items.clone();
        move |()| {
            let spots: Vec<Spot> = match items.as_slice() {
                [] => chosen_spot().into_iter().collect(),
                many => many.iter().map(|(spot, _)| spot.clone()).collect(),
            };
            let chosen = rule();
            let what = match items.as_slice() {
                [(Spot::Everything, _)] => "Everything without a nearer rule".to_owned(),
                [(_, name)] => name.clone(),
                [] => loaded
                    .read()
                    .as_ref()
                    .and_then(|found| found.as_ref().ok())
                    .and_then(|(way, _)| way.first().map(|(_, name)| name.clone()))
                    .unwrap_or_else(|| "The folder".to_owned()),
                many => format!("{} items", many.len()),
            };
            let counts = chosen.unwrap_or_else(|| match way.get(1..) {
                Some(above) => rule_in(&shared.choices.peek(), above).0,
                None => Rule::default(),
            });
            let saved = shared.choose(move |all| {
                for spot in spots {
                    all.rules.set(spot, chosen);
                }
            });
            if saved {
                close(shared);
                let mut shared = shared;
                shared.ticked.set(Vec::new());
                shared.say(format!("{what}: {}.", counts.name().to_lowercase()));
            }
        }
    };
    rsx! {
        Dialog {
            title,
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: "Save", look: Look::Primary, onclick: save }
            },
            if adds {
                PickFolder { target }
            }
            fieldset { class: "radios",
                legend { class: "unseen", "Download rule" }
                for (value , name , about) in options {
                    label { key: "{name}",
                        input {
                            r#type: "radio",
                            name: "rule",
                            checked: rule() == value,
                            onchange: move |_| rule.set(value),
                        }
                        span {
                            "{name}"
                            small { "{about}" }
                        }
                    }
                }
            }
            if !ladder.is_empty() && !adds {
                div { class: "ladder",
                    h3 { "Which rule counts" }
                    ul {
                        for (at , (name , own)) in ladder.into_iter().enumerate() {
                            li {
                                key: "{at}",
                                class: if Some(at) == winner { "counts" },
                                style: "padding-left: {0.7 + at.min(5) as f32 * 0.9}rem",
                                span { "{name}" }
                                span {
                                    {own.map_or("No own rule", Rule::name)}
                                    if Some(at) == winner { ", counts" }
                                }
                            }
                        }
                    }
                }
            }
            if inside == 1 {
                p { class: "quiet", "1 rule further in still goes first there." }
            } else if inside > 1 {
                p { class: "quiet", "{inside} rules further in still go first there." }
            }
        }
    }
}

/// The folders that something can be put in: the home folder and those in it.
fn places(home: &Path) -> Vec<(String, String)> {
    let mut inside: Vec<PathBuf> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    inside.sort();
    std::iter::once(home.to_owned())
        .chain(inside)
        .filter_map(|path| Some((path.to_str()?.to_owned(), short(&path))))
        .chain([(String::new(), "Another place".to_owned())])
        .collect()
}

/// Mounts something, or changes where it is. Without one, it is picked.
#[component]
pub(super) fn MountDialog(one: Option<(Spot, String, bool)>) -> Element {
    let shared = Shared::use_it();
    let adds = one.is_none();
    let home = use_hook(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()));
    let places = use_hook(|| places(&home));
    let mut everything = use_signal(|| true);
    let target = use_signal(move || adds.then(|| Target::near(shared, None)).flatten());
    let picked = {
        let one = one.clone();
        move || match &one {
            Some(one) => Some(one.clone()),
            None if everything() => Some((Spot::Everything, "all accounts".to_owned(), true)),
            None => target
                .read()
                .as_ref()
                .map(|target| (target.spot(), target.short_name(), true)),
        }
    };
    let now = picked();
    let old: Option<PathBuf> = now.as_ref().and_then(|(spot, ..)| {
        let choices = shared.choices.read();
        let mount = choices.mounts.iter().find(|one| one.what == *spot);
        mount.map(|mount| mount.at.clone())
    });
    // The name it gets, unless the user types one.
    let usual = match &now {
        Some((Spot::Everything, ..)) | None => "Drive".to_owned(),
        Some((_, name, _)) => name.clone(),
    };
    let mut put_in = use_signal(|| {
        let listed = |path: &Path| places.iter().any(|(at, _)| Path::new(at) == path);
        match old.as_deref().and_then(Path::parent) {
            Some(parent) if listed(parent) => parent.to_string_lossy().into_owned(),
            Some(_) => String::new(),
            None => {
                let docs = home.join("Documents");
                let docs = if listed(&docs) { docs } else { home.clone() };
                docs.to_string_lossy().into_owned()
            }
        }
    });
    let mut typed = use_signal(|| {
        old.as_deref().map(|at| {
            if put_in.peek().is_empty() {
                at.to_string_lossy().into_owned()
            } else {
                at.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }
        })
    });
    let mut error = use_signal(|| None::<String>);
    let value = typed().unwrap_or_else(|| {
        if put_in().is_empty() {
            String::new()
        } else {
            usual.clone()
        }
    });
    let title = match (&one, &now) {
        (Some(_), Some((_, name, _))) if old.is_some() => format!("Mounted: {name}"),
        (Some(_), Some((_, name, _))) => format!("Mount {name}"),
        _ => "Mount something".to_owned(),
    };
    let is_folder = now.as_ref().is_none_or(|one| one.2);
    let save = {
        let (value, old) = (value.clone(), old.clone());
        move |()| {
            let Some((spot, name, is_folder)) = picked() else {
                return;
            };
            let within = put_in();
            let at = if within.is_empty() {
                let at = value.trim_end_matches('/');
                if !at.starts_with('/') {
                    error.set(Some(
                        "Type a full path that starts with \"/\", such as /mnt/drive.".to_owned(),
                    ));
                    return;
                }
                PathBuf::from(at)
            } else if value.is_empty() || value.contains('/') {
                error.set(Some("Type a name without \"/\".".to_owned()));
                return;
            } else {
                Path::new(&within).join(&value)
            };
            if old.as_ref() != Some(&at) {
                let others: Vec<Mount> = shared
                    .choices
                    .peek()
                    .mounts
                    .iter()
                    .filter(|one| one.what != spot)
                    .cloned()
                    .collect();
                if let Err(problem) = check_place(is_folder, &at, &others) {
                    error.set(Some(problem.to_string()));
                    return;
                }
            }
            let text = format!("{name} is mounted at {}.", at.display());
            let saved = shared.choose(move |chosen| {
                chosen.mounts.retain(|one| one.what != spot);
                chosen.mounts.push(Mount { what: spot, at });
            });
            if saved {
                close(shared);
                shared.say(text);
            }
        }
    };
    let enter = save.clone();
    let mounted = old
        .is_some()
        .then(|| now.as_ref().map(|one| one.0.clone()))
        .flatten();
    rsx! {
        Dialog {
            title,
            onclose: move |()| close(shared),
            actions: rsx! {
                if let Some(spot) = mounted {
                    Button {
                        label: "Unmount",
                        look: Look::Danger,
                        onclick: move |()| {
                            close(shared);
                            unmount(shared, &spot);
                        },
                    }
                }
                Button { label: "Cancel", onclick: move |()| close(shared) }
                Button { label: if old.is_some() { "Save" } else { "Mount" }, look: Look::Primary, onclick: save }
            },
            if adds {
                Choice {
                    label: "What",
                    options: vec![
                        ("/".to_owned(), "Everything, all accounts".to_owned()),
                        ("one".to_owned(), "An account or a folder".to_owned()),
                    ],
                    chosen: if everything() { "/" } else { "one" },
                    onchange: move |value: String| everything.set(value == "/"),
                }
                if !everything() {
                    PickFolder { target }
                }
            }
            p { class: "quiet",
                "It shows up as an ordinary "
                if is_folder { "folder" } else { "file" }
                " there. Its download rule still decides what is stored on this computer."
            }
            Choice {
                label: "Put it in",
                options: places.clone(),
                chosen: put_in(),
                onchange: move |value: String| {
                    put_in.set(value);
                    typed.set(None);
                    error.set(None);
                },
            }
            TextField {
                label: if put_in().is_empty() { "Full path" } else { "With the name" },
                value,
                error: error(),
                hint: put_in().is_empty().then(|| "Such as /mnt/drive".to_owned()),
                oninput: move |text| typed.set(Some(text)),
                onenter: enter,
            }
        }
    }
}
