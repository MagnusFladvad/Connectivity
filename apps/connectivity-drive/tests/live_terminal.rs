//! Drive's commands against the real Proton, on the test account
//! (`docs/testing.md`). Inviting people is in `live_invites.rs`.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use common::{listed, live, new_word, soon};
use serde_json::json;

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_works_with_files() {
    live(async |s| {
        let (letters, top) = (s.path("/Letters"), s.path(""));
        s.write("a.txt", b"hello");
        assert_eq!(s.says(&["mkdir", &letters]).await, "Made Letters.\n");
        assert_eq!(
            s.says(&["put", "a.txt", "--to", &letters]).await,
            "a.txt is done\n"
        );
        let there = s.says(&["ls", &letters]).await;
        assert!(there.contains("5 bytes  a.txt"), "{there}");
        s.says(&["cp", &s.path("/Letters/a.txt"), &top]).await;
        s.says(&["rename", &s.path("/a.txt"), "b.txt"]).await;
        assert_eq!(
            s.says(&["mv", &s.path("/b.txt"), &letters]).await,
            "Moved.\n"
        );
        s.says(&["get", &letters, "--to", "."]).await;
        let got = std::fs::read_to_string(s.local.path().join("Letters/b.txt"));
        assert_eq!(got.expect("is there"), "hello");
        let info = s.json(&["info", &s.path("/Letters/a.txt")]).await;
        assert_eq!((&info["name"], &info["size"]), (&json!("a.txt"), &json!(5)));
        assert_eq!(info["sha1"], "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d");
        // Without a folder it is My files.
        let mine = s.json(&["ls"]).await;
        assert!(listed(&mine).contains(&s.folder.name.as_str()));

        s.says(&["rm", &s.path("/Letters/a.txt"), &s.path("/Letters/b.txt")])
            .await;
        assert_eq!(listed(&s.json(&["ls", &letters]).await), Vec::<&str>::new());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_answers_names_that_are_taken() {
    live(async |s| {
        let top = s.path("");
        s.write("a.txt", b"one");
        s.write("b.txt", b"two");
        s.says(&["put", "a.txt", "b.txt", "--to", &top]).await;
        let put =
            |if_taken| ["put", "a.txt", "--to", &top, "--if-taken", if_taken].map(String::from);
        let put = async |if_taken| s.says(&put(if_taken).each_ref().map(String::as_str)).await;
        let refused = s.refuses(&["put", "a.txt", "--to", &top]).await;
        assert!(refused.contains("already something") && refused.contains("1 transfer failed."));
        let refused = s.refuses(&["put", "a.txt", "b.txt", "--to", &top]).await;
        assert!(refused.ends_with("2 transfers failed.\n"), "{refused}");
        put("skip").await;
        put("keep-both").await;
        assert_eq!(s.names(&s.folder.id).await, ["a (2).txt", "a.txt", "b.txt"]);
        s.write("a.txt", b"newer");
        put("new-version").await;

        let file = s.path("/a.txt");
        let versions = s.json(&["versions", &file]).await;
        let old = versions[1]["version"]
            .as_str()
            .expect("a version")
            .to_owned();
        assert!(s.says(&["versions", &file]).await.contains("(now)"));
        std::fs::create_dir(s.local.path().join("old")).expect("makes");
        s.says(&["get", &file, "--version", &old, "--to", "old"])
            .await;
        let read = async |name: &str| std::fs::read(s.local.path().join(name)).expect("is there");
        assert_eq!(read("old/a.txt").await, b"one");
        let restored = s.says(&["restore-version", &file, &old]).await;
        assert!(restored.starts_with("Restored."));
        s.says(&["get", &file, &s.path("/b.txt"), "--to", "old"])
            .await;
        assert_eq!(read("old/a (2).txt").await, b"one");
        assert_eq!(read("old/b.txt").await, b"two");

        // The same answers for a copy.
        let to = s.path("/To");
        s.says(&["mkdir", &to]).await;
        s.says(&["cp", &file, &to]).await;
        assert!(
            s.refuses(&["cp", &file, &to])
                .await
                .contains("already something")
        );
        s.says(&["cp", &file, &to, "--if-taken", "keep-both"]).await;
        let copies = s.json(&["ls", &to]).await;
        assert_eq!(listed(&copies), ["a (2).txt", "a.txt"]);
        assert!(
            s.refuses(&["mv", &file, &to])
                .await
                .contains("already something")
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_uses_the_trash() {
    live(async |s| {
        // By name too, which needs one that is there once.
        let names = [new_word(), new_word()].map(|word| format!("{word}.txt"));
        for name in &names {
            s.file(&s.folder.id, name, "x").await;
        }
        let paths = names.clone().map(|name| s.path(&format!("/{name}")));
        s.says(&["rm", &paths[0], &paths[1]]).await;
        let trash = s.json(&["trash"]).await;
        assert!(
            names
                .iter()
                .all(|name| listed(&trash).contains(&name.as_str()))
        );
        assert!(s.says(&["trash"]).await.contains(&names[0]));
        let by_name = format!("{}:/{}", s.account.id, names[0]);
        s.says(&["restore", &by_name]).await;
        assert_eq!(s.names(&s.folder.id).await, [names[0].clone()]);
        let gone = s.refuses(&["restore", &by_name]).await;
        assert_eq!(gone, format!("There is no {} in the trash.\n", names[0]));

        // Nothing is deleted without a yes.
        let by_name = format!("{}:/{}", s.account.id, names[1]);
        let asked = s.refuses(&["delete", &by_name]).await;
        assert!(asked.ends_with("Nothing was deleted.\n"), "{asked}");
        s.says(&["delete", &by_name, "--yes"]).await;
        let trash = s.json(&["trash"]).await;
        assert!(!listed(&trash).contains(&names[1].as_str()));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_shares_by_link() {
    live(async |s| {
        s.make("Trip").await;
        let trip = s.path("/Trip");
        assert_eq!(s.says(&["sharing", &trip]).await, "Only you can open it.\n");
        let url = s.says(&["link", &trip]).await;
        assert!(s.says(&["sharing", &trip]).await.contains(url.trim()));
        let shared = s.json(&["shared"]).await;
        assert!(listed(&shared).contains(&"Trip"));
        assert!(s.says(&["ls", &s.path("")]).await.contains("(shared)"));

        let words = ["--json", "link", &trip, "--role", "edit", "--password"];
        let output = s.output(&words, "a test word\n").await;
        assert!(output.status.success());
        let link: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
        assert_eq!(
            (&link["url"], &link["role"]),
            (&json!(url.trim()), &json!("edit"))
        );
        assert_eq!(link["password"], "a test word");
        let empty = s.output(&["link", &trip, "--password"], "\n").await;
        assert!(!empty.status.success(), "an empty password is refused");
        let day = s.refuses(&["link", &trip, "--ends", "2026-02-30"]).await;
        assert_eq!(day, "2026-02-30 is not a day such as 2026-12-31.\n");
        s.says(&["link", &trip, "--remove"]).await;
        assert_eq!(s.json(&["sharing", &trip]).await["link"], json!(null));
        s.says(&["unshare", &trip, "--all"]).await;
        assert!(!listed(&s.json(&["shared"]).await).contains(&"Trip"));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_looks_around() {
    live(async |s| {
        assert!(s.says(&["accounts"]).await.contains(&s.account.email));
        assert_eq!(s.json(&["accounts"]).await[0]["id"], json!(s.account.id));
        assert!(s.says(&["storage"]).await.contains(" used, "));
        assert!(s.json(&["storage"]).await[0]["used_bytes"].is_u64());
        let name = format!("{}.txt", new_word());
        s.file(&s.folder.id, &name, "x").await;
        for words in [&["search", &name[..5], &name[5..]][..], &["recent"]] {
            soon(words[0], async || {
                listed(&s.json(words).await).contains(&name.as_str())
            })
            .await;
        }
        assert!(s.json(&["shared", "--with-me"]).await["items"].is_array());
        assert!(s.json(&["invitations"]).await["invitations"].is_array());
        s.says(&["invitations"]).await;

        let computer = format!("Connectivity test {}", new_word());
        s.maker
            .with_computer(&computer, async |_| {
                let account = s.account.id.to_string();
                assert!(s.says(&["computers", &account]).await.contains(&computer));
                assert!(s.json(&["computers"]).await.is_array());
            })
            .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_terminal_says_what_is_wrong() {
    live(async |s| {
        let (file, top) = (s.path("/a.txt"), s.path(""));
        s.make("Letters").await;
        s.file(&s.folder.id, "a.txt", "a").await;
        for (words, said) in [
            (&["ls", &s.path("/no")][..], "There is no no in"),
            (&["ls", &s.path("/a.txt/b")], "a.txt is not a folder."),
            (&["ls", &file], "That is not a folder."),
            (
                &["mkdir", &s.path("/Letters")],
                "already something with that name",
            ),
            (&["mkdir", &s.path("/no/new")], "There is no no in"),
            (
                &["rename", &file, "a/b"],
                "The name can't be empty or contain a slash.",
            ),
            (&["put", "missing.txt", "--to", &top], "missing.txt: "),
            (
                &["mv", &s.path("/Letters"), &s.path("/Letters")],
                "moved into itself",
            ),
            (
                &["restore-version", &s.path("/no"), "x"],
                "There is no no in",
            ),
            (&["leave", &file], "not there any more"),
        ] {
            let error = s.refuses(words).await;
            assert!(error.contains(said), "{}: {error}", words[0]);
        }
    })
    .await;
}
