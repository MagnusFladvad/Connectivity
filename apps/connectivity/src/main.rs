//! `connectivity`: the window, the MCP server for assistants, and the service
//! that holds the sign-ins.

use std::process::ExitCode;

use connectivity::mcp::AccountTools;
use connectivity::{Backend, ENTRY, service, ui};

fn main() -> ExitCode {
    // The apps start it themselves (accounts-client).
    if std::env::args_os()
        .nth(1)
        .is_some_and(|word| word == "service")
    {
        return service::run();
    }
    app_ui::start::run(
        &ENTRY,
        env!("CARGO_PKG_VERSION"),
        || ui::program(Backend::default()),
        async || app_mcp::serve(&AccountTools).await,
    )
}
