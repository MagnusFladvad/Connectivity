//! Letting files go in a page.

use app_testkit::Page;

/// Lets [`Page::drop_in`] work on this page from now on. What it drags can only
/// be copied, and the browser lets nobody drop that on a page that says it
/// moves. So the browser is told "copy" whenever the page says "move".
pub async fn take_drops(page: &Page) {
    let copies = "(() => {
        const was = Object.getOwnPropertyDescriptor(DataTransfer.prototype, 'dropEffect');
        Object.defineProperty(DataTransfer.prototype, 'dropEffect', {
            ...was,
            set(effect) { was.set.call(this, effect === 'move' ? 'copy' : effect); },
        });
        return true;
    })()";
    page.until("files can be let go", copies).await;
}
