//! `connectivity-publish`: builds the signed pacman repository that CI puts on
//! GitHub Pages (docs/packaging.md). Never shipped.
//!
//! - `connectivity-publish changed <live> <repository> <new>` prints the
//!   packages that have to be built, because something they are made from is
//!   not as published, and puts the published ones of the rest in `<new>`.
//! - `connectivity-publish site <live> <new> <out>` builds the whole site in
//!   `<out>` from what `<live>` has now and the packages in `<new>`, signed
//!   with the private key in `SIGNING_KEY`.
//! - `connectivity-publish check <live> <out>` reads the live site as a user's
//!   pacman would and checks that it is the one in `<out>`, with valid
//!   signatures.
//!
//! `<live>` is the site's address without a trailing slash. `gpg` and
//! `repo-add` do the signing and the database.

mod changes;
mod gpg;
mod live;
mod site;

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

/// How long `check` waits between looks at a site that isn't updated yet.
const RETRY_AFTER: Duration = Duration::from_secs(20);

/// A failure, in words for CI's log.
type Result<T> = std::result::Result<T, String>;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["changed", address, repository, new] => changes::find(
            &live::Live::new(address),
            Path::new(repository),
            Path::new(new),
        )
        .await
        .map(|changed| println!("{}", changed.join(" "))),
        ["site", address, new, out] => {
            let key = std::env::var("SIGNING_KEY").unwrap_or_default();
            site::build(
                &live::Live::new(address),
                Path::new(new),
                Path::new(out),
                &key,
            )
            .await
        }
        ["check", address, out] => {
            site::check(&live::Live::new(address), Path::new(out), RETRY_AFTER).await
        }
        _ => Err(
            "Usage: connectivity-publish changed <live> <repository> <new> | \
                      site <live> <new> <out> | check <live> <out>"
                .into(),
        ),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
