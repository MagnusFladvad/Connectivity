//! The tools an assistant uses.

mod common;

use std::sync::Arc;

use app_mcp::Tools;
use common::{FRIEND, Setup};
use connectivity_drive::mcp::DriveTools;
use serde_json::{Value, json};

struct Assistant(DriveTools);

impl Assistant {
    fn new(setup: &Setup) -> Self {
        Self(DriveTools::new(Arc::clone(&setup.hub)))
    }

    /// Calls a tool as an assistant does, through the protocol.
    async fn ask(&self, tool: &str, arguments: Value) -> Result<Value, String> {
        let line = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": tool, "arguments": arguments },
        });
        let answer = app_mcp::answer(&self.0, &line.to_string())
            .await
            .expect("answers");
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().expect("text");
        if result["isError"] == true {
            return Err(text.to_owned());
        }
        Ok(serde_json::from_str(text).expect("JSON"))
    }

    async fn does(&self, tool: &str, arguments: Value) -> Value {
        match self.ask(tool, arguments).await {
            Ok(value) => value,
            Err(problem) => panic!("{tool}: {problem}"),
        }
    }
}

fn names(answer: &Value) -> Vec<&str> {
    let items = answer["items"].as_array().expect("items");
    items
        .iter()
        .map(|item| item["name"].as_str().expect("a name"))
        .collect()
}

#[tokio::test]
async fn an_assistant_works_with_files() {
    let s = Setup::new().await;
    let a = Assistant::new(&s);
    let made = a
        .does("create_folder", json!({ "folder": "/", "name": "Letters" }))
        .await;
    let here = s.folder.path().join("a.txt");
    std::fs::write(&here, "Dear all").expect("writes");
    let upload = json!({ "from": here, "folder": "/Letters" });
    a.does("upload", upload.clone()).await;
    let taken = a.ask("upload", upload).await.expect_err("is taken");
    assert!(
        taken.contains("already something with that name"),
        "{taken}"
    );
    let kept = json!({ "from": here, "folder": made["id"], "if_taken": "keep_both" });
    a.does("upload", kept).await;
    let listed = a.does("list_folder", json!({ "folder": "/Letters" })).await;
    assert_eq!(names(&listed), ["a (2).txt", "a.txt"]);

    let second = listed["items"][0]["id"].clone();
    assert!(second.as_str().expect("text").starts_with("id:"));
    let read = a.does("read_text_file", json!({ "item": second })).await;
    assert_eq!(read["text"], "Dear all");
    a.does("rename", json!({ "item": second, "name": "b.txt" }))
        .await;
    let moved = a
        .does("move", json!({ "items": [second], "folder": "/" }))
        .await;
    assert_eq!(moved["results"][0]["done"], true);
    let found = a.does("search_files", json!({ "words": "b.txt" })).await;
    assert_eq!(names(&found), ["b.txt"]);
    let one = a
        .does("get_item", json!({ "item": "/Letters/a.txt" }))
        .await;
    assert_eq!(
        one["in"].as_array().expect("folders").last(),
        Some(&json!("Letters"))
    );

    a.does("copy", json!({ "item": "/b.txt", "folder": "/Letters" }))
        .await;
    let place = s.folder.path().join("down");
    std::fs::create_dir(&place).expect("makes");
    let saved = a
        .does("download", json!({ "item": "/Letters", "to": place }))
        .await;
    assert_eq!(saved["saved_as"], json!(place.join("Letters")));
    let relative = a
        .ask("download", json!({ "item": "/b.txt", "to": "here" }))
        .await;
    assert_eq!(relative.expect_err("refused"), "to: must be a full path");

    // Deleting for good works only from the trash.
    let not_there = a.ask("delete_forever", json!({ "items": [second] })).await;
    assert_eq!(
        not_there.expect_err("refused"),
        "b.txt is not in the trash."
    );
    a.does("trash", json!({ "items": ["/b.txt", "/Letters/a.txt"] }))
        .await;
    assert_eq!(names(&a.does("list_trash", json!({})).await).len(), 2);
    a.does("delete_forever", json!({ "items": [second] })).await;
    a.does("restore", json!({ "items": ["a.txt"] })).await;
    assert!(names(&a.does("list_trash", json!({})).await).is_empty());
    let listed = a.does("list_folder", json!({ "folder": "/Letters" })).await;
    assert_eq!(names(&listed), ["a.txt", "b.txt"]);
}

#[tokio::test]
async fn an_assistant_reads_versions_and_refuses_what_is_not_text() {
    let s = Setup::new().await;
    let a = Assistant::new(&s);
    let file = s.file(&s.files.top(), "a.txt", "one").await;
    s.files
        .upload_version(&file.id, common::content("two"))
        .await
        .expect("uploads");
    let versions = a.does("list_versions", json!({ "item": "/a.txt" })).await;
    let old = versions["versions"][1]["version"].clone();
    a.does(
        "restore_version",
        json!({ "item": "/a.txt", "version": old }),
    )
    .await;
    assert_eq!(
        a.does("read_text_file", json!({ "item": "/a.txt" })).await["text"],
        "one"
    );

    let bytes = s.folder.path().join("a.bin");
    std::fs::write(&bytes, [0xff, 0xfe, 0]).expect("writes");
    a.does("upload", json!({ "from": bytes, "folder": "/" }))
        .await;
    let refused = a.ask("read_text_file", json!({ "item": "/a.bin" })).await;
    assert!(refused.expect_err("refused").contains("not a text file"));
    std::fs::write(&bytes, vec![b'x'; 1_000_001]).expect("writes");
    a.does(
        "upload",
        json!({ "from": bytes, "folder": "/", "if_taken": "new_version" }),
    )
    .await;
    let refused = a.ask("read_text_file", json!({ "item": "/a.bin" })).await;
    assert!(refused.expect_err("refused").contains("larger than 1 MB"));
}

#[tokio::test]
async fn an_assistant_shares() {
    let s = Setup::new().await;
    let friend = s.friend();
    let a = Assistant::new(&s);
    s.files
        .create_folder(&s.files.top(), "Trip")
        .await
        .expect("makes");
    let someone = json!({ "item": "/Trip", "email": FRIEND, "role": "view" });
    a.does("invite", someone).await;
    let to_edit = json!({ "item": "/Trip", "email": FRIEND, "role": "edit" });
    a.does("set_role", to_edit).await;
    a.does("invite_again", json!({ "item": "/Trip", "email": FRIEND }))
        .await;
    let link =
        json!({ "item": "/Trip", "role": "view", "password": "a word", "ends": "2027-01-31" });
    let link = a.does("set_link", link).await;
    assert!(
        link["url"]
            .as_str()
            .expect("an address")
            .starts_with("https://drive.proton.me/urls/")
    );
    let sharing = a.does("get_sharing", json!({ "item": "/Trip" })).await;
    assert_eq!(sharing["people"][0]["role"], "edit");
    assert_eq!(sharing["link"]["password"], "a word");
    assert_eq!(
        names(&a.does("list_shared", json!({ "by": "me" })).await),
        ["Trip"]
    );
    a.does("remove_link", json!({ "item": "/Trip" })).await;
    a.does("remove_person", json!({ "item": "/Trip", "email": FRIEND }))
        .await;
    let gone = a
        .ask("remove_person", json!({ "item": "/Trip", "email": FRIEND }))
        .await;
    assert_eq!(
        gone.expect_err("refused"),
        format!("It is not shared with {FRIEND}.")
    );

    let _cabin = friend.invite(&s.fake, &s.keys().await, "Cabin", drive_testkit::VIEW);
    let invitations = a.does("list_invitations", json!({})).await;
    let one = &invitations["invitations"][0];
    assert_eq!(
        (&one["name"], &one["sender_verified"]),
        (&json!("Cabin"), &json!(true))
    );
    let answer =
        json!({ "account": one["account"], "invitation": one["invitation"], "accept": true });
    a.does("answer_invitation", answer).await;
    let shared = a.does("list_shared", json!({ "by": "others" })).await;
    assert_eq!(names(&shared), ["Cabin"]);
    a.does("leave_shared", json!({ "item": shared["items"][0]["id"] }))
        .await;
}

#[tokio::test]
async fn an_assistant_sees_accounts_computers_and_storage() {
    let s = Setup::new().await;
    let a = Assistant::new(&s);
    let _root = proton_testkit::add_computer(&s.fake, &s.keys().await, "laptop");
    let accounts = a.does("list_accounts", json!({})).await;
    let account = &accounts["accounts"][0];
    assert_eq!(
        (&account["usable"], &account["default"]),
        (&json!(true), &json!(true))
    );
    let of = |name: &str| json!({ "account": account["id"], "computer": "laptop", "name": name });
    a.does("rename_computer", of("desk")).await;
    let computers = a
        .does("list_computers", json!({ "account": account["address"] }))
        .await;
    assert_eq!(computers["computers"][0]["name"], "desk");
    a.does(
        "list_folder",
        json!({ "folder": computers["computers"][0]["folder"] }),
    )
    .await;
    assert!(a.does("get_storage", json!({})).await["accounts"][0]["all_bytes"].is_u64());
    let links = a
        .does("list_saved_links", json!({ "account": account["id"] }))
        .await;
    assert_eq!(links["saved_links"], json!([]));

    // Paths that lead nowhere say where they ended.
    for (path, problem) in [
        ("/nowhere/a.txt", "There is no nowhere in"),
        ("Nobody:/a.txt", "There is no account Nobody."),
        ("id:broken", "It is not there any more."),
    ] {
        let refused = a
            .ask("get_item", json!({ "item": path }))
            .await
            .expect_err("refused");
        assert!(refused.contains(problem), "{refused}");
    }
    a.does("list_recent", json!({})).await;
}

/// What can't be taken back is marked, so that assistants ask first.
#[test]
fn every_tool_says_what_it_does() {
    let tools = DriveTools::default().list();
    let mut names: Vec<String> = tools.iter().map(|tool| format!("{tool:?}")).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!((names.len(), all), (34, 34));
    for name in ["delete_forever", "invite", "set_link", "stop_sharing"] {
        let tool = names
            .iter()
            .find(|tool| tool.contains(&format!("name: \"{name}\"")));
        assert!(tool.expect("is there").contains("kind: Destroys"), "{name}");
    }
}
