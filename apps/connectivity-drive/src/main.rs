//! `connectivity-drive`: the window, the command line, the web page and the
//! MCP server.

mod command_line;

use std::process::ExitCode;

use clap::Parser;
use connectivity_drive::Backend;

fn main() -> ExitCode {
    // stdout belongs to the commands (and to MCP): the log goes to stderr.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("CONNECTIVITY_LOG")
                .unwrap_or_else(|_| "warn,fuser=error,connectivity_drive=info".into()),
        )
        .init();
    let arguments = command_line::Arguments::parse();
    if arguments.is_window() {
        // The window needs the main thread and brings its own runtime.
        app_ui::desktop::run(&connectivity_drive::ui::program(Backend::default()));
    }
    if let Some((under, name)) = arguments.opened() {
        return match connectivity_drive::opened::serve(under, name) {
            Ok(code) => ExitCode::from(code),
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(command_line::run(arguments)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
