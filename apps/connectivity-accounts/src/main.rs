//! `connectivity-accounts`: the window, the background service, the command
//! line, the web page and the MCP server.

mod command_line;

use std::process::ExitCode;

use clap::Parser;

#[tokio::main]
async fn main() -> ExitCode {
    // stdout belongs to the commands (and to MCP): the log goes to stderr.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("CONNECTIVITY_LOG")
                .unwrap_or_else(|_| "warn,connectivity_accounts=info".into()),
        )
        .init();
    match command_line::run(command_line::Arguments::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
