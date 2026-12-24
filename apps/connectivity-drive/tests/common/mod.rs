//! Drive with the installed Accounts app, on the Proton test account
//! (`docs/testing.md`). Everything happens in one new folder, which is deleted
//! by its ID afterwards.

// Each test program uses its own part of this.
#![allow(dead_code)]

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use accounts_client::{AccountInfo, App};
use connectivity_drive::{
    Content, DriveService, Hub, IfTaken, Item, ItemId, Job, Problem, Transfer, Transfers,
};
use futures_util::FutureExt;
use proton_testkit::{Maker, TestAccount};
use serde_json::Value;
use tokio::io::AsyncWriteExt;

/// The test's own places: one at Proton, one on this computer.
pub struct Live {
    pub hub: Arc<Hub>,
    pub account: AccountInfo,
    pub files: Arc<dyn DriveService>,
    pub transfers: Transfers,
    /// Makes what Drive only reads.
    pub maker: Maker,
    /// The test's folder.
    pub folder: Item,
    /// A folder on this computer.
    pub local: tempfile::TempDir,
}

/// Runs a test, and deletes its folder also when it fails.
pub async fn live(test: impl AsyncFnOnce(&Live)) {
    let test_account = TestAccount::alone(App::Drive).await;
    let maker = Maker::new(&test_account).await;
    let TestAccount { accounts, info } = test_account;
    let local = tempfile::tempdir().expect("a folder");
    let hub = Arc::new(Hub::new(accounts, local.path().join("drive")));
    let files = hub.files(&info.id).await.expect("the drive opens");
    let name = format!("Connectivity test {:08x}", rand::random::<u32>());
    let folder = files.create_folder(&files.top(), &name).await;
    let live = Live {
        transfers: Transfers::new(Arc::clone(&hub)),
        hub,
        maker,
        account: info,
        files,
        folder: folder.expect("the test folder is made"),
        local,
    };
    let outcome = AssertUnwindSafe(test(&live)).catch_unwind().await;
    let deleted = live.delete().await;
    if let Err(problem) = &deleted {
        eprintln!("\"{name}\" is still in the test account: {problem}");
    }
    if let Err(panic) = outcome {
        resume_unwind(panic);
    }
    deleted.expect("the test folder is deleted");
}

impl Live {
    async fn delete(&self) -> Result<(), Problem> {
        let folder = std::slice::from_ref(&self.folder.id);
        for (_, result) in self.files.trash(folder).await? {
            result?;
        }
        for (_, result) in self.files.delete_forever(folder).await? {
            result?;
        }
        Ok(())
    }

    /// Something in the test's folder, as the user writes it.
    pub fn path(&self, below: &str) -> String {
        format!("{}:/{}{below}", self.account.id, self.folder.name)
    }

    pub async fn file(&self, folder: &ItemId, name: &str, text: &str) -> Item {
        let uploaded = self.files.upload(folder, name, content(text)).await;
        uploaded.expect("uploads")
    }

    pub async fn text(&self, id: &ItemId) -> String {
        let mut out = Vec::new();
        let downloaded = self.files.download(id, None, &mut out).await;
        downloaded.expect("downloads");
        String::from_utf8(out).expect("text")
    }

    /// The names in a folder, sorted.
    pub async fn names(&self, folder: &ItemId) -> Vec<String> {
        names(&self.files.list(folder).await.expect("lists"))
    }

    pub fn upload(&self, from: PathBuf, if_taken: IfTaken) -> Job {
        Job::Upload {
            from,
            account: self.account.id.clone(),
            folder: self.folder.id.clone(),
            if_taken,
        }
    }

    pub async fn over(&self, id: u64) -> Transfer {
        let wait = tokio::time::timeout(Duration::from_mins(5), self.transfers.wait(id));
        wait.await.expect("ends").expect("is known")
    }

    pub async fn run(&self, job: Job) -> Transfer {
        self.over(self.transfers.start(job)).await
    }

    /// Runs the program as in a terminal. `typed` is its standard input.
    pub async fn output(&self, words: &[&str], typed: &str) -> std::process::Output {
        let mut program = tokio::process::Command::new(env!("CARGO_BIN_EXE_connectivity-drive"))
            .args(words)
            .current_dir(self.local.path())
            .env("XDG_DATA_HOME", self.local.path().join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("starts");
        let mut input = program.stdin.take().expect("is open");
        // A program that reads nothing may be gone already.
        let _ = input.write_all(typed.as_bytes()).await;
        drop(input);
        program.wait_with_output().await.expect("ends")
    }

    /// What a command that works prints.
    pub async fn says(&self, words: &[&str]) -> String {
        let output = self.output(words, "").await;
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{}: {errors}", words[0]);
        String::from_utf8(output.stdout).expect("text")
    }

    /// What a command answers a script.
    pub async fn json(&self, words: &[&str]) -> Value {
        let text = self.says(&[&["--json"], words].concat()).await;
        serde_json::from_str(&text).expect("JSON")
    }

    /// Why a command doesn't work.
    pub async fn refuses(&self, words: &[&str]) -> String {
        let output = self.output(words, "").await;
        assert!(!output.status.success(), "{} worked", words[0]);
        String::from_utf8(output.stderr).expect("text")
    }

    /// Writes a file on this computer.
    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.local.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("makes");
        std::fs::write(&path, bytes).expect("writes");
        path
    }
}

pub fn content(text: &str) -> Content {
    Content {
        reader: Box::new(std::io::Cursor::new(text.to_owned().into_bytes())),
        size: text.len() as u64,
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(1_761_136_496),
    }
}

pub fn names(items: &[Item]) -> Vec<String> {
    let mut names: Vec<String> = items.iter().map(|item| item.name.clone()).collect();
    names.sort();
    names
}
