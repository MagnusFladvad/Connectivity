//! Everything about an item, in a dialog.

use app_ui::parts::{Button, Dialog};
use app_ui::{Platform, use_platform, words};
use dioxus::prelude::*;

use super::dialogs::close;
use super::listing::{Local, kind, use_local};
use super::load::use_loaded;
use super::{Here, Problems, Shared};
use crate::{Kind, Sharing};

#[component]
pub fn Details(here: Here) -> Element {
    let shared = Shared::use_it();
    let item = here.item.clone();
    let mut show_checksum = use_signal(|| false);
    let local = use_local(&here);
    let place = use_loaded({
        let here = here.clone();
        move |ready| {
            let here = here.clone();
            async move {
                let files = ready.hub.files(&here.account.id).await?;
                let above = files.above(&here.item.id).await?;
                let is_own = above.first().is_some_and(|first| first.id == files.top());
                let mut names = vec![here.account.title()];
                if here.item.parent.is_none() {
                    names.push("Shared with me".to_owned());
                }
                let below = above.into_iter().skip(usize::from(is_own));
                names.extend(below.map(|folder| folder.name));
                Ok(names.join(" / "))
            }
        }
    });
    let place = match &*place.read() {
        Some(Ok(place)) => place.clone(),
        Some(Err(_)) => here.account.title(),
        None => "…".to_owned(),
    };
    let is_file = item.kind == Kind::File;
    let is_here = match local() {
        Some(Local::Open) => "Yes, until you close it",
        Some(Local::Coming(..)) => "Downloading",
        None => "No, only online",
    };
    let on_web = use_platform() == Platform::Web;
    rsx! {
        Dialog {
            title: item.name.clone(),
            onclose: move |()| close(shared),
            actions: rsx! {
                Button { label: "Close", onclick: move |()| close(shared) }
            },
            Problems {}
            if !item.verified {
                p { class: "box", "Drive could not prove who made this item. Open it only if you expected it." }
            }
            dl { class: "facts",
                div { dt { "Kind" } dd { "{kind(&item)}" } }
                if let Some(size) = item.size {
                    div { dt { "Size" } dd { "{words::size(size)}" } }
                }
                div { dt { "Changed" } dd { "{words::time(item.changed)}" } }
                div { dt { "Created" } dd { "{words::time(item.created)}" } }
                if let Some(deleted) = item.deleted {
                    div { dt { "Deleted" } dd { "{words::time(deleted)}" } }
                } else {
                    if is_file && !on_web {
                        div { dt { "On this computer" } dd { "{is_here}" } }
                    }
                    div { dt { "Place" } dd { "{place}" } }
                    div { dt { "Who can see it" } dd { SharedWith { here } } }
                }
                if let Some(checksum) = item.checksum {
                    div {
                        dt { "Checksum (SHA-1)" }
                        dd {
                            if show_checksum() {
                                "{checksum}"
                            } else {
                                Button { label: "Show", about: "the checksum", onclick: move |()| show_checksum.set(true) }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Who can see an item, in words.
fn who(sharing: &Sharing) -> String {
    let mut who: Vec<String> = sharing.people.iter().map(|one| one.email.clone()).collect();
    if sharing.link.is_some() {
        who.push("anyone with the link".to_owned());
    }
    match who.pop() {
        None => "Only you".to_owned(),
        Some(last) if who.is_empty() => format!("You and {last}"),
        Some(last) => format!("You, {} and {last}", who.join(", ")),
    }
}

#[component]
fn SharedWith(here: Here) -> Element {
    let is_others = here.item.parent.is_none();
    let sharing = use_loaded(move |ready| {
        let (account, id) = (here.account.id.clone(), here.item.id.clone());
        async move { ready.hub.files(&account).await?.sharing(&id).await }
    });
    let text = match &*sharing.read() {
        _ if is_others => "Someone shares it with you".to_owned(),
        Some(Ok(sharing)) => who(sharing),
        // Those who only got it may not see who else did.
        Some(Err(_)) => "Not known".to_owned(),
        None => "…".to_owned(),
    };
    rsx! { "{text}" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Access, Person, PublicLink, Role};

    #[test]
    fn it_is_told_who_can_see_an_item() {
        let person = |email: &str| Person {
            id: email.to_owned(),
            email: email.to_owned(),
            role: Role::View,
            access: Access::Has,
        };
        let mut sharing = Sharing::default();
        assert_eq!(who(&sharing), "Only you");
        sharing.people = vec![person("a@example.org")];
        assert_eq!(who(&sharing), "You and a@example.org");
        sharing.people.push(person("b@example.org"));
        sharing.link = Some(PublicLink {
            url: String::new(),
            role: Role::View,
            password: None,
            ends: None,
            opened: 0,
        });
        assert_eq!(
            who(&sharing),
            "You, a@example.org, b@example.org and anyone with the link"
        );
    }
}
