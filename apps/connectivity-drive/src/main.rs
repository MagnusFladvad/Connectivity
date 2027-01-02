//! `connectivity-drive`: the window, and the MCP server for assistants.

use std::path::Path;
use std::process::ExitCode;

use connectivity_drive::mcp::DriveTools;
use connectivity_drive::{Backend, ENTRY, opened, ui};

fn main() -> ExitCode {
    // Drive starts itself with this word to show a file that was opened.
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    if let [word, under, name] = &*words
        && word == "opened"
    {
        return match opened::serve(Path::new(under), &name.to_string_lossy()) {
            Ok(code) => ExitCode::from(code),
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    app_ui::start::run(
        &ENTRY,
        env!("CARGO_PKG_VERSION"),
        || ui::program(Backend::default()),
        async || app_mcp::serve(&DriveTools::default()).await,
    )
}
