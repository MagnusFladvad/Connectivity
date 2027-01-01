//! What a window and a browser do differently with files, and copying.

use app_ui::Platform;
use dioxus::prelude::*;

use super::Shared;
use app_core::files;

use crate::{Problem, words};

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

/// Gives the user a calendar's file: in their folder for downloads, or as a
/// download of the browser. Says where it is.
pub(super) async fn save(
    platform: Platform,
    calendar: &str,
    text: &str,
    unreadable: usize,
) -> Result<String, Problem> {
    let name = files::safe_name(calendar, "ics", "Calendar");
    if platform == Platform::Desktop {
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| ".".into());
        let path = files::save_new(&folder, &name, text)?;
        return Ok(words::exported(&path.display().to_string(), unreadable));
    }
    let script = format!(
        "const file = new Blob([{}], {{ type: 'text/calendar' }});
        const link = document.createElement('a');
        link.href = URL.createObjectURL(file);
        link.download = {};
        document.body.append(link);
        link.click();
        link.remove();
        setTimeout(() => URL.revokeObjectURL(link.href), 60000);
        return true;",
        serde_json::json!(text),
        serde_json::json!(name)
    );
    match document::eval(&script).await {
        Ok(_) => Ok(words::exported(&name, unreadable)),
        Err(error) => Err(Problem::other(error.to_string())),
    }
}

/// The text of the file chosen in the input with this ID, or `None` without one.
pub(super) async fn chosen_file(id: &str) -> Result<Option<String>, Problem> {
    let script = format!(
        "const file = document.getElementById({}).files[0];
        if (!file) {{ return null; }}
        if (file.size > 10000000) {{ return false; }}
        return await file.text();",
        serde_json::json!(id)
    );
    match document::eval(&script).await {
        Ok(serde_json::Value::String(text)) => Ok(Some(text)),
        Ok(serde_json::Value::Null) => Ok(None),
        Ok(serde_json::Value::Bool(false)) => {
            Err(Problem::local("it is larger than 10 MB".to_owned()))
        }
        Ok(_) => Err(Problem::other("The file can't be read.".to_owned())),
        Err(error) => Err(Problem::other(error.to_string())),
    }
}
