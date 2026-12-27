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
        hub.put(&account.id, Arc::new(Samples::default()));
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
async fn an_accounts_files_can_be_read_and_not_changed() {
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
        assert!(std::fs::write(folder.join("notes.txt"), "x").is_err());
        assert!(std::fs::remove_file(folder.join("notes.txt")).is_err());
        assert!(std::fs::rename(folder.join("notes.txt"), folder.join("x")).is_err());
        assert!(std::fs::remove_dir(folder.join("Documents")).is_err());
        // Desktops ask how much room there is, and leave files of their own.
        let room = nix::sys::statvfs::statvfs(&folder).expect("answers");
        assert_eq!(room.blocks_free() * room.fragment_size() / 10_000_000, 349);
        assert!(std::fs::write(folder.join(".directory"), "x").is_err());
        assert!(std::fs::create_dir(folder.join(".Trash-1000")).is_err());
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
async fn files_and_folders_can_be_added() {
    let s = setup().await;
    let samples = Arc::new(Samples::default());
    s.hub.put(&s.accounts[0].id, samples.clone());
    let mut shown = Shown {
        under: s.folders.under().to_owned(),
        now: HashMap::new(),
    };
    shown.update(&s.hub, &[s.accounts[0].id.clone()], &s.accounts);
    let folder = s.folders.place(&s.accounts[0]);
    let from = s.folder.path().join("from");
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    program(move || {
        std::fs::create_dir(&from).expect("makes");
        let big: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(from.join("big.bin"), &big).expect("writes");
        let file = std::fs::File::open(from.join("big.bin")).expect("opens");
        file.set_modified(old).expect("dates");

        // As a file manager copies a folder with a file, with its date.
        std::fs::create_dir(folder.join("Trip")).expect("makes a folder");
        let copied = std::process::Command::new("cp")
            .arg("-p")
            .arg(from.join("big.bin"))
            .arg(folder.join("Trip"))
            .status();
        assert!(copied.expect("runs").success());
        let there = folder.join("Trip/big.bin").metadata().expect("is there");
        assert_eq!(there.len(), 3_000_000);
        assert_eq!(there.modified().expect("a date"), old);

        std::fs::write(folder.join("empty"), "").expect("adds");
        // As file managers copy from the network, and as they replace a file.
        std::fs::write(folder.join("trip.txt.part"), "By train").expect("adds");
        std::fs::rename(folder.join("trip.txt.part"), folder.join("trip.txt")).expect("renames");
        assert!(std::fs::write(folder.join("budget.ods.part"), "x").is_err());
        // The program is told that it did not work.
        std::fs::write(from.join("refused"), "x").expect("writes");
        let refused = std::process::Command::new("cp")
            .arg(from.join("refused"))
            .arg(&folder)
            .output();
        assert!(!refused.expect("runs").status.success());
        // A copy that was cancelled: its program takes it away, or is stopped.
        std::fs::write(folder.join("half"), "x").expect("adds");
        std::fs::remove_file(folder.join("half")).expect("takes away");
        let mut stopped = std::process::Command::new("sh")
            .args(["-c", "exec cat > stopped"])
            .current_dir(&folder)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("runs");
        let mut to = stopped.stdin.take().expect("is piped");
        std::io::Write::write_all(&mut to, b"half").expect("writes");
        let written = || {
            folder
                .join("stopped")
                .metadata()
                .is_ok_and(|a| a.len() == 4)
        };
        while !written() {
            std::thread::sleep(Duration::from_millis(10));
        }
        stopped.kill().expect("stops");
        stopped.wait().expect("ends");
    })
    .await;
    // The empty one is added a moment after it is closed.
    for _ in 0..100 {
        if samples.added.lock().expect("no panic").len() == 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let added = samples.added.lock().expect("no panic");
    let mut names: Vec<&str> = added.iter().map(|(one, _)| &*one.name).collect();
    // The empty one comes when it wants.
    names[2..].sort_unstable();
    assert_eq!(names, ["Trip", "big.bin", "empty", "trip.txt"]);
    assert_eq!(added[1].0.parent.as_ref(), Some(&added[0].0.id));
    assert_eq!(added[1].0.changed, 1_700_000_000);
    assert!(
        added[1]
            .1
            .iter()
            .zip(0_u32..)
            .all(|(b, n)| u32::from(*b) == n % 251)
    );
    drop(added);
    // Nothing waits on the disk by a name.
    let waiting = std::fs::read_dir(s.hub.folder().join("adding")).expect("lists");
    assert_eq!(waiting.count(), 0);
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
