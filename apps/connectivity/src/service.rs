//! Running the background service, which every app starts when it needs it.

use std::process::ExitCode;

use tokio::signal::unix::{SignalKind, signal};

use crate::{Hub, Server, setup};

/// Runs it until nobody has used it for a while.
#[must_use]
pub fn run() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("CONNECTIVITY_LOG")
                .unwrap_or_else(|_| "warn,connectivity=info".into()),
        )
        .init();
    let done = tokio::runtime::Runtime::new()
        .map_err(Into::into)
        .and_then(|runtime| runtime.block_on(serve()));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    // Held before anything is read, so two services never share the files.
    let Some(server) = Server::bind(&accounts_client::socket_path())? else {
        tracing::info!("the service runs already");
        return Ok(());
    };
    let hub = Hub::open(setup::config())?;
    let mut ended = signal(SignalKind::terminate())?;
    tokio::select! {
        result = server.run(hub, Some(setup::IDLE)) => result?,
        _ = ended.recv() => {}
    }
    Ok(())
}
