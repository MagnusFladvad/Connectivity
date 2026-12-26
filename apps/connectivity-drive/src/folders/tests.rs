//! The folders on a real mount, with made-up files ([`Samples`]).

use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;

use accounts_client::{Accounts, App};
use connectivity::TestService;

use super::*;
use crate::testing::{SIZE, Samples};

/// Runs what a program does with files, away from what answers it.
async fn program<T: Send + 'static>(does: impl FnOnce() -> T + Send + 'static) -> T {
    let done = tokio::task::spawn_blocking(does).await;
    done.expect("the program ends well")
}

struct Setup {
    hub: Arc<Hub>,
    folders: Folders,
    accounts: Vec<AccountInfo>,
    _service: TestService,
    folder: tempfile::TempDir,
}

async fn setup() -> Setup {
    let folder = tempfile::tempdir().expect("a folder");
    for address in ["ada@example.org", "bo@example.org"] {
        TestService::add_account(folder.path(), address).await;
    }
    let service = TestService::start(folder.path());
    let accounts = Accounts::at(service.socket(), App::Drive);
    let hub = Hub::new(accounts, folder.path().join("data"));
    let accounts = hub.accounts().await.expect("lists");
    for account in &accounts {
        hub.put(&account.id, Arc::new(Samples));
    }
    let at = folder.path();
    Setup {
        folders: Folders::at(
            hub.folder(),
            &at.join("run/drive"),
            &at.join("config"),
            Some("/usr/bin/drive".into()),
        ),
        hub: Arc::new(hub),
        accounts,
        _service: service,
        folder,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accounts_files_can_be_read_and_nothing_else() {
    let s = setup().await;
    let mut shown = Shown {
        under: s.folders.under().to_owned(),
        now: HashMap::new(),
    };
    let ids: Vec<AccountId> = s.accounts.iter().map(|a| a.id.clone()).collect();
    shown.update(&s.hub, &ids[..1], &s.accounts);
    let at = s.folders.under().join(format!(
        "{} (ada@example.org)",
        s.accounts[0].service.name()
    ));
    assert_eq!(s.folders.place(&s.accounts[0]), at);
    assert!(s.folders.is_shown(&s.accounts[0]) && !s.folders.is_shown(&s.accounts[1]));

    let folder = at.clone();
    program(move || {
        let names: Vec<String> = std::fs::read_dir(&folder)
            .expect("lists")
            .map(|one| one.expect("reads").file_name().into_string().expect("text"))
            .collect();
        assert_eq!(names.len(), 37, "{names:?}");
        assert!(names.contains(&"notes.txt".to_owned()));
        let deep = folder.join("Documents/budget.ods");
        assert_eq!(deep.metadata().expect("is there").len(), SIZE);

        let mut file = std::fs::File::open(folder.join("notes.txt")).expect("opens");
        let about = file.metadata().expect("is there");
        assert_eq!((about.len(), about.mode() & 0o777), (SIZE, 0o400));
        assert!(about.mtime() > 1_700_000_000);
        file.seek(SeekFrom::Start(1_000_003)).expect("goes there");
        let mut part = [0; 5];
        file.read_exact(&mut part).expect("reads a part");
        assert_eq!(&part, b"34567");
        file.rewind().expect("goes back");
        let mut all = Vec::new();
        file.read_to_end(&mut all).expect("reads all");
        assert_eq!(all.len() as u64, SIZE);
        assert!(all.starts_with(b"0123456789012"));

        assert!(std::fs::read(folder.join("missing")).is_err());
        assert!(std::fs::read(folder.join("Plans")).is_err());
        assert!(std::fs::write(folder.join("new.txt"), "x").is_err());
        assert!(std::fs::write(folder.join("notes.txt"), "x").is_err());
        assert!(std::fs::remove_file(folder.join("notes.txt")).is_err());
        assert!(std::fs::rename(folder.join("notes.txt"), folder.join("x")).is_err());
        assert!(std::fs::create_dir(folder.join("x")).is_err());
    })
    .await;

    // Another account, and the first one away.
    shown.update(&s.hub, &ids[1..], &s.accounts);
    assert!(!at.exists());
    assert!(s.folders.is_shown(&s.accounts[1]));
    drop(shown);
    let left = std::fs::read_dir(s.folders.under()).expect("lists").count();
    assert_eq!(left, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_the_user_took_away_comes_back_with_the_next_change() {
    let s = setup().await;
    let mut shown = Shown {
        under: s.folders.under().to_owned(),
        now: HashMap::new(),
    };
    let ids = [s.accounts[0].id.clone()];
    shown.update(&s.hub, &ids, &s.accounts);
    // As a crash would leave it, or as a file manager does it.
    let at = s.folders.place(&s.accounts[0]);
    let taken = std::process::Command::new("fusermount3")
        .arg("-u")
        .arg(&at)
        .status();
    assert!(taken.expect("runs").success());
    for _ in 0..50 {
        if shown.now.values().all(|(_, session)| session.has_ended()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!s.folders.is_shown(&s.accounts[0]));
    shown.update(&s.hub, &ids, &s.accounts);
    assert!(s.folders.is_shown(&s.accounts[0]));
}

#[tokio::test(flavor = "multi_thread")]
async fn it_shows_what_is_chosen_until_nothing_is() {
    let s = setup().await;
    // The choice of an account, as the window saves it.
    std::fs::create_dir_all(s.hub.folder()).expect("makes");
    let choose = |ids: &[&AccountId]| {
        let text = serde_json::to_vec(ids).expect("JSON");
        std::fs::write(s.hub.folder().join("folders.json"), text).expect("writes");
    };
    choose(&[&s.accounts[0].id]);
    let (hub, folders) = (Arc::clone(&s.hub), s.folders.clone());
    let serving = tokio::spawn(async move { serve(hub, &folders).await });
    let wait = async |account: &AccountInfo, on: bool| {
        for _ in 0..100 {
            if s.folders.is_shown(account) == on {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{on} not in time");
    };
    wait(&s.accounts[0], true).await;
    assert!(!s.folders.is_shown(&s.accounts[1]));
    // A second one ends at once.
    serve(Arc::clone(&s.hub), &s.folders).await.expect("ends");
    assert!(s.folders.is_shown(&s.accounts[0]));
    s.folders.choose(&s.accounts[1], true).await.expect("shows");
    wait(&s.accounts[1], true).await;
    s.folders
        .choose(&s.accounts[1], false)
        .await
        .expect("hides");
    s.folders
        .choose(&s.accounts[0], false)
        .await
        .expect("hides");
    serving.await.expect("ends").expect("ends well");
    assert!(s.folder.path().join("run/drive").exists());
}
