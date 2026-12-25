//! What a window and a browser do differently with files.

use std::fmt::Write;

use dioxus::prelude::*;

use super::{Here, Shared};
use crate::{Job, Problem};
use app_ui::web::encoded;

/// The user's folder for downloads.
fn downloads() -> std::path::PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| ".".into())
}

/// Downloads into the user's folder, from a window.
pub(super) fn download(shared: Shared, items: &[Here], version: Option<&str>) {
    let Some(ready) = shared.ready.peek().clone() else {
        return;
    };
    let to = downloads();
    if let Err(error) = std::fs::create_dir_all(&to) {
        let mut problem = shared.problem;
        problem.set(Some(format!("{}: {error}", to.display())));
        return;
    }
    for here in items {
        let _ = ready.transfers.start(Job::Download {
            account: here.account.id.clone(),
            item: here.item.clone(),
            version: version.map(ToOwned::to_owned),
            to: to.clone(),
        });
    }
    shared.say("Downloading. See Transfers for how far it is.");
}

/// The address a browser gets items from.
pub(super) fn address(items: &[Here], version: Option<&str>, show: bool) -> String {
    let mut address = "/file?".to_owned();
    for here in items {
        let _ = write!(address, "item={}&", encoded(&here.key()));
    }
    if let Some(version) = version {
        let _ = write!(address, "version={}&", encoded(version));
    }
    if show {
        address.push_str("show=1");
    }
    address
}

/// Copies a text. Says so once it worked.
pub(super) fn copy(shared: Shared, text: &str, done: &'static str) {
    // Browsers have the clipboard only over HTTPS; the second way works
    // without.
    let script = format!(
        "const text = {};
        try {{ await navigator.clipboard.writeText(text); }} catch {{
            const field = document.createElement('textarea');
            field.value = text;
            document.body.append(field);
            field.select();
            const copied = document.execCommand('copy');
            field.remove();
            if (!copied) {{ return false; }}
        }}
        return true;",
        serde_json::json!(text)
    );
    let mut problem = shared.problem;
    dioxus::core::spawn_forever(async move {
        if let Ok(serde_json::Value::Bool(true)) = document::eval(&script).await {
            shared.say(done);
        } else {
            problem.set(Some("The browser did not allow copying.".to_owned()));
        }
    });
}

/// Tells what is chosen in the page's `input`s, each time it changes: the
/// names of files, and of a folder its own name.
pub(super) fn chosen_names() -> document::Eval {
    document::eval(
        "const fields = [...document.querySelectorAll('input[type=file][data-upload]')];
        const tell = () => {
            if (!fields.some((field) => field.isConnected)) {
                window.removeEventListener('change', tell, true);
                return;
            }
            const files = fields.flatMap((field) => [...field.files]);
            const names = files.map((file) => file.webkitRelativePath.split('/')[0] || file.name);
            dioxus.send([...new Set(names)]);
        };
        window.addEventListener('change', tell, true);
        await new Promise(() => {});",
    )
}

/// Sends the files chosen in the page's `input`s to the app, one after
/// another. Returns how many there were.
pub(super) async fn send_chosen(folder: &str) -> Result<u64, Problem> {
    let script = format!(
        "let count = 0;
        for (const input of document.querySelectorAll('input[type=file][data-upload]')) {{
            for (const file of input.files) {{
                const path = encodeURIComponent(file.webkitRelativePath || file.name);
                const answer = await fetch('/receive/{folder}?path=' + path, {{ method: 'POST', body: file }});
                if (!answer.ok) {{ return file.name + ': ' + await answer.text(); }}
                count += 1;
            }}
        }}
        return count;"
    );
    match document::eval(&script).await {
        Ok(serde_json::Value::Number(count)) => Ok(count.as_u64().unwrap_or(0)),
        Ok(serde_json::Value::String(problem)) => Err(Problem::Other(problem)),
        other => Err(Problem::Other(format!(
            "The browser could not send the files. {other:?}"
        ))),
    }
}
