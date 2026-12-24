//! The program itself, as a user or a script runs it.

mod common;

use std::process::Output;

use common::Setup;
use serde_json::Value;

struct Program {
    socket: std::path::PathBuf,
    folder: std::path::PathBuf,
}

impl Program {
    fn new(setup: &Setup) -> Self {
        Self {
            socket: setup.service.socket().to_owned(),
            folder: setup.folder.path().to_owned(),
        }
    }

    async fn run(&self, arguments: &[&str]) -> Output {
        tokio::process::Command::new(env!("CARGO_BIN_EXE_connectivity-drive"))
            .args(arguments)
            .env("CONNECTIVITY_ACCOUNTS_SOCKET", &self.socket)
            .env("XDG_DATA_HOME", self.folder.join("data"))
            .current_dir(&self.folder)
            .stdin(std::process::Stdio::null())
            .output()
            .await
            .expect("runs")
    }

    async fn says(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments).await;
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{arguments:?}: {errors}");
        String::from_utf8(output.stdout).expect("text")
    }

    async fn json(&self, arguments: &[&str]) -> Value {
        let text = self.says(&[&["--json"], arguments].concat()).await;
        serde_json::from_str(&text).expect("JSON")
    }

    async fn refuses(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments).await;
        assert!(!output.status.success(), "{arguments:?} worked");
        String::from_utf8(output.stderr).expect("text")
    }
}

#[tokio::test]
async fn files_from_the_command_line() {
    let s = Setup::new().await;
    let p = Program::new(&s);
    std::fs::write(s.folder.path().join("a.txt"), "hello").expect("writes");
    p.says(&["mkdir", "/Letters"]).await;
    p.says(&["put", "a.txt", "--to", "/Letters"]).await;
    let taken = p.refuses(&["put", "a.txt", "--to", "/Letters"]).await;
    assert!(
        taken.contains("a.txt: There is already something"),
        "{taken}"
    );
    p.says(&[
        "put",
        "a.txt",
        "--to",
        "/Letters",
        "--if-taken",
        "new-version",
    ])
    .await;
    assert_eq!(
        p.json(&["versions", "/Letters/a.txt"])
            .await
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    p.says(&["cp", "/Letters/a.txt", "/"]).await;
    p.says(&["rename", "/a.txt", "b.txt"]).await;
    p.says(&["mv", "/b.txt", "/Letters"]).await;
    let listed = p.says(&["ls", "/Letters"]).await;
    assert!(
        listed.contains("5 bytes  a.txt") && listed.contains("b.txt"),
        "{listed}"
    );
    let said = p.says(&["get", "/Letters", "--to", "data"]).await;
    assert!(said.contains("Letters is in"), "{said}");
    let got = s.folder.path().join("data/Letters/b.txt");
    assert_eq!(std::fs::read_to_string(got).expect("is there"), "hello");

    let found = p.json(&["search", "b.txt"]).await;
    let id = found["items"][0]["id"].as_str().expect("an ID").to_owned();
    p.says(&["rm", &id]).await;
    assert!(p.says(&["trash"]).await.contains(&id));
    let unsure = p.refuses(&["delete", &id]).await;
    assert!(unsure.contains("Nothing was deleted."), "{unsure}");
    p.says(&["restore", "b.txt"]).await;
    p.says(&["rm", &id]).await;
    p.says(&["delete", "--yes", &id]).await;
    assert!(p.says(&["trash"]).await.is_empty());
}

#[tokio::test]
async fn sharing_from_the_command_line() {
    let s = Setup::new().await;
    let p = Program::new(&s);
    let friend = s.friend();
    p.says(&["mkdir", "/Trip"]).await;
    assert_eq!(
        p.says(&["sharing", "/Trip"]).await,
        "Only you can open it.\n"
    );
    p.says(&["share", "/Trip", common::FRIEND]).await;
    assert_eq!(
        p.says(&["share", "/Trip", common::FRIEND, "edit"]).await,
        "Changed.\n"
    );
    let url = p.says(&["link", "/Trip", "--ends", "2027-01-31"]).await;
    let sharing = p.says(&["sharing", "/Trip"]).await;
    assert!(
        sharing.contains("edit, invited") && sharing.contains(url.trim()),
        "{sharing}"
    );
    assert!(p.says(&["shared"]).await.contains("Trip"));
    p.says(&["unshare", "/Trip", "--all"]).await;
    let wrong = p.refuses(&["link", "/Trip", "--ends", "soon"]).await;
    assert_eq!(wrong, "soon is not a day such as 2026-12-31.\n");

    let _cabin = friend.invite(&s.fake, &s.keys().await, "Cabin", drive_testkit::VIEW);
    let invited = p.json(&["invitations"]).await;
    let invitation = invited["invitations"][0]["invitation"]
        .as_str()
        .expect("an ID");
    p.says(&["accept", s.account.0.as_str(), invitation]).await;
    assert!(p.says(&["shared", "--with-me"]).await.contains("Cabin"));
    assert!(p.says(&["storage"]).await.contains("used"));
    assert!(p.says(&["accounts"]).await.contains("(default)"));
}

#[tokio::test]
async fn without_an_account_it_says_where_to_add_one() {
    let fake = proton_testkit::start().await;
    let folder = tempfile::tempdir().expect("a folder");
    let service = connectivity_accounts::TestService::start(fake.base_url(), folder.path());
    let p = Program {
        socket: service.socket().to_owned(),
        folder: folder.path().to_owned(),
    };
    let said = p.refuses(&["ls"]).await;
    assert_eq!(said, "There is no account yet. Add one in Accounts.\n");
}
