//! What the program does without a window: serving an assistant, the service, and
//! the files of a package. Nothing here reaches a service on the internet: the
//! accounts are made up.

use account_guard::State;
use accounts_client::{AccountInfo, Accounts, App};
use connectivity::TestService;
use serde_json::{Value, json};
use tokio::process::Command;

struct Setup {
    service: TestService,
    folder: tempfile::TempDir,
}

impl Setup {
    async fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        for address in ["one@example.org", "two@example.org"] {
            TestService::add_account(folder.path(), address).await;
        }
        let service = TestService::start(folder.path());
        Self { service, folder }
    }

    fn program(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_connectivity"));
        command
            .env("CONNECTIVITY_ACCOUNTS_SOCKET", self.service.socket())
            .env("XDG_DATA_HOME", self.folder.path())
            .env("CONNECTIVITY_LOG", "off");
        command
    }

    /// The first account now.
    async fn first(&self) -> AccountInfo {
        let accounts = Accounts::at(self.service.socket(), App::Accounts);
        accounts.list().await.expect("lists").remove(0)
    }

    /// Calls MCP tools as an assistant does. Each answer is what the tool
    /// gave, or its error.
    async fn ask(&self, calls: &[(&str, Value)]) -> Vec<Result<Value, String>> {
        let mut answers = app_testkit::asks(self.program(), calls).await;
        answers.sort_by_key(|answer| answer["id"].as_u64());
        assert_eq!(answers.len(), calls.len());
        answers
            .into_iter()
            .map(|answer| {
                if let Some(message) = answer["error"]["message"].as_str() {
                    return Err(message.to_owned());
                }
                let text = answer["result"]["content"][0]["text"]
                    .as_str()
                    .expect("a text");
                if answer["result"]["isError"] == json!(true) {
                    Err(text.to_owned())
                } else {
                    Ok(serde_json::from_str(text).expect("JSON"))
                }
            })
            .collect()
    }
}

#[tokio::test]
async fn an_assistant_can_use_every_tool_but_never_resume() {
    let setup = Setup::new().await;
    let id = setup.first().await.id.0;
    let answers = setup
        .ask(&[
            ("rename_account", json!({ "account": id, "name": "Work" })),
            (
                "set_combined_views",
                json!({ "account": id, "shown": false }),
            ),
            ("pause_account", json!({ "account": id })),
            ("get_account_history", json!({ "account": id })),
            ("list_accounts", json!({})),
            (
                "set_app_access",
                json!({ "account": id, "app": "drive", "allowed": false }),
            ),
        ])
        .await;
    for answer in &answers {
        assert!(answer.is_ok(), "{answer:?}");
    }
    let history = answers[3].as_ref().expect("a history").to_string();
    assert!(history.contains("You paused"), "{history}");
    let listed = &answers[4].as_ref().expect("a list")["accounts"];
    assert_eq!(listed[0]["name"], "Work");
    let account = setup.first().await;
    assert!(!account.apps.contains(&App::Drive));
    assert!(!account.in_combined);

    let refused = setup
        .ask(&[
            ("resume_account", json!({ "account": id })),
            ("sign_out", json!({ "account": id })),
            ("pause_account", json!({})),
            ("pause_account", json!({ "account": "nobody" })),
            ("rename_account", json!({ "account": id, "name": "" })),
        ])
        .await;
    for answer in refused {
        answer.expect_err("refused");
    }
    assert!(matches!(setup.first().await.state, State::Paused { .. }));
}

#[tokio::test]
async fn the_files_for_a_package_are_written() {
    let folder = tempfile::tempdir().expect("a folder");
    let done = Command::new(env!("CARGO_BIN_EXE_connectivity"))
        .arg("package-files")
        .arg(folder.path())
        .env_clear()
        .status()
        .await
        .expect("runs");
    assert!(done.success());
    let share = folder.path().join("usr/share");
    let id = connectivity::APP_ID;
    for file in [
        format!("applications/{id}.desktop"),
        format!("icons/hicolor/scalable/apps/{id}.svg"),
        "licenses/connectivity/LICENSE".to_owned(),
    ] {
        assert!(share.join(&file).is_file(), "{file}");
    }
}

#[tokio::test]
async fn the_service_runs_once_and_ends_when_told() {
    let folder = tempfile::tempdir().expect("a folder");
    let socket = folder.path().join("accounts.sock");
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_connectivity"));
        command
            .arg("service")
            .env("CONNECTIVITY_ACCOUNTS_SOCKET", &socket)
            .env("CONNECTIVITY_SECRETS", "files")
            .env("XDG_DATA_HOME", folder.path());
        command
    };
    let mut first = command().kill_on_drop(true).spawn().expect("starts");
    let accounts = Accounts::at(&socket, App::Accounts);
    app_testkit::soon("the service answers", async || {
        accounts.list().await.is_ok()
    })
    .await;
    // Another one leaves it alone.
    let second = command().status().await.expect("runs");
    assert!(second.success());
    accounts.list().await.expect("the first one goes on");

    let id = first.id().expect("it runs").to_string();
    let told = Command::new("kill").arg(id).status().await.expect("runs");
    assert!(told.success());
    assert!(first.wait().await.expect("ends").success());
}

#[tokio::test]
async fn there_are_no_other_commands() {
    for word in ["web", "list", "sign-in", "--help"] {
        let run = Command::new(env!("CARGO_BIN_EXE_connectivity"))
            .arg(word)
            .output();
        let refused = run.await.expect("runs");
        assert!(!refused.status.success(), "{word}");
    }
}

#[tokio::test]
async fn the_window_opens() {
    let setup = Setup::new().await;
    app_testkit::window_opens(
        env!("CARGO_BIN_EXE_connectivity"),
        connectivity::ENTRY.id,
        setup.service.socket(),
        setup.folder.path(),
    )
    .await;
}
