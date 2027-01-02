//! Drive's MCP tools against the real Proton, on the test account
//! (`docs/testing.md`). The tools for people are in `live_invites.rs`.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::sync::Arc;

use common::{Live, ask, content, does, listed, live, new_word, soon};
use connectivity_drive::Drive;
use connectivity_drive::mcp::DriveTools;
use serde_json::json;

fn tools(s: &Live) -> DriveTools {
    DriveTools::new(Drive::new(Arc::clone(&s.hub)))
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_works_with_files() {
    live(async |s| {
        let a = &tools(s);
        let (top, inside) = (s.path(""), s.path("/Letters"));
        let new = json!({ "folder": top, "name": "Letters" });
        does(a, "create_folder", new).await;
        let here = s.write("a.txt", b"Dear all");
        does(a, "upload", json!({ "from": here, "folder": inside })).await;
        let file = json!({ "item": s.path("/Letters/a.txt") });
        let read = does(a, "read_text_file", file).await;
        assert_eq!(read["text"], "Dear all");
        let found = does(a, "list_folder", json!({ "folder": inside })).await;
        assert_eq!(listed(&found), ["a.txt"]);
        let id = found["items"][0]["id"].clone();
        does(a, "rename", json!({ "item": id, "name": "b.txt" })).await;
        does(a, "move", json!({ "items": [id], "folder": top })).await;
        does(a, "copy", json!({ "item": id, "folder": inside })).await;
        let item = does(a, "get_item", json!({ "item": id })).await;
        assert_eq!((&item["name"], &item["size"]), (&json!("b.txt"), &json!(8)));
        assert_eq!(item["in"][1], json!(s.folder.name));
        let page = item["web_page"].as_str().expect("a page");
        assert!(page.starts_with("https://drive.proton.me/"));

        let one = json!({ "items": [id] });
        let early = ask(a, "delete_forever", one.clone()).await;
        assert_eq!(early.expect_err("refused"), "b.txt is not in the trash.");
        does(a, "trash", one.clone()).await;
        let trash = does(a, "list_trash", json!({})).await;
        let mut trashed = trash["items"].as_array().expect("items").iter();
        assert!(trashed.any(|item| item["id"] == id && item["deleted"].is_string()));
        does(a, "restore", one.clone()).await;
        does(a, "trash", one.clone()).await;
        let deleted = does(a, "delete_forever", one).await;
        assert_eq!(deleted["results"][0]["done"], true);
        let top = does(a, "list_folder", json!({ "folder": top })).await;
        assert_eq!(listed(&top), ["Letters"]);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_answers_names_that_are_taken() {
    live(async |s| {
        let a = &tools(s);
        let from = s.write("a.txt", b"new");
        let old = s.file(&s.folder.id, "a.txt", "old").await;
        let upload =
            |if_taken: &str| json!({ "from": from, "folder": s.path(""), "if_taken": if_taken });
        let stopped = ask(a, "upload", upload("stop")).await;
        assert!(stopped.expect_err("refused").contains("already something"));
        does(a, "upload", upload("skip")).await;
        assert_eq!(s.text(&old.id).await, "old");
        does(a, "upload", upload("keep_both")).await;
        assert_eq!(s.names(&s.folder.id).await, ["a (2).txt", "a.txt"]);
        does(a, "upload", upload("new_version")).await;
        assert_eq!(s.text(&old.id).await, "new");
        let odd = ask(a, "upload", upload("overwrite")).await;
        assert_eq!(odd.expect_err("refused"), "if_taken: no choice overwrite");

        // Its versions, and downloads of both.
        let item = s.path("/a.txt");
        let versions = does(a, "list_versions", json!({ "item": item })).await;
        let first = versions["versions"][1]["version"].clone();
        let to = s.local.path().join("down");
        std::fs::create_dir(&to).expect("makes");
        let saved = json!({ "item": item, "to": to, "version": first });
        let saved = does(a, "download", saved).await;
        assert_eq!(saved["saved_as"], json!(to.join("a.txt")));
        assert_eq!(std::fs::read(to.join("a.txt")).expect("is there"), b"old");
        let again = does(a, "download", json!({ "item": item, "to": to })).await;
        assert_eq!(again["saved_as"], json!(to.join("a (2).txt")));
        assert_eq!(
            std::fs::read(to.join("a (2).txt")).expect("is there"),
            b"new"
        );
        does(
            a,
            "restore_version",
            json!({ "item": item, "version": first }),
        )
        .await;
        assert_eq!(s.text(&old.id).await, "old");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_looks_around() {
    live(async |s| {
        let a = &tools(s);
        let accounts = does(a, "list_accounts", json!({})).await;
        assert_eq!(accounts["accounts"][0]["id"], json!(s.account.id));
        let storage = does(a, "get_storage", json!({})).await;
        assert!(storage["accounts"][0]["all_bytes"].as_u64() > Some(0));
        // Without a folder it is My files.
        let mine = does(a, "list_folder", json!({})).await;
        assert!(listed(&mine).contains(&s.folder.name.as_str()));

        let name = format!("{}.txt", new_word());
        s.file(&s.folder.id, &name, "x").await;
        for (tool, arguments) in [
            ("search_files", json!({ "words": name })),
            ("list_recent", json!({})),
        ] {
            soon(tool, async || {
                let answer = does(a, tool, arguments.clone()).await;
                listed(&answer).contains(&name.as_str())
            })
            .await;
        }
        let shared = does(a, "list_shared", json!({ "by": "others" })).await;
        assert_eq!(shared["failed_accounts"], json!([]));
        let invited = does(a, "list_invitations", json!({})).await;
        assert!(invited["invitations"].is_array());
        let account = json!({ "account": s.account.id });
        let saved = does(a, "list_saved_links", account).await;
        assert!(saved["saved_links"].is_array());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_shares_by_link() {
    live(async |s| {
        let a = &tools(s);
        let made = s.make("Trip").await;
        let trip = json!({ "item": s.path("/Trip") });
        let link = json!({ "item": s.path("/Trip"), "role": "view" });
        let link = does(a, "set_link", link).await;
        let settings = json!({
            "item": s.path("/Trip"), "role": "edit",
            "password": "a test word", "ends": last_day(),
        });
        let changed = does(a, "set_link", settings).await;
        assert_eq!(changed["url"], link["url"], "the address stays");
        assert_eq!(changed["role"], "edit");
        assert_eq!(changed["password"], "a test word");
        let sharing = does(a, "get_sharing", trip.clone()).await;
        assert_eq!(sharing["link"], changed);
        let shared = does(a, "list_shared", json!({ "by": "me" })).await;
        assert!(listed(&shared).contains(&"Trip"));
        does(a, "remove_link", trip.clone()).await;
        assert_eq!(
            does(a, "get_sharing", trip.clone()).await["link"],
            json!(null)
        );
        does(a, "stop_sharing", trip).await;
        assert!(!s.files.item(&made.id).await.expect("asks").shared);

        let wrong = json!({ "item": s.path("/Trip"), "role": "view", "ends": "soon" });
        let wrong = ask(a, "set_link", wrong).await.expect_err("refused");
        assert_eq!(wrong, "soon is not a day such as 2026-12-31.");
        let wrong = json!({ "item": s.path("/Trip"), "role": "owner" });
        ask(a, "set_link", wrong).await.expect_err("refused");
    })
    .await;
}

/// A day in a week, as Proton takes at most a few months.
fn last_day() -> String {
    let week = std::time::Duration::from_hours(7 * 24);
    let day = std::time::SystemTime::now() + week;
    let day = day
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970");
    app_ui::words::day(day.as_secs())
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_renames_a_computer() {
    live(async |s| {
        let a = &tools(s);
        let name = format!("Connectivity test {}", new_word());
        s.maker
            .with_computer(&name, async |_| {
                let account = json!({ "account": s.account.id });
                let new = format!("{name} renamed");
                let rename = json!({ "account": s.account.id, "computer": name, "name": new });
                does(a, "rename_computer", rename.clone()).await;
                let computers = does(a, "list_computers", account).await;
                let mut computers = computers["computers"].as_array().expect("a list").iter();
                let computer = computers.find(|computer| computer["name"] == json!(new));
                let folder = json!({ "folder": computer.expect("is listed")["folder"] });
                let inside = does(a, "list_folder", folder).await;
                assert!(listed(&inside).is_empty());
                let gone = ask(a, "rename_computer", rename).await;
                let gone = gone.expect_err("refused");
                assert_eq!(gone, format!("There is no computer {name}."));
            })
            .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_is_told_what_is_wrong() {
    live(async |s| {
        let a = &tools(s);
        s.file(&s.folder.id, "large.txt", &"x".repeat(1_000_001))
            .await;
        s.picture("dot.png").await;
        let wrong = async |tool, arguments| ask(a, tool, arguments).await.expect_err("refused");
        let large = json!({ "item": s.path("/large.txt") });
        let large = wrong("read_text_file", large).await;
        assert_eq!(large, "The file is larger than 1 MB. Download it.");
        let picture = json!({ "item": s.path("/dot.png") });
        let picture = wrong("read_text_file", picture).await;
        assert_eq!(picture, "It is not a text file. Download it.");
        let item = s.path("/dot.png");
        for (tool, arguments, words) in [
            (
                "get_item",
                json!({ "item": s.path("/no") }),
                "There is no no in",
            ),
            (
                "get_item",
                json!({ "item": s.path("/dot.png/a") }),
                "dot.png is not a folder.",
            ),
            (
                "get_item",
                json!({ "item": "id:nowhere" }),
                "not there any more",
            ),
            (
                "download",
                json!({ "item": item, "to": "here" }),
                "to: must be a full path",
            ),
            (
                "download",
                json!({ "item": item, "to": "/no/such" }),
                "/no/such is not a folder",
            ),
            (
                "upload",
                json!({ "from": "a", "folder": s.path("") }),
                "from: must be a full path",
            ),
            (
                "upload",
                json!({ "from": "/no/such", "folder": s.path("") }),
                "on this computer",
            ),
            (
                "remove_person",
                json!({ "item": item, "email": "a@example.org" }),
                "not shared with",
            ),
            (
                "leave_shared",
                json!({ "item": item }),
                "not there any more",
            ),
        ] {
            let said = wrong(tool, arguments).await;
            assert!(said.contains(words), "{tool}: {said}");
        }
        // One wrong item stops all of them.
        let some = json!({ "items": [item, s.path("/no")] });
        wrong("trash", some).await;
        s.files
            .upload_version(&letter(s).await, content("y"))
            .await
            .expect("still there");
    })
    .await;
}

async fn letter(s: &Live) -> connectivity_drive::ItemId {
    let place = s.hub.place(&s.path("/large.txt")).await;
    place.expect("is there").item.id
}
