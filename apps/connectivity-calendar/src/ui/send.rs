//! Files that go in and out, and copying.

use dioxus::prelude::*;

use app_core::files;

use super::Shared;
use crate::{Problem, words};

/// Copies a text. Says so once it worked.
pub(super) fn copy(shared: Shared, text: &str, done: &'static str) {
    // The page may be refused the clipboard; the second way works without.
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
            problem.set(Some("It can't be copied here.".to_owned()));
        }
    });
}

/// Saves a calendar's file in the user's folder for downloads. Says where it is.
pub(super) fn save(calendar: &str, text: &str, unreadable: usize) -> Result<String, Problem> {
    let name = files::safe_name(calendar, "ics", "Calendar");
    let folder = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| ".".into());
    let path = files::save_new(&folder, &name, text)?;
    Ok(words::exported(&path.display().to_string(), unreadable))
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
