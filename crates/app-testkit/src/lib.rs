//! Tests the apps' pages in a real browser, because nothing can press the
//! buttons of a window ([`show`], [`Alone`]).
//!
//! Things are found by their role and name, as a screen reader finds them, so
//! a control that has no name can't be tested without giving it one.
//! [`Page::check`] looks for what WCAG 2.2 AA asks of every page and a
//! program can measure.
//!
//! The browser is Chromium or Chrome. `CONNECTIVITY_BROWSER` names another
//! program file.

mod assistant;
pub mod coverage;
mod desk;
mod show;
mod wayland;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::accessibility::{
    AxNode, AxPropertyName, QueryAxTreeParams,
};
use chromiumoxide::cdp::browser_protocol::dom::{
    BackendNodeId, FocusParams, GetBoxModelParams, GetDocumentParams, ResolveNodeParams,
    ScrollIntoViewIfNeededParams, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::emulation::{
    MediaFeature, SetDeviceMetricsOverrideParams, SetEmulatedMediaParams,
};
use chromiumoxide::cdp::browser_protocol::input::{
    DispatchDragEventParams, DispatchDragEventType, DispatchKeyEventParams, DispatchKeyEventType,
    DispatchMouseEventParams, DispatchMouseEventType, DragData, DragDataItem, EventDragIntercepted,
    InsertTextParams, MouseButton, SetInterceptDragsParams,
};
use chromiumoxide::cdp::browser_protocol::page::{
    CaptureScreenshotFormat, CaptureScreenshotParams,
};
use chromiumoxide::cdp::js_protocol::runtime::{CallArgument, CallFunctionOnParams};
use chromiumoxide::error::CdpError;
use chromiumoxide::layout::Point;
use futures_util::StreamExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

pub use assistant::{asks, soon};
pub use desk::Desk;
pub use show::{Alone, show, window_opens};
pub use wayland::{SHOWN, on_wayland};

/// Whether something is there but can't be used now.
fn is_off(node: &AxNode) -> bool {
    let properties = node.properties.iter().flatten();
    properties
        .filter(|one| one.name == AxPropertyName::Disabled)
        .any(|one| one.value.value == Some(true.into()))
}

/// How long something may take to appear. Longer than the calls to a service
/// that can't be reached are tried, and than a service takes to bring back an
/// older version of a file.
const PATIENCE: Duration = Duration::from_mins(1);

/// Something that is held over a page: see [`Page::carry`].
pub struct Carried {
    data: DragData,
    at: Point,
    modifiers: i64,
}

/// How the browser writes a key that is held.
fn held(key: &str) -> i64 {
    match key {
        "Control" => 2,
        "Shift" => 8,
        other => panic!("the key {other} is not known here"),
    }
}

/// An app's own program, serving its web page.
pub struct Site {
    link: String,
    _program: Child,
}

impl Site {
    /// Runs a program that prints its link with the key, such as
    /// `connectivity web`. It ends with this value.
    ///
    /// # Panics
    ///
    /// If it doesn't start or prints no link.
    pub async fn start(command: &mut Command) -> Self {
        let mut program = command
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("the program starts");
        let output = program.stdout.take().expect("its output is read");
        let mut lines = BufReader::new(output).lines();
        let link = tokio::time::timeout(PATIENCE, async {
            while let Some(line) = lines.next_line().await.expect("text") {
                let link = line.split_whitespace().find(|word| word.contains("/?key="));
                if let Some(link) = link {
                    return link.to_owned();
                }
            }
            panic!("the program ended without a link");
        })
        .await
        .expect("a link in time");
        // What it says later is read too: a program ends when nobody listens.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        Self {
            link,
            _program: program,
        }
    }

    /// The link with the key.
    #[must_use]
    pub fn link(&self) -> &str {
        &self.link
    }
}

/// Light or dark, as the computer would ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// Dark text on light.
    Light,
    /// Light text on dark.
    Dark,
}

/// A page in a browser of its own.
pub struct Page {
    tab: chromiumoxide::Page,
    _browser: Browser,
    _profile: tempfile::TempDir,
}

fn browser_file() -> PathBuf {
    if let Some(file) = std::env::var_os("CONNECTIVITY_BROWSER") {
        return file.into();
    }
    let names = [
        "chromium",
        "chromium-browser",
        "google-chrome-stable",
        "google-chrome",
    ];
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders)
        .flat_map(|folder| names.map(|name| folder.join(name)))
        .chain(["/opt/pw-browsers/chromium".into()])
        .find(|file| file.is_file())
        .expect("these tests need Chromium or Chrome; CONNECTIVITY_BROWSER can name its program")
}

/// The windows that [`Page::check`] tries: a whole large screen, a laptop, half
/// a screen, and a phone or very large text (WCAG 1.4.10).
pub const SIZES: [(i64, i64); 5] = [
    (1920, 960),
    (1440, 860),
    (1100, 700),
    (960, 860),
    (320, 900),
];

impl Page {
    /// Opens a link in a new browser with an empty profile.
    ///
    /// # Panics
    ///
    /// If there is no browser, or the page doesn't open.
    pub async fn open(link: &str, scheme: Scheme) -> Self {
        let profile = tempfile::tempdir().expect("a folder");
        let config = BrowserConfig::builder()
            .chrome_executable(browser_file())
            .user_data_dir(profile.path())
            .new_headless_mode()
            // Containers often can't have the sandbox, and only our page opens.
            .no_sandbox()
            // The browser itself has nobody to call.
            .args([
                "disable-background-networking",
                "disable-component-update",
                "disable-sync",
            ])
            .build()
            .expect("the settings are right");
        let (browser, mut events) = Browser::launch(config).await.expect("the browser starts");
        tokio::spawn(async move { while events.next().await.is_some() {} });
        let tab = browser.new_page("about:blank").await.expect("a page");
        let page = Self {
            tab,
            _browser: browser,
            _profile: profile,
        };
        page.resize(1440, 860).await;
        let scheme = match scheme {
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        };
        let media = SetEmulatedMediaParams::builder()
            .feature(MediaFeature::new("prefers-color-scheme", scheme))
            .build();
        page.tab.execute(media).await.expect("the scheme is set");
        page.tab.goto(link).await.expect("the page opens");
        page
    }

    /// Changes the size of the window, in CSS pixels.
    ///
    /// # Panics
    ///
    /// If the browser is gone.
    pub async fn resize(&self, width: i64, height: i64) {
        self.tab
            .execute(SetDeviceMetricsOverrideParams::new(
                width, height, 1.0, false,
            ))
            .await
            .expect("the size is set");
    }

    async fn nodes(&self, role: &str, name: Option<&str>) -> Vec<AxNode> {
        // The page may be changing right now: then nothing is found this time.
        self.asked_nodes(role, name).await.unwrap_or_default()
    }

    /// The same, or `None` if the page couldn't be asked.
    async fn asked_nodes(&self, role: &str, name: Option<&str>) -> Option<Vec<AxNode>> {
        let document = self.tab.execute(GetDocumentParams::default()).await.ok()?;
        let mut query = QueryAxTreeParams::builder()
            .backend_node_id(document.root.backend_node_id)
            .role(role);
        if let Some(name) = name {
            query = query.accessible_name(name);
        }
        let found = self.tab.execute(query.build()).await.ok()?;
        let mut nodes = found.result.nodes;
        nodes.retain(|node| !node.ignored);
        Some(nodes)
    }

    /// Whether something with this role and name is there now.
    pub async fn has(&self, role: &str, name: &str) -> bool {
        !self.nodes(role, Some(name)).await.is_empty()
    }

    /// Waits for something with this role and name.
    ///
    /// # Panics
    ///
    /// If it doesn't appear.
    pub async fn see(&self, role: &str, name: &str) {
        self.find(role, name).await;
    }

    /// Waits until nothing has this role and name. While a question is open,
    /// nobody can reach the page behind it, and nothing there is found. So this
    /// waits until it is closed, unless it is about the question itself.
    ///
    /// # Panics
    ///
    /// If it stays.
    pub async fn gone(&self, role: &str, name: &str) {
        let gone = tokio::time::timeout(PATIENCE, async {
            loop {
                let covered = role != "dialog"
                    && self
                        .asked_nodes("dialog", None)
                        .await
                        .is_none_or(|open| !open.is_empty());
                let there = self.asked_nodes(role, Some(name)).await;
                if !covered && there.is_some_and(|there| there.is_empty()) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(gone.await.is_ok(), "{role} \"{name}\" is still there");
    }

    /// Waits for a text anywhere on the page.
    ///
    /// # Panics
    ///
    /// If it doesn't appear.
    pub async fn read(&self, text: &str) {
        let seen = tokio::time::timeout(PATIENCE, async {
            while !self.text().await.contains(text) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(
            seen.await.is_ok(),
            "\"{text}\" is not in:\n{}",
            self.text().await
        );
    }

    /// All text on the page.
    pub async fn text(&self) -> String {
        self.ask("document.body.innerText").await
    }

    /// Waits until a script is true. For what has no role, such as a picture
    /// that has loaded.
    ///
    /// # Panics
    ///
    /// If it stays false.
    pub async fn until(&self, what: &str, script: &str) {
        let script = format!("String(Boolean({script}))");
        let seen = tokio::time::timeout(PATIENCE, async {
            while self.ask(&script).await != "true" {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(seen.await.is_ok(), "not in time: {what}");
    }

    async fn ask(&self, script: &str) -> String {
        self.tab
            .evaluate(script)
            .await
            .ok()
            .and_then(|answer| answer.into_value().ok())
            .unwrap_or_default()
    }

    async fn find(&self, role: &str, name: &str) -> BackendNodeId {
        let found = tokio::time::timeout(PATIENCE, async {
            loop {
                let nodes = self.nodes(role, Some(name)).await;
                if let Some(id) = nodes.iter().find_map(|node| node.backend_dom_node_id) {
                    return id;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        if let Ok(id) = found.await {
            return id;
        }
        let mut there = String::new();
        for node in self.nodes(role, None).await {
            let name = node.name.and_then(|name| name.value);
            let _ = writeln!(there, "  {}", name.unwrap_or_default());
        }
        panic!(
            "no {role} \"{name}\". These are there:\n{there}What happened last:\n{}\nThe page:\n{}",
            self.ask("(window.noted ?? []).join('\\n')").await,
            self.text().await
        );
    }

    /// Clicks in the middle of something, as a mouse does.
    ///
    /// # Panics
    ///
    /// If it isn't there, stays off or has no place on the screen.
    pub async fn click(&self, role: &str, name: &str) {
        let start = Instant::now();
        // Some can't be used until a service has answered.
        while self.nodes(role, Some(name)).await.iter().any(is_off) {
            assert!(start.elapsed() < PATIENCE, "{role} \"{name}\" stays off");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let point = self.still(role, name).await;
        self.tab.click(point).await.expect("it can be clicked");
    }

    /// Clicks something that can't be used now, to see that nothing happens.
    ///
    /// # Panics
    ///
    /// If it isn't there, or can be used.
    pub async fn click_while_off(&self, role: &str, name: &str) {
        self.see(role, name).await;
        let is_off = self.nodes(role, Some(name)).await.iter().any(is_off);
        assert!(is_off, "{role} \"{name}\" can be used");
        let point = self.still(role, name).await;
        self.tab.click(point).await.expect("it can be clicked");
    }

    /// Clicks while a key is held: `Control` or `Shift`.
    ///
    /// # Panics
    ///
    /// As [`Page::click`], and for other keys.
    pub async fn click_with(&self, key: &str, role: &str, name: &str) {
        let point = self.still(role, name).await;
        for kind in [
            DispatchMouseEventType::MousePressed,
            DispatchMouseEventType::MouseReleased,
        ] {
            self.mouse(kind, point, held(key)).await;
        }
    }

    async fn mouse(&self, kind: DispatchMouseEventType, at: Point, modifiers: i64) {
        let event = DispatchMouseEventParams::builder()
            .r#type(kind)
            .x(at.x)
            .y(at.y)
            .button(MouseButton::Left)
            .buttons(1)
            .click_count(1)
            .modifiers(modifiers)
            .build()
            .expect("the event is whole");
        self.tab.execute(event).await.expect("the mouse is used");
    }

    /// Takes something with the mouse and holds it over something else, with
    /// Ctrl held or not. [`Page::let_go`] drops it there.
    ///
    /// # Panics
    ///
    /// If one of them isn't there, or the first can't be dragged.
    pub async fn carry(&self, from: (&str, &str), to: (&str, &str), ctrl: bool) -> Carried {
        let take = self.still(from.0, from.1).await;
        let to = self.middle(to.0, to.1).await;
        let intercept = SetInterceptDragsParams::new(true);
        self.tab.execute(intercept).await.expect("drags are seen");
        let started = self.tab.event_listener::<EventDragIntercepted>().await;
        let mut started = started.expect("drags are told of");
        self.mouse(DispatchMouseEventType::MousePressed, take, 0)
            .await;
        for step in [4.0, 12.0] {
            let at = Point {
                x: take.x + step,
                y: take.y + step,
            };
            self.mouse(DispatchMouseEventType::MouseMoved, at, 0).await;
        }
        let started = tokio::time::timeout(Duration::from_secs(10), started.next()).await;
        let started = started.expect("it can be dragged").expect("it is told");
        let carried = Carried {
            data: started.data.clone(),
            at: to,
            modifiers: if ctrl { held("Control") } else { 0 },
        };
        for kind in [
            DispatchDragEventType::DragEnter,
            DispatchDragEventType::DragOver,
        ] {
            self.carried(kind, &carried).await;
        }
        carried
    }

    async fn carried(&self, kind: DispatchDragEventType, what: &Carried) {
        let event = DispatchDragEventParams::builder()
            .r#type(kind)
            .x(what.at.x)
            .y(what.at.y)
            .data(what.data.clone())
            .modifiers(what.modifiers)
            .build()
            .expect("the event is whole");
        self.tab.execute(event).await.expect("it is dragged");
    }

    /// Lets go of what is held.
    ///
    /// # Panics
    ///
    /// If the browser refuses.
    pub async fn let_go(&self, what: Carried) {
        // What the page did with the last move counts for the drop.
        self.carried(DispatchDragEventType::DragOver, &what).await;
        self.carried(DispatchDragEventType::Drop, &what).await;
        self.mouse(DispatchMouseEventType::MouseReleased, what.at, 0)
            .await;
    }

    /// The middle of something that no longer moves.
    async fn still(&self, role: &str, name: &str) -> Point {
        self.ask(include_str!("events.js")).await;
        let start = Instant::now();
        let mut point = self.middle(role, name).await;
        loop {
            // A page that is still changing would move it from under the click.
            tokio::time::sleep(Duration::from_millis(50)).await;
            let now = self.middle(role, name).await;
            if now == point {
                break;
            }
            assert!(start.elapsed() < PATIENCE, "{role} \"{name}\" keeps moving");
            point = now;
        }
        point
    }

    /// The middle of something, after scrolling to it.
    async fn middle(&self, role: &str, name: &str) -> Point {
        self.while_it_is_redrawn(role, name, async |node| {
            let scroll = ScrollIntoViewIfNeededParams::builder().backend_node_id(node);
            self.tab.execute(scroll.build()).await?;
            let place = GetBoxModelParams::builder().backend_node_id(node).build();
            let place = self.tab.execute(place).await?;
            let corners = place.result.model.border.inner().clone();
            Ok(Point {
                x: f64::midpoint(corners[0], corners[4]),
                y: f64::midpoint(corners[1], corners[5]),
            })
        })
        .await
    }

    /// Moves the focus to something, as the Tab key would.
    ///
    /// # Panics
    ///
    /// If it isn't there or can't have the focus.
    pub async fn focus(&self, role: &str, name: &str) {
        self.while_it_is_redrawn(role, name, async |node| {
            let focus = FocusParams::builder().backend_node_id(node).build();
            self.tab.execute(focus).await.map(|_| ())
        })
        .await;
    }

    /// Finds something and does something with it, again if that fails: the
    /// page may have put a new one in its place in the meantime.
    async fn while_it_is_redrawn<T>(
        &self,
        role: &str,
        name: &str,
        act: impl AsyncFn(BackendNodeId) -> Result<T, CdpError>,
    ) -> T {
        let start = Instant::now();
        loop {
            let node = self.find(role, name).await;
            match act(node).await {
                Ok(done) => return done,
                Err(error) => assert!(
                    start.elapsed() < PATIENCE,
                    "{role} \"{name}\" can't be used: {error}"
                ),
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Replaces the text in a field.
    ///
    /// # Panics
    ///
    /// If there is no such field.
    pub async fn write(&self, role: &str, name: &str, text: &str) {
        self.focus(role, name).await;
        self.tab
            .evaluate("document.activeElement.select()")
            .await
            .expect("the text is selected");
        self.tab
            .execute(InsertTextParams::new(text))
            .await
            .expect("the text is written");
    }

    /// Sets a field that isn't typed into: an entry of a list, by its words, or
    /// a day as 2026-12-31.
    ///
    /// # Panics
    ///
    /// If there is no such field or entry.
    pub async fn set(&self, role: &str, name: &str, value: &str) {
        const SET: &str = "function(value) {
            if (this.options) {
                const entry = [...this.options].find((one) => one.text.trim() === value);
                if (!entry) { return false; }
                this.value = entry.value;
            } else {
                this.value = value;
            }
            for (const kind of ['input', 'change']) {
                this.dispatchEvent(new Event(kind, { bubbles: true }));
            }
            return true;
        }";
        // Choices may come from a service, a moment after the field.
        let set = tokio::time::timeout(PATIENCE, async {
            loop {
                let node = self.find(role, name).await;
                let object = ResolveNodeParams::builder().backend_node_id(node).build();
                let object = self.tab.execute(object).await.expect("it is there");
                let id = object.result.object.object_id.clone().expect("it is there");
                let call = CallFunctionOnParams::builder()
                    .function_declaration(SET)
                    .object_id(id)
                    .argument(CallArgument::builder().value(value).build())
                    .return_by_value(true)
                    .build()
                    .expect("the call is whole");
                let set = self.tab.execute(call).await.expect("it is set");
                if set.result.result.value == Some(true.into()) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(set.await.is_ok(), "\"{name}\" has no {value}");
    }

    /// Chooses a file in the file field with this ID, as the browser's own
    /// window would.
    ///
    /// # Panics
    ///
    /// If there is no such field.
    pub async fn choose(&self, id: &str, file: &Path) {
        let field = self.tab.find_element(format!("#{id}")).await;
        let choose = SetFileInputFilesParams::builder()
            .file(file.to_string_lossy())
            .backend_node_id(field.expect("the field is there").backend_node_id)
            .build();
        let choose = choose.expect("a file is named");
        self.tab.execute(choose).await.expect("the file is chosen");
    }

    /// Drags files and folders over the middle of the page, as from another
    /// program. They are not let go.
    ///
    /// # Panics
    ///
    /// If the browser refuses.
    pub async fn drag(&self, files: &[&Path]) {
        for kind in [
            DispatchDragEventType::DragEnter,
            DispatchDragEventType::DragOver,
        ] {
            self.dragged(kind, files).await;
        }
    }

    /// Drags files and folders into the page, and lets go of them.
    ///
    /// # Panics
    ///
    /// If the browser refuses.
    pub async fn drop_in(&self, files: &[&Path]) {
        self.drag(files).await;
        self.dragged(DispatchDragEventType::Drop, files).await;
    }

    async fn dragged(&self, kind: DispatchDragEventType, files: &[&Path]) {
        let files = files.iter().map(|file| file.to_string_lossy().into_owned());
        let data = DragData {
            // The browser wants a list, and an empty one is left out.
            items: vec![DragDataItem::new("text/plain", "")],
            files: Some(files.collect()),
            // Copying.
            drag_operations_mask: 1,
        };
        let event = DispatchDragEventParams::new(kind, 700.0, 400.0, data);
        self.tab.execute(event).await.expect("it is dragged");
    }

    /// Presses a key, such as `Enter`, `F2` or `Control+x`.
    ///
    /// # Panics
    ///
    /// For other keys.
    pub async fn press(&self, key: &str) {
        let (modifiers, key) = match key.split_once('+') {
            Some((with, key)) => (held(with), key),
            None => (0, key),
        };
        let letter = key.to_uppercase();
        let code_of_letter = format!("Key{letter}");
        let (key, code, number, text) = match key {
            "Delete" => ("Delete", "Delete", 46, None),
            "F2" => ("F2", "F2", 113, None),
            "a" | "c" | "v" | "x" | "z" if modifiers > 0 => {
                let number = key.as_bytes()[0].to_ascii_uppercase();
                (key, &*code_of_letter, i64::from(number), None)
            }
            "Enter" => ("Enter", "Enter", 13, Some("\r")),
            "Escape" => ("Escape", "Escape", 27, None),
            "Tab" => ("Tab", "Tab", 9, None),
            "ArrowRight" => ("ArrowRight", "ArrowRight", 39, None),
            "Home" => ("Home", "Home", 36, None),
            "Space" => (" ", "Space", 32, Some(" ")),
            other if other.len() == 1 => {
                let number = i64::from(letter.as_bytes()[0]);
                (other, code_of_letter.as_str(), number, Some(other))
            }
            other => panic!("the key {other} is not known here"),
        };
        for kind in [DispatchKeyEventType::KeyDown, DispatchKeyEventType::KeyUp] {
            let mut event = DispatchKeyEventParams::builder()
                .r#type(kind.clone())
                .key(key)
                .modifiers(modifiers)
                .code(code)
                .windows_virtual_key_code(number);
            if let (Some(text), DispatchKeyEventType::KeyDown) = (text, kind) {
                event = event.text(text);
            }
            self.tab
                .execute(event.build().expect("the event is whole"))
                .await
                .expect("the key is pressed");
        }
    }

    /// An attribute of something, or nothing if it's not set.
    ///
    /// # Panics
    ///
    /// If it isn't there.
    pub async fn attribute(&self, role: &str, name: &str, attribute: &str) -> Option<String> {
        let node = self.find(role, name).await;
        let object = ResolveNodeParams::builder().backend_node_id(node).build();
        let object = self.tab.execute(object).await.ok()?.result.object;
        let call = CallFunctionOnParams::builder()
            .function_declaration(format!(
                "function() {{ return this.getAttribute('{attribute}') }}"
            ))
            .object_id(object.object_id?)
            .return_by_value(true)
            .build()
            .expect("the call is whole");
        let answer = self.tab.execute(call).await.ok()?.result.result.value?;
        answer.as_str().map(str::to_owned)
    }

    /// Waits until something has the focus, by the name it gets from its
    /// `aria-label`, its label or its text.
    ///
    /// # Panics
    ///
    /// If something else keeps the focus.
    pub async fn focused(&self, name: &str) {
        const NAME: &str = "(() => { const e = document.activeElement; \
            return e.getAttribute('aria-label') || e.labels?.[0]?.innerText || e.innerText || '' })()";
        let right = tokio::time::timeout(PATIENCE, async {
            while self.ask(NAME).await.trim() != name {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(
            right.await.is_ok(),
            "the focus is on \"{}\", not \"{name}\"",
            self.ask(NAME).await
        );
    }

    /// A picture of the page, as PNG.
    ///
    /// # Panics
    ///
    /// If the browser is gone.
    pub async fn picture(&self) -> Vec<u8> {
        let settings = CaptureScreenshotParams::builder()
            .format(CaptureScreenshotFormat::Png)
            .build();
        self.tab.screenshot(settings).await.expect("a picture")
    }

    /// Checks what every page needs under WCAG 2.2 AA, as far as a program
    /// can: names for all controls (4.1.2), a language and a title (3.1.1,
    /// 2.4.2), one main heading (1.3.1), IDs used once, targets of at least
    /// 24 by 24 pixels (2.5.8), contrast of text (1.4.3), and no sideways
    /// scrolling at 320 pixels (1.4.10).
    ///
    /// # Panics
    ///
    /// With everything that's wrong.
    pub async fn check(&self, place: &str) {
        let mut wrong = String::new();
        for role in [
            "button",
            "link",
            "textbox",
            "searchbox",
            "checkbox",
            "switch",
            "combobox",
            "dialog",
            "radio",
            "menuitem",
            "tab",
            "image",
            "progressbar",
        ] {
            for node in self.nodes(role, None).await {
                let name = node.name.and_then(|name| name.value).unwrap_or_default();
                if name.as_str().unwrap_or_default().trim().is_empty() {
                    let _ = writeln!(wrong, "a {role} has no name");
                }
            }
        }
        wrong += &self.ask(include_str!("check.js")).await;
        for (width, height) in SIZES {
            self.resize(width, height).await;
            for line in self.ask(include_str!("fits.js")).await.lines() {
                let _ = writeln!(wrong, "in a window of {width}: {line}");
            }
        }
        self.resize(1440, 860).await;
        assert!(wrong.is_empty(), "{place}:\n{wrong}");
    }
}
