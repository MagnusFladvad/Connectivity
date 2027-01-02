//! `connectivity-calendar`: the window, and the MCP server for assistants.

use std::process::ExitCode;

use connectivity_calendar::mcp::CalendarTools;
use connectivity_calendar::{Backend, ENTRY, ui};

fn main() -> ExitCode {
    app_ui::start::run(
        &ENTRY,
        env!("CARGO_PKG_VERSION"),
        || ui::program(Backend::default()),
        async || app_mcp::serve(&CalendarTools::default()).await,
    )
}
