//! How every app starts: its window, or its MCP server for an assistant. There
//! are no other commands for users.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use crate::Program;
use crate::package::Entry;

/// What the program was asked for.
#[derive(Debug, PartialEq, Eq)]
enum Wanted {
    Window,
    Mcp,
    Version,
    /// The files of a package, in this folder ([`Entry::write`]).
    Files(OsString),
    Unknown,
}

impl Wanted {
    fn of(words: impl IntoIterator<Item = OsString>) -> Self {
        let words: Vec<OsString> = words.into_iter().collect();
        let first = words.first().map(|word| word.to_string_lossy());
        match (first.as_deref(), words.get(1), words.len()) {
            (None, ..) => Self::Window,
            (Some("mcp"), _, 1) => Self::Mcp,
            (Some("--version"), _, 1) => Self::Version,
            (Some("package-files"), Some(folder), 2) => Self::Files(folder.clone()),
            _ => Self::Unknown,
        }
    }
}

/// Runs an app: this is all of its `main`. `version` is the package's, `window`
/// makes the window, and `mcp` serves assistants until they hang up.
///
/// It must be on the main thread, outside any async runtime: the window needs
/// that.
pub fn run(
    entry: &Entry,
    version: &str,
    window: impl FnOnce() -> Program,
    mcp: impl AsyncFnOnce() -> io::Result<()>,
) -> ExitCode {
    // stdout belongs to MCP: the log goes to stderr.
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("CONNECTIVITY_LOG")
                .unwrap_or_else(|_| "warn".into()),
        )
        .init();
    let name = entry.program;
    let done = match Wanted::of(std::env::args_os().skip(1)) {
        Wanted::Window => crate::desktop::run(&window()),
        Wanted::Mcp => tokio::runtime::Runtime::new().and_then(|runtime| runtime.block_on(mcp())),
        Wanted::Version => {
            println!("{name} {version}");
            Ok(())
        }
        Wanted::Files(folder) => entry.write(Path::new(&folder)),
        Wanted::Unknown => {
            eprintln!(
                "{name} opens its window. Assistants start it with the word mcp, and packages \
                 with package-files and a folder."
            );
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_these_words_start_something() {
        let of = |words: &[&str]| Wanted::of(words.iter().map(OsString::from));
        assert_eq!(of(&[]), Wanted::Window);
        assert_eq!(of(&["mcp"]), Wanted::Mcp);
        assert_eq!(of(&["--version"]), Wanted::Version);
        assert_eq!(of(&["package-files", "/x"]), Wanted::Files("/x".into()));
        for wrong in [&["web"][..], &["mcp", "x"], &["package-files"], &["--help"]] {
            assert_eq!(of(wrong), Wanted::Unknown, "{wrong:?}");
        }
    }
}
