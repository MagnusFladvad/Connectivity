//! Files that go between the app's window and other programs: dragged out of
//! it, or cut and copied here and pasted there. What is dragged in comes with
//! the page's own `ondrop`.
//!
//! File managers of KDE ask the user whether to move or to copy when something
//! is dropped. KDE's archive program doesn't want that either, so they have a
//! way for it: they tell the program which folder it was, and it does the rest
//! ([`drops`]). Other programs get the files' places.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use dioxus::prelude::try_consume_context;
use dioxus_desktop::DesktopContext;
use dioxus_desktop::tao::platform::unix::WindowExtUnix;
use gtk::gdk::{Atom, DragAction, Keymap, ModifierType};
use gtk::prelude::*;
use gtk::{ApplicationWindow, Clipboard, SelectionData, TargetEntry, TargetFlags, TargetList};
use tokio::sync::{mpsc, oneshot};

const PLACES: &str = "text/uri-list";
const KDE_CUT: &str = "application/x-kde-cutselection";
const GNOME: &str = "x-special/gnome-copied-files";
const KDE_SERVICE: &str = "application/x-kde-ark-dndextract-service";
const KDE_PATH: &str = "application/x-kde-ark-dndextract-path";
/// How long after a drag a file manager may still say where it went.
const AFTER: Duration = Duration::from_secs(5);

/// Files in the hand of the user.
#[derive(Clone, Debug, Default)]
pub struct Dragged {
    /// Where other programs find them. None: only file managers of KDE can
    /// take them.
    pub places: Vec<PathBuf>,
    /// What the pointer says while they would be moved.
    pub moves: String,
    /// The same while they would be copied.
    pub copies: String,
}

struct Drag {
    what: Dragged,
    tell: Option<oneshot::Sender<bool>>,
    /// Whether a file manager has said where it went.
    is_taken: bool,
    /// When it was over, and whether the user wanted copies.
    over: Option<(Instant, bool)>,
}

thread_local! {
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
    static IS_CONNECTED: Cell<bool> = const { Cell::new(false) };
    static IS_FOLLOWED: Cell<bool> = const { Cell::new(false) };
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// The connection and the path at which [`drops`] is told.
static TOLD_AT: OnceLock<(String, String)> = OnceLock::new();

fn window() -> Option<ApplicationWindow> {
    let context = try_consume_context::<DesktopContext>()?;
    Some(context.window.gtk_window().clone())
}

/// Whether the user holds Ctrl, which means a copy. The page isn't told of it
/// during a drag. Always false where there is no window.
#[must_use]
pub fn is_ctrl_held() -> bool {
    window().is_some() && is_ctrl_down()
}

/// Whether Ctrl may be pressed at any time of a drag out of the window. On
/// Wayland a program hears nothing of the keyboard once the pointer is over
/// another window, so there it must be held before.
#[must_use]
pub fn hears_ctrl_outside() -> bool {
    gtk::gdk::Display::default().is_some_and(|display| display.backend().is_x11())
}

/// Whether the user lets go with Ctrl held. On Wayland a program may hear of
/// the keyboard only shortly after a drag, so it is asked for a while.
pub async fn wants_copy() -> bool {
    window().is_some() && was_ctrl_down().await
}

async fn was_ctrl_down() -> bool {
    for _ in 0..15 {
        if is_ctrl_down() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

fn is_ctrl_down() -> bool {
    let held = gtk::gdk::Display::default()
        .and_then(|display| Keymap::for_display(&display))
        .map_or(0, |keymap| keymap.modifier_state());
    held & ModifierType::CONTROL_MASK.bits() != 0
}

fn entries(kinds: &[&str]) -> Vec<TargetEntry> {
    let kinds = kinds.iter().zip(0..);
    kinds
        .map(|(kind, number)| TargetEntry::new(kind, TargetFlags::empty(), number))
        .collect()
}

fn addresses(places: &[PathBuf]) -> Vec<String> {
    let addresses = places.iter();
    addresses
        .filter_map(|place| Some(glib::filename_to_uri(place, None).ok()?.to_string()))
        .collect()
}

/// Answers a program that asks for one of the kinds.
fn give(data: &SelectionData, places: &[PathBuf], cut: bool) {
    let addresses = addresses(places);
    let text = match &*data.target().name() {
        PLACES => {
            let addresses: Vec<&str> = addresses.iter().map(|one| &**one).collect();
            data.set_uris(&addresses);
            return;
        }
        KDE_CUT => if cut { "1" } else { "0" }.to_owned(),
        GNOME => {
            let how = if cut { "cut" } else { "copy" };
            format!("{how}\n{}", addresses.join("\n"))
        }
        KDE_SERVICE => TOLD_AT.get().map(|at| at.0.clone()).unwrap_or_default(),
        KDE_PATH => TOLD_AT.get().map(|at| at.1.clone()).unwrap_or_default(),
        _ => return,
    };
    data.set(&data.target(), 8, text.as_bytes());
}

/// Lets the user drag files out of the window, from a press of the button that
/// is still held. The answer comes when it is over: whether Ctrl was held, which
/// some file managers don't heed. None if that is not
/// possible here, as in a browser.
#[must_use]
pub fn drag(what: Dragged) -> Option<oneshot::Receiver<bool>> {
    let window = window()?;
    let mut kinds = Vec::new();
    if !what.places.is_empty() {
        kinds.push(PLACES);
    }
    if TOLD_AT.get().is_some() {
        kinds.extend([KDE_SERVICE, KDE_PATH]);
    }
    if kinds.is_empty() {
        return None;
    }
    if !IS_CONNECTED.replace(true) {
        window.connect_drag_data_get(|_, _, data, _, _| {
            DRAG.with_borrow(|drag| {
                if let Some(drag) = drag {
                    give(data, &drag.what.places, false);
                }
            });
        });
        window.connect_drag_end(|_, _| {
            DRAG.with_borrow_mut(|drag| {
                if let Some(drag) = drag {
                    let copies = is_ctrl_down();
                    drag.over = Some((Instant::now(), copies));
                    if let Some(tell) = drag.tell.take() {
                        let _ = tell.send(copies);
                    }
                }
            });
        });
    }
    let label = gtk::Label::new(Some(&what.moves));
    label.set_margin(10);
    let (tell, over) = oneshot::channel();
    DRAG.set(Some(Drag {
        what,
        tell: Some(tell),
        is_taken: false,
        over: None,
    }));
    // Offered both, most file managers would copy, because the files are on
    // another disk.
    let actions = if is_ctrl_down() {
        DragAction::COPY
    } else {
        DragAction::MOVE
    };
    let started = window.drag_begin_with_coordinates(
        &TargetList::new(&entries(&kinds)),
        actions,
        1,
        gtk::current_event().as_ref(),
        -1,
        -1,
    );
    let Some(started) = started else {
        DRAG.set(None);
        return None;
    };
    label.show();
    started.drag_set_icon_widget(&label, -16, -16);
    // Ctrl may be pressed and let go on the way.
    glib::timeout_add_local(Duration::from_millis(100), move || {
        DRAG.with_borrow(|drag| match drag {
            Some(Drag {
                what, over: None, ..
            }) => {
                label.set_text(if is_ctrl_down() {
                    &what.copies
                } else {
                    &what.moves
                });
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        })
    });
    Some(over)
}

/// A file manager let go of files in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drop {
    /// The folder.
    pub folder: PathBuf,
    /// Whether the originals stay.
    pub copies: bool,
}

struct Told(mpsc::UnboundedSender<String>);

#[zbus::interface(name = "org.kde.ark.DndExtract")]
impl Told {
    #[zbus(name = "extractSelectedFilesTo")]
    fn extract_selected_files_to(&self, folder: String) {
        let _ = self.0.send(folder);
    }
}

/// Calls `dropped` whenever files that were dragged out of this window were let
/// go in a folder of a KDE file manager. Goes on for ever; ends at once where
/// there is no window.
pub async fn drops(mut dropped: impl FnMut(Drop)) {
    if window().is_none() {
        return;
    }
    let (told, mut folders) = mpsc::unbounded_channel();
    // Only who gets the files learns the path.
    let path = format!("/drop/{:032x}", rand::random::<u128>());
    let connection = zbus::connection::Builder::session()
        .serve_at(path.clone(), Told(told))
        .build()
        .await;
    let connection = match connection {
        Ok(connection) => connection,
        Err(error) => {
            tracing::warn!(%error, "file managers can't tell where files are dropped");
            return;
        }
    };
    if let Some(name) = connection.unique_name() {
        let _ = TOLD_AT.set((name.to_string(), path));
    }
    while let Some(folder) = folders.recv().await {
        // Once for each drag.
        let over = DRAG.with_borrow_mut(|drag| {
            let drag = drag.as_mut().filter(|drag| !drag.is_taken)?;
            drag.is_taken = true;
            Some(drag.over)
        });
        let Some(over) = over else {
            continue;
        };
        let copies = match over {
            Some((when, _)) if when.elapsed() > AFTER => continue,
            Some((_, true)) => true,
            Some(_) | None => was_ctrl_down().await,
        };
        dropped(Drop {
            folder: PathBuf::from(folder),
            copies,
        });
    }
}

/// Files in the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InClipboard {
    /// Where they are.
    pub places: Vec<PathBuf>,
    /// Whether they are to be moved.
    pub cut: bool,
}

struct Kept {
    what: InClipboard,
    lost: Option<oneshot::Sender<()>>,
}

fn clipboard() -> Clipboard {
    Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD)
}

/// Puts files in the clipboard. The answer comes when something else is put
/// there. None if that is not possible here.
#[must_use]
pub fn keep(what: InClipboard) -> Option<oneshot::Receiver<()>> {
    window()?;
    let given = what.clone();
    let clipboard = clipboard();
    let is_kept =
        clipboard.set_with_data(&entries(&[PLACES, KDE_CUT, GNOME]), move |_, data, _| {
            give(data, &given.places, given.cut);
        });
    let (tell, lost) = oneshot::channel();
    let first = !IS_FOLLOWED.replace(true);
    KEPT.set(is_kept.then(|| Kept {
        what,
        lost: Some(tell),
    }));
    if first {
        clipboard.connect_local("owner-change", false, |_| {
            glib::spawn_future_local(async {
                let now = read().await;
                KEPT.with_borrow_mut(|kept| {
                    if let Some(kept) = kept
                        && now.as_ref() != Some(&kept.what)
                        && let Some(lost) = kept.lost.take()
                    {
                        let _ = lost.send(());
                    }
                });
            });
            None
        });
    }
    is_kept.then_some(lost)
}

/// The files in the clipboard, of this program or another one.
pub async fn kept() -> Option<InClipboard> {
    window()?;
    read().await
}

/// Takes files that were moved out of the clipboard.
pub fn empty() {
    if window().is_some() {
        clipboard().set_text("");
    }
}

async fn read() -> Option<InClipboard> {
    let ask = async |kind: &str| {
        let (answer, answered) = oneshot::channel();
        clipboard().request_contents(&Atom::intern(kind), move |_, data| {
            let _ = answer.send(data.data());
        });
        let answer = answered.await.unwrap_or_default();
        String::from_utf8_lossy(&answer).into_owned()
    };
    understood(&ask(PLACES).await, &ask(KDE_CUT).await, &ask(GNOME).await)
}

/// What the three kinds of answers mean together.
fn understood(places: &str, kde: &str, gnome: &str) -> Option<InClipboard> {
    let of = |text: &str| -> Vec<PathBuf> {
        let lines = text.lines().map(str::trim);
        lines
            .filter(|line| line.starts_with("file:"))
            .filter_map(|line| Some(glib::filename_from_uri(line).ok()?.0))
            .collect()
    };
    let mut found = of(places);
    if found.is_empty() {
        found = of(gnome);
    }
    (!found.is_empty()).then(|| InClipboard {
        places: found,
        cut: kde.starts_with('1') || gnome.starts_with("cut"),
    })
}

/// Whether a folder that a file manager named is one on this computer.
#[must_use]
pub fn is_folder(place: &Path) -> bool {
    place.is_absolute() && place.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_in_the_clipboard_are_understood() {
        let of = |places: &[&str], cut| {
            let places = places.iter().map(PathBuf::from).collect();
            Some(InClipboard { places, cut })
        };
        let two = "file:///home/me/a%20b.txt\r\nfile:///home/me/%C3%A5\r\n";
        let places = ["/home/me/a b.txt", "/home/me/å"];
        assert_eq!(understood(two, "1", ""), of(&places, true));
        assert_eq!(understood(two, "0", ""), of(&places, false));
        assert_eq!(understood(two, "", ""), of(&places, false));
        let gnome = "cut\nfile:///a\nfile:///b";
        assert_eq!(understood("", "", gnome), of(&["/a", "/b"], true));
        assert_eq!(
            understood("file:///a\n", "", "copy\nfile:///a"),
            of(&["/a"], false)
        );
        assert_eq!(understood("https://example.org/", "", ""), None);
        assert_eq!(understood("", "", ""), None);
    }

    #[test]
    fn addresses_are_written_as_programs_read_them() {
        let written = addresses(&[PathBuf::from("/a b/å#.txt"), PathBuf::from("no/root")]);
        assert_eq!(written, ["file:///a%20b/%C3%A5%23.txt"]);
    }
}
