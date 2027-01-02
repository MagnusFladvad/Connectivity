//! The parts pages are made of.

mod lists;
mod marks;

use std::cell::Cell;
use std::rc::Rc;

use dioxus::prelude::*;

use crate::{Platform, platform};

pub use lists::{Folding, Notice, Row, Section, TitleBar, Views};
pub use marks::{AccountTag, Mark, Status, StatusMark, letters};

/// A picture beside words. It is hidden from screen readers: the words say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say what they show")]
pub enum Icon {
    Add,
    Back,
    Calendar,
    Check,
    Clock,
    Close,
    Cloud,
    Computer,
    Copy,
    Details,
    Done,
    Dots,
    Download,
    Edit,
    External,
    File,
    Folder,
    Grid,
    Hourglass,
    Image,
    List,
    /// A house: an overview, where an app starts.
    Home,
    Lock,
    Mail,
    Menu,
    More,
    Move,
    Next,
    OnComputer,
    Pause,
    Paused,
    Person,
    Play,
    Refresh,
    Restore,
    Search,
    Settings,
    Share,
    Trash,
    Up,
    Down,
    Upload,
    Warning,
}

impl Icon {
    /// Every icon.
    pub const ALL: &'static [Self] = &[
        Self::Add,
        Self::Back,
        Self::Calendar,
        Self::Check,
        Self::Clock,
        Self::Close,
        Self::Cloud,
        Self::Computer,
        Self::Copy,
        Self::Details,
        Self::Done,
        Self::Dots,
        Self::Download,
        Self::Edit,
        Self::External,
        Self::File,
        Self::Folder,
        Self::Grid,
        Self::Hourglass,
        Self::Image,
        Self::List,
        Self::Home,
        Self::Lock,
        Self::Mail,
        Self::Menu,
        Self::More,
        Self::Move,
        Self::Next,
        Self::OnComputer,
        Self::Pause,
        Self::Paused,
        Self::Person,
        Self::Play,
        Self::Refresh,
        Self::Restore,
        Self::Search,
        Self::Settings,
        Self::Share,
        Self::Trash,
        Self::Up,
        Self::Down,
        Self::Upload,
        Self::Warning,
    ];

    /// The strokes, on a 24 by 24 grid.
    fn path(self) -> &'static str {
        match self {
            Self::Add => "M12 5v14M5 12h14",
            Self::Back => "M15 5l-7 7 7 7",
            Self::Calendar => "M4 6h16v14H4zM4 10.5h16M8.5 3.5v4M15.5 3.5v4",
            Self::Check => "M5 12.5l4.5 4.5L19 7.5",
            Self::Clock => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3.5 2",
            Self::Close => "M6 6l12 12M18 6L6 18",
            Self::Cloud => {
                "M7 18.5a4.3 4.3 0 0 1-.4-8.6A5.6 5.6 0 0 1 17.3 9a4.8 4.8 0 0 1-.3 9.5z"
            }
            Self::Computer => "M4 5h16v11H4zM9 20h6M12 16v4",
            Self::Copy => "M9 9h11v11H9zM15 9V4H4v11h5",
            Self::Details => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v5M12 7.6v.1",
            Self::Done => "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM8 12.2l2.8 2.8L16 9.5",
            Self::Dots => "M12 5h.01M12 12h.01M12 19h.01",
            Self::Download => "M12 4v11M7.5 10.5L12 15l4.5-4.5M5 20h14",
            Self::Edit => "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3",
            Self::External => "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6",
            Self::File => "M6 3h8l4 4v14H6zM14 3v4h4",
            Self::Folder => "M3 6h6l2 2.5h10V19H3z",
            Self::Grid => "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
            Self::Hourglass => "M7 4h10M7 20h10M8 4c0 5 8 6 8 8s-8 3-8 8M16 4c0 5-8 6-8 8s8 3 8 8",
            Self::Image => "M4 5h16v14H4zM4 16l5-5 4 4 2.5-2.5L20 17M15.5 9v.1",
            Self::Home => "M4 11l8-7 8 7v9H4z",
            Self::List => "M9 6h11M9 12h11M9 18h11M4.5 6v.1M4.5 12v.1M4.5 18v.1",
            Self::Lock => "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
            Self::Mail => "M3 6h18v13H3zM3.5 7l8.5 6.5L20.5 7",
            Self::Menu => "M4 7h16M4 12h16M4 17h16",
            Self::More => "M6 9.5l6 6 6-6",
            Self::Move => "M4 12h15M13.5 6.5L19 12l-5.5 5.5",
            Self::Next => "M9 5l7 7-7 7",
            Self::OnComputer => "M4 5h16v11H4zM2 20h20M9 10.5l2 2 4-4",
            Self::Pause => "M8 5v14M16 5v14",
            Self::Paused => "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM10 9v6M14 9v6",
            Self::Person => "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4.5 20a7.5 7.5 0 0 1 15 0",
            Self::Play => "M8 5l11 7-11 7z",
            Self::Refresh => "M19 5v5h-5M5 19v-5h5M18.5 10A7 7 0 0 0 6 8M5.5 14A7 7 0 0 0 18 16",
            Self::Restore => "M4 5v5h5M4.5 10A8 8 0 1 1 4 14",
            Self::Search => "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13zM15.5 15.5L20 20",
            Self::Settings => "M4 8h9M17 8h3M4 16h3M11 16h9M15 6v4M9 14v4",
            Self::Share => {
                "M17 4a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM17 16a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM8.8 11.1l6.4-4M8.8 12.9l6.4 4"
            }
            Self::Trash => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5",
            Self::Up => "M12 19V6M6.5 11.5L12 6l5.5 5.5",
            Self::Down => "M12 5v13M6.5 12.5L12 18l5.5-5.5",
            Self::Upload => "M12 15V4M7.5 8.5L12 4l4.5 4.5M5 20h14",
            Self::Warning => "M12 4l9.5 16h-19zM12 10v5M12 17.5v.1",
        }
    }
}

/// Shows an [`Icon`].
#[component]
pub fn Picture(
    /// Which.
    icon: Icon,
) -> Element {
    rsx! {
        svg {
            class: "icon",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.8",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            path { d: icon.path() }
        }
    }
}

/// How much a button stands out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// The one thing the page is for.
    Primary,
    /// Anything else.
    #[default]
    Plain,
    /// Something that takes away.
    Danger,
    /// Without a border, in a bar.
    Bare,
}

impl Look {
    fn class(self) -> &'static str {
        match self {
            Self::Primary => "button primary",
            Self::Plain => "button",
            Self::Danger => "button danger",
            Self::Bare => "button bare",
        }
    }
}

/// The control the user used last, which gets the focus back when a question
/// it opened is answered.
#[derive(Clone, Copy)]
struct LastUsed(Signal<Option<Rc<MountedData>>>);

/// Whether a field in a question takes the focus. The question then leaves it
/// alone: taking it late would lose what the user types.
#[derive(Clone, Default)]
struct FieldTakesFocus(Rc<Cell<bool>>);

/// A button.
#[component]
pub fn Button(
    /// What it does. Always given, also when only the icon shows.
    label: String,
    /// Called when it's used.
    onclick: EventHandler<()>,
    /// How much it stands out.
    #[props(default)]
    look: Look,
    /// A picture before the words.
    #[props(default)]
    icon: Option<Icon>,
    /// Shows only the icon; the label becomes a tooltip.
    #[props(default)]
    icon_only: bool,
    /// What it is for, where several buttons have the same label. Only screen
    /// readers get it, after the label.
    #[props(default)]
    about: Option<String>,
    /// It can't be used now. It stays reachable by keyboard, so that `hint`
    /// can say why.
    #[props(default)]
    disabled: bool,
    /// Whether what it opens is open, for a button that opens a list.
    #[props(default)]
    expanded: Option<bool>,
    /// More about it, as a tooltip and for screen readers.
    #[props(default)]
    hint: Option<String>,
    /// The page it opens is the one shown.
    #[props(default)]
    current: bool,
) -> Element {
    let mut itself = use_signal(|| None::<Rc<MountedData>>);
    let last_used = try_consume_context::<LastUsed>();
    let title = hint.clone().or_else(|| icon_only.then(|| label.clone()));
    let name = match about {
        Some(about) => Some(full_name(&label, Some(&about))),
        None => icon_only.then(|| label.clone()),
    };
    rsx! {
        button {
            class: look.class(),
            r#type: "button",
            title,
            "aria-label": name,
            "aria-disabled": if disabled { "true" },
            "aria-current": if current { "page" },
            "aria-expanded": expanded.map(|is| if is { "true" } else { "false" }),
            onmounted: move |event| itself.set(Some(event.data())),
            onclick: move |event| {
                event.stop_propagation();
                if disabled {
                    return;
                }
                if let Some(mut last) = last_used {
                    last.0.set(itself());
                }
                onclick.call(());
            },
            if let Some(icon) = icon {
                Picture { icon }
            }
            if !icon_only {
                span { "{label}" }
            }
        }
    }
}

/// Opens a link that was clicked. A window asks the desktop for that, the same
/// way as for a file. In a browser, the browser follows the link.
fn follow(event: &MouseEvent, href: &str) {
    let is_page = ["https://", "http://", "mailto:"]
        .iter()
        .any(|start| href.starts_with(start));
    if is_page && try_consume_context::<Platform>().is_some_and(|platform| platform.open(href)) {
        event.prevent_default();
    }
}

/// A link that looks like a button, to a page outside the app. It opens in the
/// user's browser.
#[component]
pub fn LinkButton(
    /// What it opens.
    label: String,
    /// The page.
    href: String,
    /// How much it stands out.
    #[props(default)]
    look: Look,
    /// Called as well when it's used.
    #[props(default)]
    onclick: EventHandler<()>,
) -> Element {
    rsx! {
        a {
            class: look.class(),
            href: "{href}",
            target: "_blank",
            rel: "noreferrer noopener",
            onclick: move |event| {
                follow(&event, &href);
                onclick.call(());
            },
            Picture { icon: Icon::External }
            "{label}"
        }
    }
}

/// A setting that is on or off, with its name.
#[component]
pub fn Switch(
    /// What it turns on.
    label: String,
    /// What it is for, as with a [`Button`].
    #[props(default)]
    about: Option<String>,
    /// Whether it's on.
    on: bool,
    /// Called with what the user wants.
    onchange: EventHandler<bool>,
    /// A line under the name.
    #[props(default)]
    hint: Option<String>,
    /// A picture before the name.
    #[props(default)]
    icon: Option<Icon>,
    /// Another control, before the switch.
    #[props(default)]
    children: Element,
) -> Element {
    let name = full_name(&label, about.as_deref());
    rsx! {
        div { class: "line",
            div { class: "what",
                // The picture is part of the name, so that it takes no column.
                span {
                    if let Some(icon) = icon {
                        Picture { icon }
                    }
                    "{label}"
                }
                if let Some(hint) = &hint {
                    p { class: "hint", "{hint}" }
                }
            }
            {children}
            button {
                class: "switch",
                r#type: "button",
                role: "switch",
                "aria-checked": if on { "true" } else { "false" },
                "aria-label": "{name}",
                onclick: move |_| onchange.call(!on),
                span { "aria-hidden": "true",
                    if on { "On" } else { "Off" }
                }
                span { class: "track" }
            }
        }
    }
}

/// A name and its value on one line, with an optional control after it.
#[component]
pub fn Line(
    /// The name.
    label: String,
    /// The value.
    #[props(default)]
    value: Option<String>,
    /// What it is for.
    #[props(default)]
    hint: Option<String>,
    /// A control, such as a button.
    #[props(default)]
    children: Element,
) -> Element {
    rsx! {
        div { class: "line",
            div { class: "what",
                span { "{label}" }
                if let Some(hint) = &hint {
                    p { class: "hint", "{hint}" }
                }
            }
            if let Some(value) = value {
                div { class: "value", "{value}" }
            }
            {children}
        }
    }
}

/// A box to tick.
#[component]
pub fn Check(
    /// What ticking it says.
    label: String,
    /// Whether it's ticked.
    checked: bool,
    /// Called with what the user wants.
    onchange: EventHandler<bool>,
) -> Element {
    rsx! {
        label { class: "check",
            input {
                r#type: "checkbox",
                checked,
                onchange: move |event| onchange.call(event.checked()),
            }
            span { "{label}" }
        }
    }
}

/// The menu that is open: only one is at a time.
#[derive(Clone, Copy)]
struct OpenMenu(Signal<Option<String>>);

/// A button that opens a list of further actions, as [`MenuEntry`]s. It closes
/// when one is used, with Escape, and with a click elsewhere.
#[component]
pub fn Menu(
    /// The button's name, also the menu's. Unique on a page.
    label: String,
    /// The entries.
    children: Element,
) -> Element {
    let mut open = use_context::<OpenMenu>().0;
    let mut itself = use_signal(|| None::<Rc<MountedData>>);
    let mut last_used = use_context::<LastUsed>().0;
    let is_open = open.read().as_deref() == Some(label.as_str());
    use_drop({
        let label = label.clone();
        move || {
            if open.peek().as_deref() == Some(label.as_str()) {
                open.set(None);
            }
        }
    });
    let id = use_control_id();
    rsx! {
        div {
            class: "menu",
            onkeydown: move |event| {
                if is_open && event.key() == Key::Escape {
                    event.stop_propagation();
                    open.set(None);
                    if let Some(button) = itself.peek().clone() {
                        spawn(async move {
                            let _ = button.set_focus(true).await;
                        });
                    }
                }
            },
            button {
                class: "button",
                r#type: "button",
                "aria-expanded": if is_open { "true" } else { "false" },
                "aria-controls": "{id}",
                onmounted: move |event| itself.set(Some(event.data())),
                onclick: {
                    let label = label.clone();
                    move |event: MouseEvent| {
                        event.stop_propagation();
                        last_used.set(itself());
                        open.set((!is_open).then(|| label.clone()));
                    }
                },
                "{label}"
                Picture { icon: Icon::More }
            }
            if is_open {
                div { class: "behind", onclick: move |_| open.set(None) }
                ul { id: "{id}", "aria-label": "{label}", {children} }
            }
        }
    }
}

/// An action in a [`Menu`].
#[component]
pub fn MenuEntry(
    /// What it does.
    label: String,
    /// Called when it's used.
    #[props(default)]
    onclick: EventHandler<()>,
    /// A page outside the app that it opens.
    #[props(default)]
    href: Option<String>,
    /// It takes away.
    #[props(default)]
    danger: bool,
    /// What it needs, such as "Paid".
    #[props(default)]
    badge: Option<String>,
) -> Element {
    let mut open = use_context::<OpenMenu>().0;
    let class = if danger { "danger" } else { "" };
    rsx! {
        li {
            if let Some(href) = href {
                a {
                    href: "{href}",
                    target: "_blank",
                    rel: "noreferrer noopener",
                    onclick: move |event| {
                        follow(&event, &href);
                        open.set(None);
                    },
                    span { class: "grow", "{label}" }
                    Picture { icon: Icon::External }
                }
            } else {
                button {
                    r#type: "button",
                    class,
                    onclick: move |event| {
                        event.stop_propagation();
                        open.set(None);
                        onclick.call(());
                    },
                    span { class: "grow", "{label}" }
                    if let Some(badge) = badge {
                        span { class: "badge", "{badge}" }
                    }
                }
            }
        }
    }
}

/// A line to type in.
#[component]
pub fn TextField(
    /// Its name. It also makes the control's ID, so it's unique on a page.
    label: String,
    /// The text.
    value: String,
    /// Called with the text on every change.
    oninput: EventHandler<String>,
    /// Called when Enter is pressed.
    #[props(default)]
    onenter: EventHandler<()>,
    /// What is wrong with the text.
    #[props(default)]
    error: Option<String>,
    /// Gets the focus when it appears.
    #[props(default)]
    focus: bool,
    /// What is typed, such as `text`, `email` or `date`.
    #[props(default = "text")]
    kind: &'static str,
    /// A line under it.
    #[props(default)]
    hint: Option<String>,
) -> Element {
    let id = use_control_id();
    let error_id = format!("{id}-error");
    let hint_id = format!("{id}-hint");
    use_hook(|| {
        if let Some(takes) = try_consume_context::<FieldTakesFocus>().filter(|_| focus) {
            takes.0.set(true);
        }
    });
    rsx! {
        div { class: "field",
            label { r#for: "{id}", "{label}" }
            input {
                class: "input",
                id: "{id}",
                r#type: kind,
                autocomplete: if kind == "password" { "current-password" } else { "off" },
                value: "{value}",
                "aria-invalid": if error.is_some() { "true" },
                "aria-describedby": if error.is_some() { error_id.clone() } else if hint.is_some() { hint_id.clone() },
                oninput: move |event| oninput.call(event.value()),
                onkeydown: move |event| {
                    if event.key() == Key::Enter {
                        onenter.call(());
                    }
                },
                onmounted: move |event| async move {
                    if focus {
                        let _ = event.set_focus(true).await;
                    }
                },
            }
            if let Some(hint) = &hint {
                p { class: "quiet", id: "{hint_id}", "{hint}" }
            }
            if let Some(error) = &error {
                p { id: "{error_id}", role: "alert", "{error}" }
            }
        }
    }
}

/// The search field of the top bar.
#[component]
pub fn Search(
    /// What it searches ("Search files").
    label: String,
    /// The text.
    value: String,
    /// Called with the text on every change.
    oninput: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "search", role: "search",
            Picture { icon: Icon::Search }
            input {
                class: "input",
                r#type: "search",
                "aria-label": "{label}",
                placeholder: "{label}",
                value: "{value}",
                oninput: move |event| oninput.call(event.value()),
            }
        }
    }
}

/// One of a few choices.
#[component]
pub fn Choice(
    /// Its name.
    label: String,
    /// What it is for, as with a [`Button`].
    #[props(default)]
    about: Option<String>,
    /// The choices, as (value, words).
    options: Vec<(String, String)>,
    /// The value chosen now.
    chosen: String,
    /// Called with the value the user picks.
    onchange: EventHandler<String>,
) -> Element {
    let id = use_control_id();
    let name = about.map(|about| full_name(&label, Some(&about)));
    rsx! {
        div { class: "line",
            label { class: "what", r#for: "{id}",
                span { "{label}" }
            }
            select {
                class: "input",
                id: "{id}",
                "aria-label": name,
                onchange: move |event| onchange.call(event.value()),
                for (value , words) in options {
                    option { key: "{value}", value: "{value}", selected: value == chosen, "{words}" }
                }
            }
        }
    }
}

/// A control's name for screen readers: its label, and what it is for.
fn full_name(label: &str, about: Option<&str>) -> String {
    about.map_or_else(|| label.to_owned(), |about| format!("{label} {about}"))
}

/// An ID that ties a control to its label. Two controls can have the same
/// label, one for each account for example, so it isn't made of the label.
fn use_control_id() -> String {
    use_hook(|| format!("field-{}", dioxus::core::current_scope_id().0))
}

/// How a card stands out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weight {
    /// Settings and facts.
    #[default]
    Normal,
    /// A step the user is in.
    Strong,
    /// Something is wrong.
    Danger,
}

/// A titled group.
#[component]
pub fn Card(
    /// Its title.
    title: String,
    /// How it stands out.
    #[props(default)]
    weight: Weight,
    /// What is in it.
    children: Element,
) -> Element {
    let class = match weight {
        Weight::Normal => "card",
        Weight::Strong => "card strong",
        Weight::Danger => "card danger",
    };
    rsx! {
        section { class, "aria-label": "{title}",
            h3 { "{title}" }
            {children}
        }
    }
}

/// How far something is.
#[component]
pub fn Progress(
    /// Of what.
    label: String,
    /// Done so far.
    done: u64,
    /// In all.
    all: u64,
) -> Element {
    rsx! {
        progress { "aria-label": "{label}", value: "{done}", max: "{all.max(1)}" }
    }
}

/// Something that happened, read out by screen readers. It must be on the page
/// all the time, empty until there is something to say.
#[component]
pub fn Announcement(
    /// What to say.
    text: String,
) -> Element {
    rsx! {
        p { class: "unseen", role: "status", "{text}" }
    }
}

/// Whether the side lies over the page, in a window too narrow for both.
#[derive(Clone, Copy)]
struct SideOpen(Signal<bool>);

/// Puts the side away once the user has chosen something in it.
fn close_side() {
    if let Some(mut open) = try_consume_context::<SideOpen>() {
        open.0.set(false);
    }
}

/// An entry of the side.
#[component]
pub fn SideEntry(
    /// Its name.
    label: String,
    /// Whether its page is shown.
    current: bool,
    /// Called when it's chosen.
    onclick: EventHandler<()>,
    /// A picture before the name.
    #[props(default)]
    icon: Option<Icon>,
    /// An account's letters before the name, from [`letters`].
    #[props(default)]
    mark: Option<String>,
    /// A number after it.
    #[props(default)]
    count: Option<usize>,
    /// Under the name of an account: which service it is.
    #[props(default)]
    service: Option<String>,
    /// What is under the name and service, such as a [`StatusMark`].
    #[props(default)]
    end: Option<Element>,
    /// What the page's script knows it by, if something can be let go over it.
    #[props(default)]
    into: Option<String>,
    /// Called when something is let go over it.
    #[props(default)]
    ondrop: Option<EventHandler<DragEvent>>,
) -> Element {
    rsx! {
        li {
            "data-into-name": if into.is_some() { "{label}" },
            "data-into": into,
            ondrop: move |event| {
                if let Some(ondrop) = &ondrop {
                    ondrop.call(event);
                }
            },
            button {
                class: "entry",
                r#type: "button",
                "aria-current": if current { "page" },
                onclick: move |_| {
                    close_side();
                    onclick.call(());
                },
                if let Some(icon) = icon {
                    Picture { icon }
                }
                if let Some(letters) = mark {
                    Mark { letters }
                }
                span { class: "grow",
                    "{label}"
                    if let Some(service) = service {
                        " "
                        span { class: "service", "{service}" }
                    }
                    if let Some(end) = end {
                        " "
                        span { class: "under", {end} }
                    }
                }
                if let Some(count) = count {
                    strong { class: "count", "{count}" }
                }
            }
        }
    }
}

/// An account at the side, which folds away what is under it. All accounts look
/// the same: none is the main one.
#[component]
pub fn SideAccount(
    /// Its address or name.
    name: String,
    /// Its letters, from [`letters`].
    #[props(default)]
    mark: Option<String>,
    /// The service it's at.
    service: String,
    /// Whether what is under it shows.
    open: bool,
    /// Called when the user folds or unfolds it.
    ontoggle: EventHandler<()>,
    /// What needs attention, such as "Stopped".
    #[props(default)]
    badge: Option<String>,
    /// What is under it.
    children: Element,
) -> Element {
    rsx! {
        section { class: "account", "aria-label": "{name} ({service})",
            button {
                class: "entry",
                r#type: "button",
                "aria-expanded": if open { "true" } else { "false" },
                onclick: move |_| ontoggle.call(()),
                if let Some(letters) = mark.clone() {
                    Mark { letters }
                } else {
                    Picture { icon: Icon::Next }
                }
                span { class: "grow",
                    "{name}"
                    span { class: "service", "{service}" }
                }
                if let Some(badge) = badge {
                    span { class: "badge", "{badge}" }
                }
                if mark.is_some() {
                    svg {
                        class: "fold",
                        view_box: "0 0 24 24",
                        fill: "none",
                        stroke: "currentColor",
                        stroke_width: "1.8",
                        "aria-hidden": "true",
                        path { d: Icon::Next.path() }
                    }
                }
            }
            if open {
                {children}
            }
        }
    }
}

/// The app's main button in the top bar, such as "New event".
#[derive(Clone, Copy, PartialEq)]
pub struct MainButton {
    /// Its words.
    pub label: &'static str,
    /// Its picture, which is all that shows in a narrow window.
    pub icon: Icon,
    /// Whether the page it leads to is shown.
    pub current: bool,
    /// Called when it's chosen.
    pub onclick: EventHandler<()>,
}

/// The frame of every app: its name, a search field, its main button, Settings, the side,
/// whose width the user can change, and the page. While `dialog` is given, only it can be used.
#[component]
pub fn Frame(
    /// The app's name.
    title: String,
    /// The app's picture beside its name. With it, the side folds away in a
    /// narrow window.
    #[props(default)]
    icon: Option<Icon>,
    /// The [`Search`] field. The top bar holds the name, this, the main button
    /// and Settings, in every app, and nothing else.
    search: Element,
    /// The main button, if there is something to make or add now.
    #[props(default)]
    main: Option<MainButton>,
    /// Whether the settings are shown.
    settings: bool,
    /// Called when Settings is chosen.
    onsettings: EventHandler<()>,
    /// [`SideEntry`]s in `ul`s, with an `h2` above each further group.
    side: Element,
    /// A [`Dialog`].
    #[props(default)]
    dialog: Option<Element>,
    /// What was just done, if anything ([`Message`]).
    #[props(default)]
    said: Option<String>,
    /// Which page it is, in any words. When they change, it is shown from its top.
    #[props(default)]
    place: String,
    /// The page.
    children: Element,
) -> Element {
    let mut last_used = use_context_provider(|| LastUsed(Signal::new(None)));
    use_context_provider(|| OpenMenu(Signal::new(None)));
    let mut side_open = use_context_provider(|| SideOpen(Signal::new(false)));
    let mut side_button = use_signal(|| None::<Rc<MountedData>>);
    use_future(crate::look::follow);
    let asking = dialog.is_some();
    let is_open = (side_open.0)();
    let unopened = platform::UNOPENED.read().clone();
    rsx! {
        div { class: "app", inert: if asking { "true" },
            header { class: "top",
                div { class: "brand",
                    if let Some(icon) = icon {
                        button {
                            class: "button bare opens-side",
                            r#type: "button",
                            "aria-label": "Menu",
                            "aria-controls": "side",
                            "aria-expanded": if is_open { "true" } else { "false" },
                            onmounted: move |event| side_button.set(Some(event.data())),
                            onclick: move |_| {
                                last_used.0.set(side_button());
                                side_open.0.set(!is_open);
                            },
                            Picture { icon: Icon::Menu }
                        }
                        span { class: "sign",
                            Picture { icon }
                        }
                    }
                    h1 { "{title}" }
                }
                div { class: "rest",
                    {search}
                    div { class: "actions",
                        if let Some(main) = main {
                            Button {
                                label: main.label,
                                look: Look::Primary,
                                icon: main.icon,
                                current: main.current,
                                onclick: main.onclick,
                            }
                        }
                        Button {
                            label: "Settings",
                            icon: Icon::Settings,
                            current: settings,
                            onclick: onsettings,
                        }
                    }
                }
            }
            nav {
                class: if is_open { "side open" } else { "side" },
                id: "side",
                "aria-label": "{title}",
                onkeydown: move |event| {
                    if is_open && event.key() == Key::Escape {
                        side_open.0.set(false);
                        if let Some(button) = side_button.peek().clone() {
                            spawn(async move {
                                let _ = button.set_focus(true).await;
                            });
                        }
                    }
                },
                {side}
            }
            div {
                class: "edge",
                role: "separator",
                tabindex: "0",
                title: "Drag to change the width. Double-click to fit it.",
                "aria-label": "Width of the side menu",
                "aria-orientation": "vertical",
                "aria-controls": "side",
                onmounted: |_| {
                    dioxus::document::eval(include_str!("edge.js"));
                },
            }
            // Another page is another element, so that it starts at its top.
            for place in [place] {
                main { key: "{place}", class: "body",
                    if let Some(page) = unopened.clone() {
                        Unopened { page }
                    }
                    {children.clone()}
                }
            }
        }
        // Outside the page, which scrolls.
        if let Some(text) = said {
            Message { text }
        }
        {dialog}
    }
}

/// A page that no browser opened, and how to get there still.
#[component]
fn Unopened(page: String) -> Element {
    rsx! {
        Notice { title: "No browser opened", danger: true,
            p { "Open this link yourself:" }
            p { "{page}" }
            div { class: "buttons",
                Button {
                    label: "Close",
                    icon: Icon::Close,
                    onclick: move |()| *platform::UNOPENED.write() = None,
                }
            }
        }
    }
}

/// What was just done, at the bottom of the window. Screen readers say it. It
/// must be there all the time, empty until there is something to say, so a
/// [`Frame`] has it.
#[component]
fn Message(
    /// What to say.
    text: String,
) -> Element {
    rsx! {
        p { class: "message", role: "status",
            if !text.is_empty() {
                "{text}"
            }
        }
    }
}

/// A question over the page. It takes the focus, closes with Escape, and gives
/// the focus back to the button that opened it.
#[component]
pub fn Dialog(
    /// The question.
    title: String,
    /// Called when the user wants none of the answers.
    onclose: EventHandler<()>,
    /// The answers, as [`Button`]s. The first gets no special treatment, so a
    /// question about deleting never has its danger one key away.
    actions: Element,
    /// More about it.
    children: Element,
) -> Element {
    let last_used = try_consume_context::<LastUsed>();
    let field = use_context_provider(FieldTakesFocus::default);
    use_drop(move || {
        if let Some(button) = last_used.and_then(|last| last.0.peek().clone()) {
            dioxus::core::spawn_forever(async move {
                let _ = button.set_focus(true).await;
            });
        }
    });
    rsx! {
        div { class: "over",
            div {
                class: "dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "{title}",
                tabindex: "-1",
                onmounted: move |event| {
                    let leaves_it = field.0.get();
                    async move {
                        if !leaves_it {
                            let _ = event.set_focus(true).await;
                        }
                    }
                },
                onkeydown: move |event| {
                    if event.key() == Key::Escape {
                        onclose.call(());
                    }
                },
                h2 { "{title}" }
                {children}
                div { class: "buttons", {actions} }
            }
        }
    }
}
