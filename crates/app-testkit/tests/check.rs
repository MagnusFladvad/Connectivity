//! `Page::check` finds what it says it finds.

use std::panic::AssertUnwindSafe;

use app_testkit::{Page, Scheme};
use futures_util::FutureExt;

async fn problems(page: &str) -> String {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("page.html");
    std::fs::write(&file, page).expect("the page is written");
    let page = Page::open(&format!("file://{}", file.display()), Scheme::Light).await;
    match AssertUnwindSafe(page.check("the page"))
        .catch_unwind()
        .await
    {
        Ok(()) => String::new(),
        Err(panic) => *panic.downcast::<String>().expect("words"),
    }
}

#[tokio::test]
async fn a_good_page_passes() {
    let found = problems(
        "<!doctype html><html lang=en><title>Good</title>
        <meta name=viewport content='width=device-width'>
        <h1>Good</h1><p>Text</p><button style='padding: 8px'>Save</button>",
    )
    .await;
    assert_eq!(found, "");
}

#[tokio::test]
async fn every_kind_of_problem_is_found() {
    let found = problems(
        "<!doctype html><title></title>
        <h2 id=a>No main heading</h2><p id=a style='color: #aaa'>Pale</p>
        <button style='width: 60px; height: 60px'></button>
        <button style='width: 12px; height: 12px; padding: 0'>x</button>
        <input aria-label=Search placeholder=Search style='height: 40px'>
        <style>::placeholder { color: #ccc }</style>
        <div style='width: 700px'>Wide</div>
        <div style='width: 200px; overflow-x: auto'><p style='width: 300px'>Hidden</p></div>
        <p style='width: 1em; overflow-wrap: anywhere'>Narrow column</p>",
    )
    .await;
    for problem in [
        "a button has no name",
        "the page has no language",
        "the page has no title",
        "there are 0 main headings",
        "this ID is used twice: <p",
        "12 by 12 is too small",
        "contrast 2.32: <p",
        "contrast 1.61: <input",
        "in a window of 320: the page is",
        "100 pixels are beyond the side: <div",
        "13 letters are on",
    ] {
        assert!(found.contains(problem), "\"{problem}\" is not in:\n{found}");
    }
}
