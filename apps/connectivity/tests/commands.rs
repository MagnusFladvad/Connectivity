//! Every command and every MCP tool, by running the program itself. Nothing
//! here reaches Proton: the accounts are made up.

use std::process::Stdio;

use accounts_client::Way;
use connectivity::TestService;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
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

    /// Runs a command: its output, or what went wrong.
    async fn run(&self, words: &[&str]) -> Result<String, String> {
        let output = self
            .program()
            .args(words)
            .stdin(Stdio::null())
            .output()
            .await
            .expect("runs");
        let text = |bytes| String::from_utf8(bytes).expect("text");
        if output.status.success() {
            Ok(text(output.stdout))
        } else {
            Err(text(output.stderr))
        }
    }

    async fn does(&self, words: &[&str]) -> String {
        match self.run(words).await {
            Ok(output) => output,
            Err(error) => panic!("{words:?}: {error}"),
        }
    }

    /// The first account, as `list --json` shows it.
    async fn first(&self) -> Value {
        let listed: Value =
            serde_json::from_str(&self.does(&["list", "--json"]).await).expect("JSON");
        listed[0].clone()
    }

    /// Calls MCP tools as an assistant does. Each answer is what the tool
    /// gave, or its error.
    async fn ask(&self, calls: &[(&str, Value)]) -> Vec<Result<Value, String>> {
        let mut program = self
            .program()
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("starts");
        let mut input = program.stdin.take().expect("its input");
        for (id, (tool, arguments)) in calls.iter().enumerate() {
            let call = json!({
                "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": { "name": tool, "arguments": arguments },
            });
            input
                .write_all(format!("{call}\n").as_bytes())
                .await
                .expect("writes");
        }
        drop(input);
        let output = program.wait_with_output().await.expect("ends");
        let output = String::from_utf8(output.stdout).expect("text");
        let mut answers: Vec<Value> = output
            .lines()
            .map(|line| serde_json::from_str(line).expect("JSON"))
            .collect();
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

/// Whether Drive is in a list of apps. The other apps aren't touched.
fn has_drive(apps: &Value) -> bool {
    apps.as_array().expect("a list").contains(&json!("drive"))
}

#[tokio::test]
async fn the_look_and_the_claude_app_are_set_without_the_window() {
    let setup = Setup::new().await;
    let config = tempfile::tempdir().expect("a folder");
    let run = async |arguments: &[&str]| {
        let mut program = setup.program();
        let program = program.args(arguments);
        let done = program.env("XDG_CONFIG_HOME", config.path()).output();
        done.await.expect("runs")
    };
    assert!(run(&["look", "dark"]).await.status.success());
    let look = std::fs::read_to_string(config.path().join("connectivity/look"));
    assert_eq!(look.expect("is kept"), "dark");

    let none = run(&["claude", "on"]).await;
    assert!(!none.status.success(), "there is no Claude app");
    let claude = config.path().join("Claude");
    std::fs::create_dir(&claude).expect("a folder");
    let added = run(&["claude", "on"]).await;
    let text = String::from_utf8(added.stdout).expect("text");
    assert!(text.starts_with("Added, with Connectivity"), "{text}");
    let file = claude.join("claude_desktop_config.json");
    let written: Value =
        serde_json::from_slice(&std::fs::read(file).expect("reads")).expect("JSON");
    // What was written starts the assistant's connection.
    let entry = &written["mcpServers"]["connectivity"];
    assert_eq!(entry["command"], env!("CARGO_BIN_EXE_connectivity"));
    assert_eq!(entry["args"], json!(["mcp"]));
    let shown = run(&["claude"]).await;
    assert!(String::from_utf8_lossy(&shown.stdout).starts_with("Added, with"));
    let removed = run(&["claude", "off"]).await;
    assert_eq!(String::from_utf8_lossy(&removed.stdout).trim(), "Not added");
}

#[tokio::test]
async fn every_command_does_what_it_says() {
    let setup = Setup::new().await;
    let shown = setup.does(&["list"]).await;
    assert!(shown.contains("one@example.org") && shown.contains("two@example.org"));

    setup.does(&["name", "one@example.org", "Work"]).await;
    assert_eq!(setup.first().await["name"], "Work");
    // By name now, in any case.
    setup.does(&["combined", "work", "off"]).await;
    setup.does(&["notify", "work", "off"]).await;
    let first = setup.first().await;
    assert_eq!(first["in_combined"], json!(false));
    assert_eq!(first["notify"], json!(false));
    assert!(has_drive(&setup.first().await["apps"]));
    setup.does(&["access", "work", "drive", "off"]).await;
    assert!(!has_drive(&setup.first().await["apps"]));

    setup.does(&["pause", "work"]).await;
    let shown = setup.does(&["list"]).await;
    assert!(shown.contains("connectivity resume one@example.org"));
    assert!(
        setup
            .does(&["history", "work"])
            .await
            .contains("You paused")
    );
    // Nothing answers the call that checks it, so it stays paused.
    let refused = setup.run(&["resume", "work"]).await;
    assert!(!refused.expect_err("offline").is_empty());
    assert!(setup.first().await["state"].to_string().contains("paused"));

    // Proton was not told, and the user hears so.
    let said = setup.does(&["sign-out", "work"]).await;
    assert!(said.contains("Proton"), "{said}");
    assert_eq!(setup.first().await["email"], "two@example.org");
}

#[tokio::test]
async fn commands_say_what_is_wrong() {
    let setup = Setup::new().await;
    let refused = setup.run(&["pause", "nobody"]).await;
    assert!(refused.expect_err("nobody").contains("no account nobody"));
    let refused = setup.run(&["name", "one@example.org", "  "]).await;
    refused.expect_err("an empty name");
    setup.does(&["name", "one@example.org", "Same"]).await;
    setup.does(&["name", "two@example.org", "Same"]).await;
    let refused = setup.run(&["pause", "same"]).await;
    let refused = refused.expect_err("two of them");
    assert!(refused.contains("Several accounts"), "{refused}");
    for words in [
        &["no-such-command"][..],
        &["access", "same", "nothing", "on"],
    ] {
        setup.run(words).await.expect_err("not a command");
    }
    let refused = setup.run(&["sign-in", "--browser", "--no-open"]).await;
    assert!(!refused.expect_err("offline").is_empty());
    // The password is asked for only once there is an address.
    let refused = setup.run(&["sign-in"]).await;
    assert!(refused.expect_err("no address").contains("address"));
}

#[tokio::test]
async fn an_account_that_lacks_a_sign_in_says_for_which_apps() {
    let folder = tempfile::tempdir().expect("a folder");
    let ways = [Way::ServicePage];
    TestService::add_account_with(folder.path(), "one@example.org", &ways).await;
    let service = TestService::start(folder.path());
    let setup = Setup { service, folder };
    let shown = setup.does(&["list"]).await;
    assert!(
        shown.contains("Not signed in for Mail and Calendar"),
        "{shown}"
    );
}

#[tokio::test]
async fn an_assistant_can_use_every_tool_but_never_resume() {
    let setup = Setup::new().await;
    let id = setup.first().await["id"].clone();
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
    assert!(!has_drive(&setup.first().await["apps"]));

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
    assert!(setup.first().await["state"].to_string().contains("paused"));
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
