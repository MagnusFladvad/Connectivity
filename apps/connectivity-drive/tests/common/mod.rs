//! Drive with the real Accounts service, against the fake Proton.

// Each test program uses its own part of this.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use accounts_client::{AccountId, Accounts, App, Service, SignInState};
use connectivity_accounts::TestService;
use connectivity_drive::{Content, DriveService, Hub, Item, ItemId, Transfers};
use drive_testkit::Friend;
use proton_auth::AccountKeys;
use proton_fake::FakeProton;

pub const FRIEND: &str = "friend@proton.me";

pub struct Setup {
    pub fake: FakeProton,
    pub service: TestService,
    pub folder: tempfile::TempDir,
    pub hub: Arc<Hub>,
    pub account: AccountId,
    pub files: Arc<dyn DriveService>,
    pub transfers: Transfers,
}

pub async fn sign_in(fake: &FakeProton, service: &TestService) -> AccountId {
    let accounts = Accounts::at(service.socket(), App::Accounts);
    let begun = accounts
        .begin_sign_in(Service::Proton)
        .await
        .expect("begins");
    proton_testkit::approve_sign_in(fake, &begun.url);
    for _ in 0..500 {
        match accounts.sign_in_state(&begun.id).await.expect("known") {
            SignInState::Done(id) => return id,
            SignInState::Waiting => tokio::time::sleep(Duration::from_millis(10)).await,
            SignInState::Failed(why) => panic!("the sign-in failed: {why}"),
        }
    }
    panic!("the sign-in never ended");
}

impl Setup {
    pub async fn new() -> Self {
        let fake = proton_testkit::start().await;
        let folder = tempfile::tempdir().expect("a folder");
        let service = TestService::start(fake.base_url(), &folder.path().join("accounts"));
        let account = sign_in(&fake, &service).await;
        let hub = Self::hub(&service, folder.path());
        let files = hub.files(&account).await.expect("opens");
        Self {
            transfers: Transfers::new(Arc::clone(&hub)),
            fake,
            service,
            folder,
            hub,
            account,
            files,
        }
    }

    /// Drive started anew, with what it stored.
    pub fn hub(service: &TestService, folder: &Path) -> Arc<Hub> {
        let accounts = Accounts::at(service.socket(), App::Drive);
        Arc::new(Hub::new(accounts, folder.join("drive")))
    }

    /// The account's keys, for a friend to share with.
    pub async fn keys(&self) -> AccountKeys {
        let accounts = Accounts::at(self.service.socket(), App::Drive);
        accounts.proton(&self.account).await.expect("keys").1
    }

    pub fn friend(&self) -> Friend {
        Friend::new(&self.fake, FRIEND)
    }

    /// Uploads a small file.
    pub async fn file(&self, folder: &ItemId, name: &str, text: &str) -> Item {
        self.files
            .upload(folder, name, content(text))
            .await
            .expect("uploads")
    }

    pub async fn text(&self, id: &ItemId) -> String {
        let mut out = Vec::new();
        self.files
            .download(id, None, &mut out)
            .await
            .expect("downloads");
        String::from_utf8(out).expect("text")
    }

    /// The names in a folder, sorted.
    pub async fn names(&self, folder: &ItemId) -> Vec<String> {
        names(self.files.list(folder).await.expect("lists"))
    }
}

pub fn content(text: &str) -> Content {
    Content {
        reader: Box::new(std::io::Cursor::new(text.to_owned().into_bytes())),
        size: text.len() as u64,
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(1_761_136_496),
    }
}

pub fn names(items: Vec<Item>) -> Vec<String> {
    let mut names: Vec<String> = items.into_iter().map(|item| item.name).collect();
    names.sort();
    names
}
