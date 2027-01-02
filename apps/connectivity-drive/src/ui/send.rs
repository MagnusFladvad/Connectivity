//! The clipboard, and what the page shows while something is dragged over it.

use dioxus::prelude::*;

use super::Shared;

/// Copies a text. Says so once it worked.
pub(super) fn copy(shared: Shared, text: &str, done: &'static str) {
    // Not every engine lets the page use the clipboard; the second way is older.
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
            problem.set(Some("The link could not be copied.".to_owned()));
        }
    });
}

/// Shows where files can be dropped while some are dragged over the page. The
/// window gets the files themselves.
///
/// Items of the page itself are in `driveHeld` while they are dragged. They can
/// be let go only over a folder or an account.
pub(super) fn show_drags() {
    document::eval(
        "// A window only knows while it is dragged over that there are addresses, as
        // of files.
        const kinds = ['Files', 'text/uri-list'];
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
            const verb = copies ? 'copy' : 'move';
            const place = to?.dataset.intoName ?? document.querySelector('.drop-zone').dataset.place;
            const box = document.querySelector('.drop-here');
            box.querySelector('strong').textContent =
                `Drop to ${verb}${held ? ' ' + held.what : ''}${place ? ' to ' + place : ''}`;
            box.querySelector('small').textContent =
                copies ? 'Let go of Ctrl to move instead' : 'Hold Ctrl to copy instead';
        };
        // A window learns only from the app whether Ctrl is held. Tells whether
        // the drag goes on.
        window.driveCtrl = (held) => {
            const [event, to] = shown;
            if (event && ctrl !== held) { ctrl = held; show(event, to); }
            return !!event;
        };
        // What has no data isn't dragged by every engine. The app tells more, a
        // moment later.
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
            event.dataTransfer.dropEffect = !canDrop() ? 'none' : isCopy(event) ? 'copy' : 'move';
        };
        window.addEventListener('dragenter', taken);
        window.addEventListener('dragover', taken);
        // It comes after the next one is entered.
        window.addEventListener('dragleave', (event) => {
            if (event.target === last) { show(null); }
        });
        window.addEventListener('drop', (event) => {
            show(null);
            if (!window.driveHeld && isFiles(event)) { event.preventDefault(); }
        });
        await new Promise(() => {});",
    );
}
