//! Drive against the real Proton, on the test account (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use accounts_client::{Accounts, App};
use app_mcp::Tools;
use common::{Live, content, live, names};
use connectivity_drive::mcp::DriveTools;
use connectivity_drive::{
    Access, Hub, IfTaken, Invite, Job, Kind, LinkSettings, Problem, Role, Status, View,
};
use serde_json::{Value, json};

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_are_named_moved_copied_and_deleted() {
    live(async |s| {
        let top = &s.folder.id;
        let made = s.files.create_folder(top, " Letters ").await;
        let letters = made.expect("makes");
        assert_eq!(
            (letters.name.as_str(), letters.kind),
            ("Letters", Kind::Folder)
        );
        let file = s.file(top, "a.txt", "hello").await;
        assert_eq!((file.size, file.changed), (Some(5), 1_761_136_496));
        assert!(file.verified && file.checksum.is_some());

        let taken = s.files.create_folder(top, "Letters").await;
        assert_eq!(
            taken,
            Err(Problem::NameTaken {
                existing: Some(letters.id.clone())
            })
        );
        s.files.rename(&file.id, "b.txt").await.expect("renames");
        let one = std::slice::from_ref(&file.id);
        let moved = s.files.move_to(one, &letters.id).await.expect("moves");
        assert_eq!(moved, [(file.id.clone(), Ok(()))]);
        let copy = s
            .files
            .copy_file(&file.id, top, "copy.txt")
            .await
            .expect("copies");
        assert_eq!(s.text(&copy.id).await, "hello");
        assert_eq!(s.names(&letters.id).await, ["b.txt"]);
        let above = s.files.above(&file.id).await.expect("asks");
        assert_eq!(above.last().map(|folder| &folder.id), Some(&letters.id));

        let two = [copy.id.clone(), file.id.clone()];
        s.files.trash(&two).await.expect("trashes");
        let trashed = names(&s.files.trashed().await.expect("lists"));
        assert!(trashed.contains(&"b.txt".to_owned()) && trashed.contains(&"copy.txt".to_owned()));
        s.files.restore(&two[..1]).await.expect("restores");
        s.files.delete_forever(&two[1..]).await.expect("deletes");
        assert_eq!(s.names(top).await, ["Letters", "copy.txt"]);
        assert!(s.names(&letters.id).await.is_empty());
        assert_eq!(s.files.item(&file.id).await, Err(Problem::Gone));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn search_finds_and_keeps_up() {
    live(async |s| {
        // Words that nothing else in the account has.
        let word = format!("w{:08x}", rand::random::<u32>());
        let deep = s
            .files
            .create_folder(&s.folder.id, "Deep")
            .await
            .expect("makes");
        let file = s.file(&deep.id, &format!("Old {word}.txt"), "x").await;
        let find = async |hub: &Hub, text: String| -> Vec<String> {
            let found = hub.view(&View::Search(text)).await.expect("searches").found;
            found.into_iter().map(|(_, item)| item.name).collect()
        };
        assert_eq!(
            find(&s.hub, format!("{word} old")).await,
            [format!("Old {word}.txt")]
        );
        // A change made here is seen, as soon as Proton tells about it.
        s.files
            .rename(&file.id, &format!("New {word}.txt"))
            .await
            .expect("renames");
        for _ in 0..20 {
            if find(&s.hub, format!("new {word}")).await.len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        assert_eq!(
            find(&s.hub, word.clone()).await,
            [format!("New {word}.txt")]
        );

        // Started again, it goes on from what it stored, which has no names.
        let folder = s.hub.folder();
        let stored = std::fs::read_to_string(folder.join(format!("index-{}.json", s.account.id)));
        assert!(!stored.expect("is there").contains(&word));
        let accounts = Accounts::connect(App::Drive).await.expect("connects");
        let again = Hub::new(accounts, folder.to_owned());
        assert_eq!(find(&again, word.clone()).await.len(), 1);
        let recent = s.files.recent().await.expect("lists");
        assert!(
            recent
                .windows(2)
                .all(|two| two[0].changed >= two[1].changed)
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_public_link_is_made_changed_and_removed() {
    live(async |s| {
        let file = s.file(&s.folder.id, "plan.txt", "plan").await;
        let settings = LinkSettings {
            role: Role::View,
            password: None,
            ends: None,
        };
        let link = s
            .files
            .set_link(&file.id, &settings)
            .await
            .expect("makes a link");
        assert!(link.url.starts_with("https://drive.proton.me/urls/"));
        assert_eq!(
            s.files.sharing(&file.id).await.expect("asks").link.as_ref(),
            Some(&link)
        );
        assert!(s.files.item(&file.id).await.expect("asks").shared);

        let ends = i64::try_from(chrono_now() + 7 * 24 * 3600).expect("a time");
        let changed = LinkSettings {
            role: Role::View,
            password: Some("a test word".to_owned()),
            ends: Some(ends),
        };
        let changed = s.files.set_link(&file.id, &changed).await.expect("changes");
        assert_eq!(changed.url, link.url, "the address stays");
        let read = s
            .files
            .sharing(&file.id)
            .await
            .expect("asks")
            .link
            .expect("a link");
        assert_eq!(
            (read.password.as_deref(), read.ends),
            (Some("a test word"), Some(ends))
        );
        let mine = names(&s.files.shared_by_me().await.expect("lists"));
        assert!(mine.contains(&"plan.txt".to_owned()));

        s.files.remove_link(&file.id).await.expect("removes");
        assert_eq!(s.files.sharing(&file.id).await.expect("asks").link, None);
        s.files.stop_sharing(&file.id).await.expect("stops");
        assert!(!s.files.item(&file.id).await.expect("asks").shared);
    })
    .await;
}

fn chrono_now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.expect("after 1970").as_secs()
}

/// Sends one email to someone who agreed to get it.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn someone_is_invited_and_removed() {
    let Ok(friend) = std::env::var("CONNECTIVITY_TEST_FRIEND") else {
        eprintln!("NOT TESTED: CONNECTIVITY_TEST_FRIEND names nobody to invite");
        return;
    };
    live(async |s| {
        let trip = s
            .files
            .create_folder(&s.folder.id, "Trip")
            .await
            .expect("makes");
        let invite = Invite {
            email: friend.clone(),
            role: Role::View,
            message: Some("This is a test of Connectivity.".to_owned()),
            names_item: false,
        };
        s.files.invite(&trip.id, &invite).await.expect("invites");
        let twice = s.files.invite(&trip.id, &invite).await;
        assert!(matches!(twice, Err(Problem::AlreadyInvited(_))));
        let person = s
            .files
            .sharing(&trip.id)
            .await
            .expect("asks")
            .people
            .remove(0);
        assert_eq!((person.role, person.access), (Role::View, Access::Invited));
        s.files
            .set_role(&trip.id, &person, Role::Edit)
            .await
            .expect("changes");
        let person = s
            .files
            .sharing(&trip.id)
            .await
            .expect("asks")
            .people
            .remove(0);
        assert_eq!(person.role, Role::Edit);
        s.files
            .remove_person(&trip.id, &person)
            .await
            .expect("removes");
        assert!(
            s.files
                .sharing(&trip.id)
                .await
                .expect("asks")
                .people
                .is_empty()
        );
        s.files.stop_sharing(&trip.id).await.expect("stops");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn what_the_account_has_can_be_read() {
    live(async |s| {
        let storage = s.files.storage().await.expect("asks");
        assert!(storage.used <= storage.total && storage.total > 0);
        s.files.computers().await.expect("lists computers");
        s.files
            .shared_with_me()
            .await
            .expect("lists what others share");
        s.files.invitations().await.expect("lists invitations");
        s.files.saved_links().await.expect("lists saved links");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_folder_goes_up_and_comes_down_again() {
    live(async |s| {
        s.write("Trip/plan.txt", b"plan");
        s.write("Trip/Pictures/a.jpg", &vec![7; 300_000]);
        let trip = s.local.path().join("Trip");
        std::fs::create_dir(trip.join("Empty")).expect("makes");
        std::os::unix::fs::symlink(&trip, trip.join("loop")).expect("links");
        let up = s.run(s.upload(trip, IfTaken::Ask)).await;
        assert_eq!((up.status.clone(), up.done), (Status::Done, 300_004));
        let there = s.files.list(&s.folder.id).await.expect("lists").remove(0);
        assert_eq!(s.names(&there.id).await, ["Empty", "Pictures", "plan.txt"]);

        let to = s.local.path().join("down");
        std::fs::create_dir(&to).expect("makes");
        let down = Job::Download {
            account: s.account.id.clone(),
            item: there,
            version: None,
            to: to.clone(),
        };
        assert_eq!(s.run(down.clone()).await.result, Some(to.join("Trip")));
        let read = std::fs::read(to.join("Trip/plan.txt"));
        assert_eq!(read.expect("is there"), b"plan");
        let picture = std::fs::read(to.join("Trip/Pictures/a.jpg")).expect("is there");
        assert!(picture.iter().all(|byte| *byte == 7) && picture.len() == 300_000);
        // Nothing is replaced, and nothing half done is left.
        assert_eq!(s.run(down).await.result, Some(to.join("Trip (2)")));
        assert_eq!(
            std::fs::read_dir(to.join("Trip")).expect("reads").count(),
            3
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_taken_name_is_the_users_choice() {
    live(async |s| {
        let new = s.write("a.txt", b"new");
        let old = s.file(&s.folder.id, "a.txt", "old").await;
        let id = s.transfers.start(s.upload(new.clone(), IfTaken::Ask));
        let asked = s.over(id).await;
        assert!(
            matches!(asked.status, Status::Failed(Problem::NameTaken { .. })),
            "{asked:?}"
        );
        s.transfers.try_again(id, Some(IfTaken::KeepBoth));
        assert_eq!(s.over(id).await.status, Status::Done);
        assert_eq!(s.names(&s.folder.id).await, ["a (2).txt", "a.txt"]);
        assert_eq!(
            s.run(s.upload(new.clone(), IfTaken::Skip)).await.status,
            Status::Done
        );
        assert_eq!(s.text(&old.id).await, "old");
        assert_eq!(
            s.run(s.upload(new, IfTaken::Replace)).await.status,
            Status::Done
        );
        assert_eq!(s.text(&old.id).await, "new");
        assert_eq!(s.files.versions(&old.id).await.expect("lists").len(), 2);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_transfer_is_paused_cancelled_and_tried_again() {
    live(async |s| {
        let big = vec![1; 9 * 1024 * 1024];
        let file = s.write("big.bin", &big);
        let id = s.transfers.start(s.upload(file, IfTaken::Ask));
        s.transfers.pause(id, true);
        tokio::time::sleep(Duration::from_secs(1)).await;
        let held = s.transfers.list().remove(0);
        assert_eq!(held.status, Status::Paused);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(s.transfers.list()[0].done, held.done, "nothing moves");
        s.transfers.cancel(id);
        assert_eq!(s.over(id).await.status, Status::Cancelled);
        assert!(
            s.names(&s.folder.id).await.is_empty(),
            "nothing half done is shown"
        );
        s.transfers.try_again(id, None);
        assert_eq!(s.over(id).await.status, Status::Done);
        let there = s.files.list(&s.folder.id).await.expect("lists").remove(0);
        let mut back = Vec::new();
        s.files
            .download(&there.id, None, &mut back)
            .await
            .expect("downloads");
        assert!(back.iter().all(|byte| *byte == 1) && back.len() == big.len());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_folder_is_copied_in_the_account() {
    live(async |s| {
        let from = s
            .files
            .create_folder(&s.folder.id, "From")
            .await
            .expect("makes");
        s.file(&from.id, "a.txt", "text").await;
        let copy = s.run(Job::Copy {
            account: s.account.id.clone(),
            item: from.clone(),
            to: s.account.id.clone(),
            folder: from.id.clone(),
            if_taken: IfTaken::Ask,
            then_trash: false,
        });
        // Into itself, which ends all the same.
        assert_eq!(copy.await.status, Status::Done);
        assert_eq!(s.names(&from.id).await, ["From", "a.txt"]);
    })
    .await;
}

/// Calls a tool as an assistant does, through the protocol.
async fn ask(tools: &DriveTools, tool: &str, arguments: Value) -> Result<Value, String> {
    let line = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments },
    });
    let answer = app_mcp::answer(tools as &dyn Tools, &line.to_string()).await;
    let answer = answer.expect("answers");
    let result = &answer["result"];
    let text = result["content"][0]["text"].as_str().expect("text");
    if result["isError"] == true {
        return Err(text.to_owned());
    }
    Ok(serde_json::from_str(text).expect("JSON"))
}

async fn does(tools: &DriveTools, tool: &str, arguments: Value) -> Value {
    let answer = ask(tools, tool, arguments).await;
    answer.unwrap_or_else(|problem| panic!("{tool}: {problem}"))
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_works_with_files() {
    live(async |s: &Live| {
        let a = &DriveTools::new(Arc::clone(&s.hub));
        let (top, inside) = (s.path(""), s.path("/Letters"));
        does(
            a,
            "create_folder",
            json!({ "folder": top, "name": "Letters" }),
        )
        .await;
        let here = s.write("a.txt", b"Dear all");
        does(a, "upload", json!({ "from": here, "folder": inside })).await;
        let read = does(
            a,
            "read_text_file",
            json!({ "item": s.path("/Letters/a.txt") }),
        )
        .await;
        assert_eq!(read["text"], "Dear all");
        let listed = does(a, "list_folder", json!({ "folder": inside })).await;
        let id = listed["items"][0]["id"].clone();
        does(a, "rename", json!({ "item": id, "name": "b.txt" })).await;
        does(a, "move", json!({ "items": [id], "folder": top })).await;
        does(a, "copy", json!({ "item": id, "folder": inside })).await;
        let link = json!({ "item": id, "role": "view" });
        let link = does(a, "set_link", link).await;
        let sharing = does(a, "get_sharing", json!({ "item": id })).await;
        assert_eq!(sharing["link"]["url"], link["url"]);
        does(a, "stop_sharing", json!({ "item": id })).await;
        let early = ask(a, "delete_forever", json!({ "items": [id] })).await;
        assert_eq!(early.expect_err("refused"), "b.txt is not in the trash.");
        does(a, "trash", json!({ "items": [id] })).await;
        does(a, "restore", json!({ "items": [id] })).await;
        does(a, "trash", json!({ "items": [id] })).await;
        does(a, "delete_forever", json!({ "items": [id] })).await;

        s.files
            .upload_version(&letters_file(s).await, content("two"))
            .await
            .expect("uploads");
        let item = s.path("/Letters/b.txt");
        let versions = does(a, "list_versions", json!({ "item": item })).await;
        let old = versions["versions"][1]["version"].clone();
        does(
            a,
            "restore_version",
            json!({ "item": item, "version": old }),
        )
        .await;
        does(a, "get_storage", json!({})).await;
    })
    .await;
}

async fn letters_file(s: &Live) -> connectivity_drive::ItemId {
    let place = s.hub.place(&s.path("/Letters/b.txt")).await;
    place.expect("is there").item.id
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_works_with_files() {
    live(async |s: &Live| {
        let run = async |arguments: Vec<String>| {
            let program = env!("CARGO_BIN_EXE_connectivity-drive");
            let output = tokio::process::Command::new(program)
                .args(&arguments)
                .current_dir(s.local.path())
                .env("XDG_DATA_HOME", s.local.path().join("data"))
                .stdin(std::process::Stdio::null())
                .output()
                .await
                .expect("runs");
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{}: {errors}", arguments[0]);
            String::from_utf8(output.stdout).expect("text")
        };
        let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        s.write("a.txt", b"hello");
        run(words(&["mkdir", &s.path("/Letters")])).await;
        run(words(&["put", "a.txt", "--to", &s.path("/Letters")])).await;
        let listed = run(words(&["ls", &s.path("/Letters")])).await;
        assert!(listed.contains("5 bytes  a.txt"), "{listed}");
        run(words(&["cp", &s.path("/Letters/a.txt"), &s.path("")])).await;
        run(words(&["rename", &s.path("/a.txt"), "b.txt"])).await;
        run(words(&["mv", &s.path("/b.txt"), &s.path("/Letters")])).await;
        run(words(&["get", &s.path("/Letters"), "--to", "."])).await;
        let got = std::fs::read_to_string(s.local.path().join("Letters/b.txt"));
        assert_eq!(got.expect("is there"), "hello");
        let url = run(words(&["link", &s.path("/Letters")])).await;
        assert!(
            run(words(&["sharing", &s.path("/Letters")]))
                .await
                .contains(url.trim())
        );
        run(words(&["unshare", &s.path("/Letters"), "--all"])).await;
        run(words(&["rm", &s.path("/Letters/b.txt")])).await;
        assert!(
            run(words(&["ls", &s.path("/Letters")]))
                .await
                .contains("a.txt")
        );
    })
    .await;
}
