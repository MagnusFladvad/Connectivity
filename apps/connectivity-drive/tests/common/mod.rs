//! Drive with the installed Connectivity app, on the Proton test account
//! (`docs/testing.md`). Everything happens in one new folder, which is deleted
//! by its ID afterwards.

// Each test program uses its own part of this.
#![allow(dead_code, unused_imports)]

pub mod drops;

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use accounts_client::{AccountInfo, App};
use app_mcp::Tools;
pub use app_testkit::soon;
use app_testkit::{Alone, Desk, Site};
use connectivity_drive::mcp::DriveTools;
use connectivity_drive::{
    Backend, Content, DriveService, Hub, IfTaken, Item, ItemId, Job, Problem, Transfer, Transfers,
    ui,
};
use futures_util::FutureExt;
use proton_api::LinkId;
use proton_testkit::{Maker, TestAccount};
use serde_json::{Value, json};

/// A picture of one pixel.
pub const DOT: &[u8] = include_bytes!("dot.png");

/// The app, in a process of its own.
pub const WINDOW: Alone = Alone {
    test: "common::be_the_window",
};

/// Not a test: the others run it, in an environment of its own.
#[tokio::test]
async fn be_the_window() {
    WINDOW.run(|| ui::program(Backend::default())).await;
}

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
        // What the test left in the trash. Nothing else there is touched.
        let mut folders = vec![self.folder.id.clone()];
        let mut at = 0;
        while let Some(folder) = folders.get(at).cloned() {
            let inside = self.files.list(&folder).await?.into_iter();
            folders.extend(inside.filter(Item::is_folder).map(|item| item.id));
            at += 1;
        }
        let trashed = self.files.trashed().await?.into_iter();
        let left: Vec<ItemId> = trashed
            .filter(|item| item.parent.as_ref().is_some_and(|id| folders.contains(id)))
            .map(|item| item.id)
            .collect();
        if !left.is_empty() {
            for (_, result) in self.files.delete_forever(&left).await? {
                result?;
            }
        }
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

    /// Uploads a picture with a thumbnail to the test's folder.
    pub async fn picture(&self, name: &str) {
        let id = self.folder.id.to_string();
        let (_, link) = id.split_once('/').expect("an ID");
        self.maker.picture(&LinkId::new(link), name, DOT, DOT).await;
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
            then_delete: false,
        }
    }

    pub async fn over(&self, id: u64) -> Transfer {
        let wait = tokio::time::timeout(Duration::from_mins(5), self.transfers.wait(id));
        wait.await.expect("ends").expect("is known")
    }

    pub async fn run(&self, job: Job) -> Transfer {
        self.over(self.transfers.start(job)).await
    }

    /// The window of the app, in a browser. A browser tells it only the names of
    /// chosen files, so it runs where they are.
    pub async fn site(&self) -> Site {
        let desk = Desk::new(&self.local.path().join("window"));
        Site::start(desk.command(WINDOW).current_dir(self.local.path())).await
    }

    /// Makes a folder in the test's folder.
    pub async fn make(&self, name: &str) -> Item {
        let made = self.files.create_folder(&self.folder.id, name).await;
        made.expect("makes a folder")
    }

    /// Writes a file on this computer.
    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.local.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("makes");
        std::fs::write(&path, bytes).expect("writes");
        path
    }
}

/// Calls a tool as an assistant does, through the protocol.
pub async fn ask(tools: &DriveTools, tool: &str, arguments: Value) -> Result<Value, String> {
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

/// What a tool that works answers.
pub async fn does(tools: &DriveTools, tool: &str, arguments: Value) -> Value {
    let answer = ask(tools, tool, arguments).await;
    answer.unwrap_or_else(|problem| panic!("{tool}: {problem}"))
}

/// A word that nothing else in the account has.
pub fn new_word() -> String {
    format!("w{:08x}", rand::random::<u32>())
}

/// The names in a listing of a tool.
pub fn listed(answer: &Value) -> Vec<&str> {
    let items = answer["items"].as_array().expect("items").iter();
    items
        .map(|item| item["name"].as_str().expect("a name"))
        .collect()
}

pub fn content(text: &str) -> Content {
    Content {
        reader: Box::new(std::io::Cursor::new(text.to_owned().into_bytes())),
        size: text.len() as u64,
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(1_761_136_496),
        way: None,
    }
}

pub fn names(items: &[Item]) -> Vec<String> {
    let mut names: Vec<String> = items.iter().map(|item| item.name.clone()).collect();
    names.sort();
    names
}
