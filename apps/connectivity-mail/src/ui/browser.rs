//! What the page itself does: things that only a browser or the window's own
//! web view can.

use std::path::PathBuf;

use dioxus::prelude::*;

use super::Shared;
use crate::{Backend, Problem};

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
    dioxus::core::spawn_forever(async move {
        if let Ok(serde_json::Value::Bool(true)) = document::eval(&script).await {
            shared.say(done);
        } else {
            shared.fail("The browser did not allow copying.");
        }
    });
}

/// Prints the page. The style sheet leaves only the mail.
pub(super) fn print() {
    let _ = document::eval("window.print();");
}

/// Sends the files chosen in the page's `input`s to the app, into a folder of
/// their own. Returns the folder's name and the files.
pub(super) async fn receive(backend: &Backend) -> Result<(String, Vec<PathBuf>), Problem> {
    let name = backend.receive()?;
    let taken = async {
        send_chosen(&name).await?;
        let folder = backend.received(&name).ok_or(Problem::Gone)?;
        let mut paths = Vec::new();
        for entry in std::fs::read_dir(folder.path())? {
            paths.push(entry?.path());
        }
        Ok(paths)
    };
    match taken.await {
        Ok(paths) => Ok((name, paths)),
        Err(problem) => {
            backend.forget(&name);
            Err(problem)
        }
    }
}

async fn send_chosen(folder: &str) -> Result<(), Problem> {
    let script = format!(
        "for (const input of document.querySelectorAll('input[type=file][data-upload]')) {{
            for (const file of input.files) {{
                const path = encodeURIComponent(file.name);
                const answer = await fetch('/receive/{folder}?path=' + path, {{ method: 'POST', body: file }});
                if (!answer.ok) {{ return file.name + ': ' + await answer.text(); }}
            }}
        }}
        return true;"
    );
    match document::eval(&script).await {
        Ok(serde_json::Value::Bool(true)) => Ok(()),
        Ok(serde_json::Value::String(problem)) => Err(Problem::Other(problem)),
        other => Err(Problem::Other(format!(
            "The browser could not send the files. {other:?}"
        ))),
    }
}

/// Hands the links in the element with this ID to `opened` instead of opening
/// them.
pub(super) async fn catch_links(id: &str, mut opened: impl FnMut(String)) {
    let script = format!(
        "const place = document.getElementById({});
        place?.addEventListener('click', (event) => {{
            const link = event.target.closest?.('a[href]');
            if (link) {{
                event.preventDefault();
                event.stopPropagation();
                dioxus.send(link.href);
            }}
        }}, true);
        await new Promise(() => {{}});",
        serde_json::json!(id)
    );
    let mut page = document::eval(&script);
    while let Ok(address) = page.recv::<String>().await {
        opened(address);
    }
}

/// The ID of the place to write in.
pub(super) const EDITOR: &str = "mail-text";

/// Tells `changed` the HTML in the editor after every change, a moment later,
/// and at once when the user leaves it. Also remembers what is selected, so
/// that the buttons work on it.
pub(super) async fn follow_editor(mut changed: impl FnMut(String)) {
    let script = format!(
        "const editor = document.getElementById('{EDITOR}');
        if (!editor) {{ return; }}
        document.execCommand('styleWithCSS', false, true);
        let timer;
        const tell = () => {{ clearTimeout(timer); timer = undefined; dioxus.send(editor.innerHTML); }};
        editor.addEventListener('input', () => {{ clearTimeout(timer); timer = setTimeout(tell, 400); }});
        editor.addEventListener('blur', () => {{ if (timer !== undefined) {{ tell(); }} }});
        document.addEventListener('selectionchange', () => {{
            const chosen = document.getSelection();
            if (chosen.rangeCount && editor.contains(chosen.anchorNode)) {{
                editor.chosen = chosen.getRangeAt(0).cloneRange();
            }}
        }});
        await new Promise(() => {{}});"
    );
    let mut page = document::eval(&script);
    while let Ok(html) = page.recv::<String>().await {
        changed(html);
    }
}

/// What the editor holds now.
pub(super) async fn editor_content() -> Option<String> {
    let script = format!("return document.getElementById('{EDITOR}')?.innerHTML ?? null;");
    let content = document::eval(&script).await.ok()?;
    content.as_str().map(ToOwned::to_owned)
}

/// Does something with what is selected in the editor, such as `bold`.
pub(super) fn format(command: &str, value: Option<&str>) {
    let script = format!(
        "const editor = document.getElementById('{EDITOR}');
        if (editor) {{
            editor.focus();
            if (editor.chosen) {{
                const now = document.getSelection();
                now.removeAllRanges();
                now.addRange(editor.chosen);
            }}
            document.execCommand({}, false, {});
            editor.dispatchEvent(new Event('input'));
        }}",
        serde_json::json!(command),
        serde_json::json!(value)
    );
    let _ = document::eval(&script);
}

/// Makes what is selected in the editor a link, or writes the address if
/// nothing is.
pub(super) fn link(address: &str) {
    let html = crate::html::from_text(address);
    let script = format!(
        "const editor = document.getElementById('{EDITOR}');
        if (editor) {{
            editor.focus();
            if (editor.chosen) {{
                const now = document.getSelection();
                now.removeAllRanges();
                now.addRange(editor.chosen);
            }}
            if (document.getSelection().isCollapsed) {{
                document.execCommand('insertHTML', false, {});
            }} else {{
                document.execCommand('createLink', false, {});
            }}
            editor.dispatchEvent(new Event('input'));
        }}",
        serde_json::json!(format!("<a href=\"{html}\">{html}</a>")),
        serde_json::json!(address)
    );
    let _ = document::eval(&script);
}
