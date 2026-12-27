//! Mail's commands against the real Proton, on the test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]
#![allow(
    clippy::too_many_lines,
    reason = "a mail takes a while to arrive, so each is used for several checks"
)]

mod common;

use common::{Live, live};
use connectivity_mail::Role;
use serde_json::{Value, json};

/// A text in what a command answered.
fn text<'a>(answer: &'a Value, name: &str) -> &'a str {
    answer[name].as_str().unwrap_or_else(|| panic!("no {name}"))
}

/// The one in a list whose `name` holds these words.
fn with(answer: &Value, list: &str, name: &str, words: &str) -> Option<Value> {
    let mut all = answer[list].as_array().expect("a list").iter();
    all.find(|one| one[name].as_str().is_some_and(|text| text.contains(words)))
        .cloned()
}

/// A mail as the terminal shows it now.
async fn read(s: &Live, id: &str) -> Value {
    s.json(&["read", id]).await
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_writes_and_sends() {
    live(async |s| {
        s.says(&["set", "undo-send", "0"]).await;
        let me = &*s.own.email;
        let subject = s.named("Letter");
        s.write("plan.txt", b"the plan");
        s.write("more.txt", b"more");
        let draft = s
            .json(&[
                "write",
                "--from",
                me,
                "--to",
                me,
                "--subject",
                &subject,
                "--text",
                "Hei æøå",
                "--file",
                "plan.txt",
            ])
            .await;
        let id = text(&draft, "draft");
        assert_eq!(draft["files"][0]["name"], "plan.txt");
        assert_eq!(draft["protection"][me], "end-to-end encrypted");
        s.says(&["add-file", id, "more.txt"]).await;
        s.says(&["remove-file", id, "plan.txt"]).await;
        s.says(&["edit", id, "--text", "Changed", "--ask-receipt"])
            .await;
        let shown = s.says(&["read", id]).await;
        for part in [
            &*format!("Subject: {subject}"),
            "File:    more.txt, ",
            "\nChanged",
        ] {
            assert!(shown.contains(part), "no {part}");
        }
        // Proton says how large it is. That may include the encryption.
        let file = shown.lines().find(|line| line.starts_with("File:"));
        println!("ANSWER the size of a file of 4 bytes: {file:?}");
        // Nothing goes out without a yes.
        let asked = s.refuses(&["send", id]).await;
        assert!(asked.ends_with("Nothing was done.\n"), "{asked}");
        assert!(s.find(Role::Drafts, &subject).await.is_some());
        s.says(&["--yes", "send", id]).await;
        let mail = s.arrived(&subject).await;
        let id = s.id(&mail.id);

        // What is piped in is the text.
        let answer = format!("Re: {subject}");
        let words = [
            "--json", "--yes", "reply", &id, "--all", "--to", me, "--send",
        ];
        let output = s.output(&words, "Typed into a pipe").await;
        assert!(output.status.success());
        let arrived = s.arrived(&answer).await;
        let shown = read(s, &s.id(&arrived.id)).await;
        assert!(text(&shown, "text").contains("Typed into a pipe"));
        assert!(text(&shown, "text").contains("Changed"));
        let onward = s.named("Onward");
        let draft = s
            .json(&[
                "forward",
                &id,
                "--to",
                me,
                "--subject",
                &onward,
                "--text",
                "See this",
            ])
            .await;
        assert_eq!(draft["files"][0]["name"], "more.txt");
        let asked = s.refuses(&["discard", text(&draft, "draft")]).await;
        assert!(asked.ends_with("Nothing was done.\n"), "{asked}");
        s.says(&["--yes", "discard", text(&draft, "draft")]).await;
        assert_eq!(s.find(Role::Drafts, &onward).await, None);
        let refused = s.refuses(&["--yes", "discard", &id]).await;
        assert!(refused.contains("This mail is no draft."), "{refused}");
        assert!(
            s.is_marked(&mail.id, "ReplyAll", |mail| mail.answered)
                .await
        );
        assert_eq!(read(s, &id).await["answered"], true);
        let together = s.json(&["conversation", &id]).await;
        assert!(with(&together, "mails", "subject", &answer).is_some());

        s.says(&["set", "undo-send", "20"]).await;
        let undone = s.named("Undone");
        let sent = s
            .json(&[
                "--yes",
                "write",
                "--to",
                me,
                "--subject",
                &undone,
                "--text",
                "x",
                "--send",
            ])
            .await;
        assert_eq!(sent["undo_seconds"], 20);
        s.says(&["undo-send", text(&sent, "mail")]).await;
        assert!(s.find(Role::Drafts, &undone).await.is_some());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_sorts_and_saves() {
    live(async |s| {
        s.write("plan.txt", b"the plan");
        let subject = s.named("Sorted");
        s.json(&[
            "--yes",
            "write",
            "--to",
            &s.own.email,
            "--subject",
            &subject,
            "--text",
            "Hi",
            "--file",
            "plan.txt",
            "--send",
        ])
        .await;
        let id = s.id(&s.arrived(&subject).await.id);
        let id = &*id;
        s.says(&["read", id, "--mark"]).await;
        assert_eq!(read(s, id).await["unread"], false);
        s.says(&["mark-unread", id]).await;
        assert_eq!(read(s, id).await["unread"], true);
        s.says(&["mark-read", id]).await;
        let is_in = async |place: &str| {
            let places = read(s, id).await["in"].clone();
            places.as_array().expect("a list").contains(&json!(place))
        };
        s.says(&["star", id]).await;
        assert!(is_in("Starred").await);
        s.says(&["unstar", id]).await;
        assert!(!is_in("Starred").await);

        let (folder, label) = (s.named("Folder"), s.named("Label"));
        s.says(&["create-folder", &folder]).await;
        s.says(&["create-folder", &s.named("Inner"), "--in", &folder])
            .await;
        s.says(&["create-folder", &label, "--label"]).await;
        s.says(&["mv", id, "--to", &folder]).await;
        s.says(&["label", &label, id]).await;
        for place in [&folder, &label] {
            let there = s
                .json(&["--account", &s.account.email, "list", place])
                .await;
            assert_eq!(there["total"], 1);
        }
        s.says(&["label", &label, id, "--remove"]).await;
        let renamed = s.named("Renamed");
        s.says(&["rename-folder", &label, &renamed]).await;
        let folders = s.json(&["folders"]).await;
        let one = with(&folders, "folders", "name", &renamed).expect("is there");
        assert_eq!((&one["kind"], &one["total"]), (&json!("label"), &json!(0)));
        s.refuses(&["delete-folder", &renamed]).await;
        s.says(&["--yes", "delete-folder", &renamed]).await;

        let found = s
            .json(&[
                "list",
                "--subject",
                &s.word,
                "--with-files",
                "--oldest-first",
            ])
            .await;
        assert_eq!(
            with(&found, "mails", "id", id).expect("is found")["files"],
            1
        );
        let inbox = s.json(&["ls", "Inbox", "--words", &s.word]).await;
        assert_eq!(with(&inbox, "mails", "id", id), None);

        assert!(s.says(&["headers", id]).await.contains("Subject:"));
        for (command, more, holds) in [
            ("save-file", Some("plan.txt"), "the plan"),
            ("save-mail", None, "plan.txt"),
        ] {
            let words: Vec<&str> = [Some(command), Some(id), more, Some("--folder"), Some(".")]
                .into_iter()
                .flatten()
                .collect();
            // The second one doesn't replace the first.
            let (one, other) = (s.json(&words).await, s.json(&words).await);
            assert_ne!(one["saved_as"], other["saved_as"]);
            let saved = s.local.path().join(text(&one, "saved_as"));
            let saved = std::fs::read_to_string(saved).expect("is there");
            assert!(saved.contains(holds), "{command}");
        }

        let day = "2099-12-31 08:00";
        let asked = s.refuses(&["expire", id, "--at", day]).await;
        assert!(asked.ends_with("Nothing was done.\n"), "{asked}");
        s.says(&["expire", id]).await;
        let output = s.output(&["snooze", id, "--until", day], "").await;
        println!("ANSWER snooze: {}", String::from_utf8_lossy(&output.stderr));
        let refused = s.refuses(&["unsubscribe", id]).await;
        assert!(refused.contains("how to unsubscribe"), "{refused}");
        let output = s.output(&["send-receipt", id], "").await;
        println!(
            "ANSWER a receipt nobody asked for: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let refused = s.refuses(&["--yes", "delete", id]).await;
        assert!(refused.contains("Move it to the trash first."), "{refused}");
        s.says(&["rm", id]).await;
        assert!(is_in("Trash").await);
        s.refuses(&["delete", id]).await;
        s.says(&["--yes", "delete", id]).await;
        let gone = s.refuses(&["read", id]).await;
        assert!(gone.contains("not there any more"), "{gone}");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_manages_the_account() {
    live(async |s| {
        let me = &*s.own.email;
        assert!(s.says(&["accounts"]).await.contains(&s.account.email));
        let own = s.json(&["addresses"]).await;
        assert!(with(&own, "addresses", "address", me).is_some());
        let settings = s.json(&["settings"]).await;
        assert!(with(&settings, "settings", "id", "undo-send").is_some());
        s.json(&["newsletters"]).await;
        assert!(
            s.says(&["protection", me])
                .await
                .contains("end-to-end encrypted")
        );

        let name = s.named("Tester");
        s.says(&["change-address", me, "--name", &name]).await;
        let own = s.json(&["addresses"]).await;
        assert!(with(&own, "addresses", "name", &name).is_some());

        let somebody = format!("{}@example.org", s.word);
        s.says(&["save-contact", &somebody, "--name", &name]).await;
        let contacts = s.json(&["contacts", &s.word]).await;
        assert_eq!(contacts["contacts"][0]["address"], somebody);
        s.write("wrong.asc", b"no key");
        s.refuses(&["trust-key", &somebody, "--key-file", "wrong.asc"])
            .await;
        s.refuses(&["--yes", "trust-key", &somebody, "--key-file", "wrong.asc"])
            .await;

        let filter = s.named("Filter");
        s.says(&[
            "create-filter",
            &filter,
            "--subject",
            &s.word,
            "--read",
            "--move-to",
            "Archive",
        ])
        .await;
        let ours = async || {
            let filters = s.json(&["filters"]).await;
            with(&filters, "filters", "name", &filter)
        };
        let made = ours().await.expect("is there");
        let id = text(&made, "id");
        s.says(&["filter-off", id]).await;
        assert_eq!(ours().await.expect("is there")["on"], false);
        s.says(&["filter-on", id]).await;
        assert_eq!(ours().await.expect("is there")["on"], true);
        s.refuses(&["delete-filter", id]).await;
        s.says(&["--yes", "delete-filter", id]).await;
        assert_eq!(ours().await, None);

        s.says(&["sender", &somebody, "block"]).await;
        let rules = s.json(&["senders"]).await;
        let rule = with(&rules, "rules", "sender", &somebody).expect("is there");
        assert_eq!(rule["what"], "Blocked");
        s.says(&["delete-sender", text(&rule, "id")]).await;
        let rules = s.json(&["senders"]).await;
        assert_eq!(with(&rules, "rules", "sender", &somebody), None);
        s.refuses(&["set", "undo-send", "7"]).await;
    })
    .await;
}
