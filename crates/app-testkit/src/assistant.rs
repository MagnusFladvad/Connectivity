//! What an app's tests do as its assistant, and what they wait for.

use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Runs an app's MCP server (`command` with the word `mcp`), calls these tools
/// of it in turn, and returns what it answered to each.
///
/// # Panics
///
/// If the program doesn't start, or answers with something else than JSON.
pub async fn asks(mut command: Command, calls: &[(&str, Value)]) -> Vec<Value> {
    command
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut program = command.spawn().expect("starts");
    let mut input = program.stdin.take().expect("is open");
    for (id, (tool, arguments)) in calls.iter().enumerate() {
        let call = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": tool, "arguments": arguments } });
        let line = format!("{call}\n");
        input.write_all(line.as_bytes()).await.expect("writes");
    }
    // The end of its input ends it.
    drop(input);
    let ended = tokio::time::timeout(Duration::from_secs(60), program.wait_with_output()).await;
    let output = ended.expect("ends in time").expect("ends").stdout;
    let output = String::from_utf8(output).expect("text");
    let answers = output.lines();
    answers
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect()
}

/// Waits for something that happens a little later, such as what a service
/// tells only after a while.
///
/// # Panics
///
/// If it isn't so within 45 seconds.
pub async fn soon(what: &str, is_so: impl AsyncFn() -> bool) {
    for _ in 0..15 {
        if is_so().await {
            return;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    panic!("not in time: {what}");
}
