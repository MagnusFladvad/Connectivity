//! What browsers do with files, and the clipboard.

use std::fmt::Write;

use app_ui::Platform;
use dioxus::prelude::*;

use super::{Here, Shared};
use crate::Problem;
use crate::web::encoded;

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

/// Shows where files can be dropped while some are dragged over the page, and
/// tells the names of those that were. They wait in the page until they are
/// sent. A folder is there with everything in it.
///
/// Items of the page itself are in `driveHeld` while they are dragged. They can
/// be let go only over a folder or an account.
///
/// A window only knows while it is dragged over that there are addresses, as
/// of files. In a browser those may be links, so they don't count there.
pub(super) fn dropped_names(platform: Platform) -> document::Eval {
    let kind = match platform {
        Platform::Desktop => "text/uri-list",
        Platform::Web => "Files",
    };
    let script = format!(
        "const kinds = ['Files', '{kind}'];
        const isWeb = {};",
        platform == Platform::Web
    ) + "
        window.driveDropped = [];
        const root = document.documentElement;
        const isFiles = (event) => [...(event.dataTransfer?.types ?? [])].some((type) => kinds.includes(type));
        const canDrop = () => !document.querySelector('.dialog') || !!document.querySelector('[data-upload]');
        const over = (event) => {
            const to = document.querySelector('.dialog') ? null : event.target.closest?.('[data-into]');
            return to && !window.driveHeld?.keys.includes(to.dataset.into) ? to : null;
        };
        let shown = [null, null];
        let ctrl = null;
        const isCopy = (event) => ctrl ?? (event.ctrlKey || event.metaKey);
        const show = (event, to) => {
            shown = [event, to];
            if (!event) { ctrl = null; }
            document.querySelectorAll('.to').forEach((one) => { if (one !== to) { one.classList.remove('to'); } });
            root.toggleAttribute('data-dropping', !!event);
            root.toggleAttribute('data-dropping-on', !!to);
            if (!event) { return; }
            to?.classList.add('to');
            const held = window.driveHeld;
            const copies = isCopy(event);
            const verb = !held && isWeb ? 'upload' : copies ? 'copy' : 'move';
            const place = to?.dataset.intoName ?? document.querySelector('.drop-zone').dataset.place;
            const box = document.querySelector('.drop-here');
            box.querySelector('strong').textContent =
                `Drop to ${verb}${held ? ' ' + held.what : ''}${place ? ' to ' + place : ''}`;
            box.querySelector('small').textContent =
                verb === 'upload' ? '' : copies ? 'Let go of Ctrl to move instead' : 'Hold Ctrl to copy instead';
        };
        // A window learns only from the app whether Ctrl is held. Tells whether
        // the drag goes on.
        window.driveCtrl = (held) => {
            const [event, to] = shown;
            if (event && ctrl !== held) { ctrl = held; show(event, to); }
            return !!event;
        };
        const read = async (entry, under) => {
            const path = under + entry.name;
            if (entry.isFile) {
                const file = await new Promise((done, fail) => entry.file(done, fail));
                return [{ path, file }];
            }
            const reader = entry.createReader();
            const found = [];
            for (;;) {
                const some = await new Promise((done, fail) => reader.readEntries(done, fail));
                if (!some.length) { return found; }
                for (const one of some) { found.push(...await read(one, path + '/')); }
            }
        };
        // Firefox drags only what has data. The app tells more, a moment later.
        window.addEventListener('dragstart', (event) => {
            const row = event.target.closest?.('[data-key]');
            if (event.defaultPrevented || !row) { return; }
            event.dataTransfer.setData('text/plain', '');
            event.dataTransfer.effectAllowed = 'copyMove';
            window.driveHeld = { keys: [row.dataset.key], what: 'it' };
        });
        window.addEventListener('dragend', () => { window.driveHeld = null; show(null); });
        // The engine of the window tells of `dragover` only after a second move in
        // the same place. What is let go before that would be opened instead of
        // the page, if `dragenter` didn't take it.
        let last = null;
        const taken = (event) => {
            last = event.target;
            const to = over(event);
            if (window.driveHeld) {
                if (to) { event.preventDefault(); }
                show(to && event, to);
            } else if (isFiles(event)) {
                event.preventDefault();
                show(canDrop() && event, to);
            } else { return; }
            const copies = isCopy(event) || (isWeb && !window.driveHeld);
            event.dataTransfer.dropEffect = !canDrop() ? 'none' : copies ? 'copy' : 'move';
        };
        window.addEventListener('dragenter', taken);
        window.addEventListener('dragover', taken);
        // It comes after the next one is entered.
        window.addEventListener('dragleave', (event) => {
            if (event.target === last) { show(null); }
        });
        window.addEventListener('drop', async (event) => {
            const into = over(event)?.dataset.into ?? null;
            show(null);
            if (window.driveHeld || !isFiles(event)) { return; }
            event.preventDefault();
            const entries = [...event.dataTransfer.items].map((item) => item.webkitGetAsEntry?.()).filter(Boolean);
            if (!canDrop()) { return; }
            if (!document.querySelector('.dialog')) { window.driveDropped = []; }
            try {
                for (const entry of entries) { window.driveDropped.push(...await read(entry, '')); }
            } catch { /* One that can't be read is left out. */ }
            dioxus.send([entries.map((entry) => entry.name), into]);
        });
        await new Promise(() => {});";
    document::eval(&script)
}

/// Tells what is chosen in the page's `input`s, each time it changes, and what
/// was dropped: the names of files, and of a folder its own name.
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
            const dropped = window.driveDropped.map((one) => one.path.split('/')[0]);
            dioxus.send([...new Set([...names, ...dropped])]);
        };
        window.addEventListener('change', tell, true);
        await new Promise(() => {});",
    )
}

/// Sends the files that were chosen or dropped to the app, one after another.
/// Returns how many there were.
pub(super) async fn send_chosen(folder: &str) -> Result<u64, Problem> {
    let script = format!(
        "const fields = [...document.querySelectorAll('input[type=file][data-upload]')];
        const files = fields.flatMap((field) => [...field.files])
            .map((file) => ({{ path: file.webkitRelativePath || file.name, file }}));
        const dropped = window.driveDropped;
        for (const {{ path, file }} of [...files, ...dropped]) {{
            const answer = await fetch('/receive/{folder}?path=' + encodeURIComponent(path), {{ method: 'POST', body: file }});
            if (!answer.ok) {{ return file.name + ': ' + await answer.text(); }}
        }}
        if (window.driveDropped === dropped) {{ window.driveDropped = []; }}
        return files.length + dropped.length;"
    );
    match document::eval(&script).await {
        Ok(serde_json::Value::Number(count)) => Ok(count.as_u64().unwrap_or(0)),
        Ok(serde_json::Value::String(problem)) => Err(Problem::Other(problem)),
        other => Err(Problem::Other(format!(
            "The browser could not send the files. {other:?}"
        ))),
    }
}
