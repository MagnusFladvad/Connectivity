//! An app in a window.

pub mod files;

use dioxus_desktop::{Config, LogicalSize, WindowBuilder};

use crate::look::Look;
use crate::{Platform, Program, theme};

/// Shows the app in a window until it's closed, then ends the process. Call it
/// on the main thread, outside any async runtime: the window brings its own.
pub fn run(program: &Program) -> ! {
    // The window's ID on Wayland, and its class on X11. The desktop finds the
    // app's icon and name with it, so it must be that of the desktop entry.
    glib::set_prgname(Some(program.id));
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
        theme::CSS,
    );
    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_disable_context_menu(true)
        .with_custom_index(index);
    dioxus_desktop::launch::launch_virtual_dom(program.start(Platform::Desktop), config)
}

/// Opens a page in the user's browser. False if there is no way to.
#[must_use]
pub fn open(url: &str) -> bool {
    use std::process::Stdio;
    let opened = std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match opened {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(error) => {
            tracing::warn!(%error, "can't open the browser");
            false
        }
    }
}
