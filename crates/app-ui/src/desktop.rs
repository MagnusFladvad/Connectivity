//! An app in a window.

pub mod files;

use std::time::Duration;

use dioxus_desktop::{Config, LogicalSize, WindowBuilder};

use crate::look::Look;
use crate::{Platform, Program};

/// Shows the app in a window until it's closed, then ends the process. Call it
/// on the main thread, outside any async runtime: the window brings its own.
pub fn run(program: &Program) -> ! {
    // The window's ID. The desktop finds the app's icon and name with it, so it
    // must be that of the desktop entry.
    glib::set_prgname(Some(program.id));
    // Wayland only: without it no window is tried another way.
    gtk::gdk::set_allowed_backends("wayland");
    if gtk::init().is_err() {
        eprintln!("{} needs a Wayland desktop.", program.title);
        std::process::exit(1);
    }
    let window = WindowBuilder::new()
        .with_title(program.title)
        .with_inner_size(LogicalSize::new(1200.0, 760.0))
        .with_min_inner_size(LogicalSize::new(360.0, 400.0));
    let index = format!(
        "<!DOCTYPE html><html lang=\"en\"{}><head><title>{}</title><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <style>{}</style></head><body><div id=\"main\"></div></body></html>",
        Look::read().attribute(),
        program.title,
        program.css,
    );
    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_disable_context_menu(true)
        .with_custom_index(index);
    dioxus_desktop::launch::launch_virtual_dom(program.start(Platform::Desktop), config)
}

/// How long the desktop may take to say that it has no browser. If it says
/// nothing by then, it became the browser itself.
const PATIENCE: Duration = Duration::from_secs(5);

/// Opens a page in the user's browser, and waits until it is known whether that
/// worked. False if there is no way to.
#[must_use]
pub fn open(url: &str) -> bool {
    use std::process::Stdio;
    let opened = std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match opened {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "can't open the browser");
            return false;
        }
    };
    let (ended, outcome) = std::sync::mpsc::channel();
    // It is waited for as long as it runs, so it leaves no zombie behind.
    std::thread::spawn(move || {
        let _ = ended.send(child.wait());
    });
    match outcome.recv_timeout(PATIENCE) {
        Ok(Ok(status)) if !status.success() => {
            tracing::warn!(%status, "the desktop opened no browser");
            false
        }
        _ => true,
    }
}
