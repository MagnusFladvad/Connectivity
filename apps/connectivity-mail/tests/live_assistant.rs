//! Mail's tools as an assistant uses them, against the real Proton on the test
//! account (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]
#![allow(
    clippy::too_many_lines,
    reason = "a mail takes a while to arrive, so each is used for several checks"
)]

mod common;

use std::sync::Arc;

use common::{ask, does, live, soon};
use connectivity_mail::Role;
use connectivity_mail::mcp::MailTools;
use serde_json::{Value, json};

/// Those in a list whose `name` holds these words.
fn with(answer: &Value, list: &str, name: &str, words: &str) -> Vec<Value> {
    let all = answer[list].as_array().expect("a list").iter();
    all.filter(|one| one[name].as_str().is_some_and(|text| text.contains(words)))
        .cloned()
        .collect()
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_writes_reads_and_sorts() {
    live(async |s| {
        let tools = &MailTools::new(Arc::clone(&s.hub));
        let me = &s.own.email;
        let accounts = does(tools, "list_accounts", json!({})).await;
        assert_eq!(accounts["accounts"][0]["usable"], true);
        let own = does(tools, "list_addresses", json!({})).await;
        assert_eq!(with(&own, "addresses", "address", me).len(), 1);
        let answer = does(tools, "check_protection", json!({ "to": [me] })).await;
        assert_eq!(answer["protection"][me], "end-to-end encrypted");

        let subject = s.named("Assistant");
        let says = json!({ "to": [me], "subject": subject, "text": "Hello", "attach_key": true });
        let draft = does(tools, "write_draft", says).await;
        let draft = draft["draft"].clone();
        for name in ["a.txt", "b.txt"] {
            let path = s.write(name, b"content");
            does(tools, "add_file", json!({ "draft": draft, "path": path })).await;
        }
        does(
            tools,
            "remove_file",
            json!({ "draft": draft, "file": "b.txt" }),
        )
        .await;
        let sent = does(tools, "send_draft", json!({ "draft": draft })).await;
        assert_eq!(sent["done"], true);
        let mail = json!(s.id(&s.arrived(&subject).await.id));

        let open = does(tools, "read_mail", json!({ "mail": mail })).await;
        assert!(open["text"].as_str().expect("text").contains("Hello"));
        assert_eq!(with(&open, "files", "name", "a.txt").len(), 1);
        assert_eq!(with(&open, "files", "name", "b.txt").len(), 0);
        let headers = does(tools, "get_headers", json!({ "mail": mail })).await;
        assert!(
            headers["headers"]
                .as_str()
                .expect("text")
                .contains("Subject:")
        );
        let folder = s.local.path();
        let file = json!({ "mail": mail, "file": "a.txt", "folder": folder });
        let whole = json!({ "mail": mail, "folder": folder });
        for (tool, asked) in [("save_file", file), ("save_mail", whole)] {
            let saved = does(tools, tool, asked).await;
            assert!(std::path::Path::new(saved["saved_as"].as_str().expect("a path")).exists());
        }

        // With a subject of its own, an answer may not count as one.
        let reply = format!("Re: {subject}");
        let says = json!({ "answer_to": mail, "to": [me], "text": "Yes" });
        let draft = does(tools, "write_draft", says).await["draft"].clone();
        let together = does(tools, "list_conversation", json!({ "mail": mail })).await;
        for one in together["mails"].as_array().expect("a list") {
            println!("ANSWER in the conversation: {}", one["subject"]);
        }
        assert_eq!(with(&together, "mails", "subject", &reply).len(), 1);
        does(tools, "discard_draft", json!({ "draft": draft })).await;
        assert_eq!(s.find(Role::Drafts, &reply).await, None);

        let (folder, label) = (s.named("Folder"), s.named("Label"));
        for (name, kind) in [(&folder, "folder"), (&label, "label")] {
            does(
                tools,
                "create_folder",
                json!({ "name": name, "kind": kind }),
            )
            .await;
        }
        let mails = json!([mail]);
        let marks = json!({ "mails": mails, "read": true, "star": true });
        does(tools, "mark_mails", marks).await;
        does(tools, "move_mails", json!({ "mails": mails, "to": folder })).await;
        does(
            tools,
            "label_mails",
            json!({ "mails": mails, "label": label }),
        )
        .await;
        let asked = json!({ "account": s.account.email, "folder": label, "starred": true });
        let there = does(tools, "list_mails", asked).await;
        assert_eq!(there["mails"][0]["id"], mail);
        assert_eq!(there["mails"][0]["unread"], false);
        does(
            tools,
            "rename_folder",
            json!({ "folder": label, "name": s.named("New") }),
        )
        .await;
        let folders = does(tools, "list_folders", json!({})).await;
        assert_eq!(with(&folders, "folders", "name", &s.named("New")).len(), 1);
        does(tools, "delete_folder", json!({ "folder": s.named("New") })).await;

        let expire = json!({ "mails": mails, "at": "2020-01-01" });
        ask(tools, "expire_mails", expire)
            .await
            .expect_err("is over");
        does(tools, "keep_mails", json!({ "mails": mails })).await;
        let later = json!({ "mail": mail, "until": "2099-01-01" });
        for (tool, asked) in [("snooze", later), ("send_receipt", json!({ "mail": mail }))] {
            let answer = ask(tools, tool, asked).await;
            println!("ANSWER {tool}: {answer:?}");
        }
        let refused = ask(tools, "unsubscribe", json!({ "mail": mail })).await;
        assert!(refused.expect_err("is no list").contains("unsubscribe"));
        does(
            tools,
            "move_mails",
            json!({ "mails": mails, "to": "Trash" }),
        )
        .await;
        does(tools, "delete_forever", json!({ "mails": mails })).await;
        ask(tools, "read_mail", json!({ "mail": mail }))
            .await
            .expect_err("is gone");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_manages_the_account() {
    live(async |s| {
        let tools = &MailTools::new(Arc::clone(&s.hub));
        let me = &s.own.email;
        let set = json!({ "setting": "undo-send", "value": "20" });
        does(tools, "change_setting", set).await;
        let settings = does(tools, "list_settings", json!({})).await;
        assert_eq!(
            with(&settings, "settings", "id", "undo-send")[0]["value"],
            "20"
        );
        let undone = s.named("Undone");
        let says = json!({ "to": [me], "subject": undone, "text": "x" });
        let draft = does(tools, "write_draft", says).await["draft"].clone();
        let answer = does(tools, "send_draft", json!({ "draft": draft })).await;
        does(tools, "undo_send", json!({ "mail": answer["mail"] })).await;
        soon("it is a draft again", async || {
            s.find(Role::Drafts, &undone).await.is_some()
        })
        .await;

        let signature = "<i>From a test</i>";
        let change = json!({ "address": me, "signature": signature });
        does(tools, "change_address", change).await;
        let own = does(tools, "list_addresses", json!({})).await;
        let own = with(&own, "addresses", "address", me);
        assert!(
            own[0]["signature"]
                .as_str()
                .expect("text")
                .contains("From a test")
        );

        let somebody = format!("{}@example.org", s.word);
        does(
            tools,
            "save_contact",
            json!({ "address": somebody, "name": "Test" }),
        )
        .await;
        let found = does(tools, "list_contacts", json!({ "words": s.word })).await;
        assert_eq!(with(&found, "contacts", "address", &somebody).len(), 1);
        let key = s.write("wrong.asc", b"no key");
        let trust = json!({ "address": somebody, "key_file": key });
        ask(tools, "trust_key", trust).await.expect_err("is no key");

        let filter = s.named("Filter");
        let new = json!({ "name": filter, "from": somebody, "star": true });
        does(tools, "create_filter", new).await;
        let filters = does(tools, "list_filters", json!({})).await;
        let id = with(&filters, "filters", "name", &filter)[0]["id"].clone();
        does(tools, "switch_filter", json!({ "filter": id, "on": false })).await;
        does(tools, "delete_filter", json!({ "filter": id })).await;
        let filters = does(tools, "list_filters", json!({})).await;
        assert_eq!(with(&filters, "filters", "name", &filter).len(), 0);

        let rule = json!({ "address": somebody, "what": "spam" });
        does(tools, "set_sender_rule", rule).await;
        let rules = does(tools, "list_sender_rules", json!({})).await;
        let rules = with(&rules, "rules", "sender", &somebody);
        assert_eq!(rules[0]["what"], "Always to spam");
        does(
            tools,
            "delete_sender_rule",
            json!({ "rule": rules[0]["id"] }),
        )
        .await;
        does(tools, "list_newsletters", json!({})).await;
    })
    .await;
}
