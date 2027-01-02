//! Real mounts of made-up files, used by real programs.

use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::process::Command;
use std::time::UNIX_EPOCH;

use accounts_client::{AccountId, Accounts, App};
use tokio::task::JoinHandle;

use super::*;
use crate::testing::{LONG, Samples, account, item};
use crate::{Content, DriveService, ItemId, Rule, Status};

/// Files of two accounts, and what is mounted of them.
struct Place {
    folder: tempfile::TempDir,
    hub: Arc<Hub>,
    transfers: Transfers,
    choices: Choices,
    kept: Kept,
    mounts: Mounts,
    files: Arc<Samples>,
    other: Arc<Samples>,
    task: Option<JoinHandle<Result<(), Problem>>>,
}

const ONE: &str = "id-one";

impl Place {
    fn new() -> Self {
        Self::patient(Duration::from_secs(20))
    }

    fn patient(patience: Duration) -> Self {
        Self::under(&std::env::temp_dir(), patience)
    }

    fn under(under: &Path, patience: Duration) -> Self {
        Self::slow(under, patience, Duration::from_millis(500))
    }

    fn slow(under: &Path, patience: Duration, delay: Duration) -> Self {
        let folder = tempfile::tempdir_in(under).expect("a folder");
        let accounts = Accounts::at(&folder.path().join("none"), App::Drive);
        let data = folder.path().join("data");
        let hub = Arc::new(Hub::new(accounts, data.clone()));
        let (files, other) = (Arc::new(Samples::default()), Arc::new(Samples::default()));
        hub.put(&AccountId(ONE.to_owned()), files.clone());
        hub.put(&AccountId("id-two".to_owned()), other.clone());
        let transfers = Transfers::new(Arc::clone(&hub));
        let (choices, kept) = (Choices::of(&data), Kept::of(&data));
        let ways = Ways {
            delay,
            patience,
            accounts: Some(vec![account("one"), account("two")]),
        };
        let mounts = Mounts::with(
            Arc::clone(&hub),
            transfers.clone(),
            choices.clone(),
            kept.clone(),
            ways,
        );
        Self {
            folder,
            hub,
            transfers,
            choices,
            kept,
            mounts,
            files,
            other,
            task: None,
        }
    }

    fn at(&self) -> PathBuf {
        self.folder.path().join("drive")
    }

    fn unsent(&self) -> PathBuf {
        self.hub.folder().join("unsent")
    }

    fn start(&mut self) {
        let mounts = self.mounts.clone();
        self.task = Some(tokio::spawn(async move { mounts.run().await }));
    }

    /// Mounts something, and waits until it is there.
    async fn mount(&mut self, what: Spot) -> PathBuf {
        let at = self.at();
        let mount = Mount {
            what,
            at: at.clone(),
        };
        self.choose(vec![mount.clone()]);
        if self.task.is_none() {
            self.start();
        }
        let state = self.state(&mount).await;
        assert_eq!(state, MountState::Shown);
        at
    }

    fn choose(&self, mounts: Vec<Mount>) {
        let chosen = self.choices.change(|chosen| {
            chosen.mounts = mounts;
            Ok(())
        });
        chosen.expect("keeps");
    }

    async fn state(&self, mount: &Mount) -> MountState {
        let mut states = self.mounts.states();
        let found = states.wait_for(|states| states.iter().any(|(one, _)| one == mount));
        let found = found.await.expect("goes on");
        let mut found = found.iter().filter(|(one, _)| one == mount);
        found.next().expect("is there").1.clone()
    }

    /// Mounts a folder with these files, whose content is their name.
    async fn with(&mut self, names: &[&str]) -> (PathBuf, ItemId, Vec<Item>) {
        let made = self.files.create_folder(&self.files.top(), "work").await;
        let work = made.expect("makes").id;
        let mut items = Vec::new();
        for name in names {
            items.push(add(&self.files, &work, name).await);
        }
        let spot = Spot::Item(AccountId(ONE.to_owned()), work.clone());
        (self.mount(spot).await, work, items)
    }

    async fn names(&self, folder: &ItemId) -> Vec<String> {
        let listed = self.files.list(folder).await.expect("lists");
        let mut names: Vec<String> = listed.into_iter().map(|item| item.name).collect();
        names.sort();
        names
    }

    fn content(&self, id: &ItemId) -> String {
        let added = self.files.added.lock().expect("is free");
        let found = added.iter().find(|(one, _)| one.id == *id);
        String::from_utf8(found.expect("is there").1.clone()).expect("is text")
    }

    async fn now(&self, id: &ItemId) -> Item {
        self.files.item(id).await.expect("is there")
    }

    fn trash(&self) -> Vec<ItemId> {
        self.files.left_trash.lock().expect("is free").clone()
    }

    /// Waits until nothing is left to upload.
    async fn uploaded(&self) {
        loop {
            let left = std::fs::read_dir(self.unsent()).map_or(0, Iterator::count);
            if left == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Ends it as a program does that is closed.
    async fn end(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
            let _ = task.await;
        }
    }
}

fn is_mounted(at: &Path) -> bool {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").expect("reads");
    let at = at.display().to_string();
    mounts
        .lines()
        .any(|line| line.split(' ').nth(4) == Some(&*at))
}

impl Drop for Place {
    /// Also when a test fails.
    fn drop(&mut self) {
        let Some(task) = self.task.take() else { return };
        task.abort();
        for _ in 0..500 {
            if task.is_finished() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

async fn add(files: &Samples, folder: &ItemId, name: &str) -> Item {
    let content = Content {
        reader: Box::new(std::io::Cursor::new(name.as_bytes().to_vec())),
        size: name.len() as u64,
        modified: UNIX_EPOCH,
        way: None,
    };
    files.upload(folder, name, content).await.expect("adds")
}

/// What a program does, which may wait for what this one answers.
async fn program<T: Send + 'static>(does: impl FnOnce() -> T + Send + 'static) -> T {
    let done = tokio::task::spawn_blocking(does);
    let done = tokio::time::timeout(Duration::from_secs(20), done).await;
    done.expect("is answered").expect("ends")
}

/// Runs a shell script in a folder, and returns what it says. In it, `no` is for
/// what must fail.
async fn sh(at: &Path, script: &str) -> String {
    const NO: &str = r#"no() { if "$@" 2>/dev/null; then echo "it worked: $*" >&2; exit 1; fi; }"#;
    let script = format!("{NO}\n{script}");
    let mut command = Command::new("sh");
    command.args(["-ec", &script]).current_dir(at);
    program(move || {
        let done = command.output().expect("runs");
        let error = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(done.status.success(), "{error}");
        String::from_utf8_lossy(&done.stdout).into_owned()
    })
    .await
}

/// No test waits for ever.
async fn timely(test: impl Future<Output = ()>) {
    let done = tokio::time::timeout(Duration::from_secs(60), test).await;
    done.expect("ends in time");
}

fn one() -> AccountId {
    AccountId(ONE.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_read() {
    timely(async {
        let mut place = Place::new();
        let (at, work, _) = place.with(&["a.txt", "b.txt"]).await;
        place
            .files
            .create_folder(&work, "sub")
            .await
            .expect("makes");
        assert_eq!(
            sh(&at, "ls; cat a.txt b.txt").await,
            "a.txt\nb.txt\nsub\na.txtb.txt"
        );
        assert_eq!(sh(&at, "stat -c '%s %U' a.txt; df . >&2").await, "5 root\n");
        // Two programs at once, each from its own place.
        let read = |from: u64| {
            let file = at.join("b.txt");
            program(move || {
                let mut file = File::open(file).expect("opens");
                file.seek(SeekFrom::Start(from)).expect("goes there");
                let mut text = String::new();
                file.read_to_string(&mut text).expect("reads");
                text
            })
        };
        let (all, end) = tokio::join!(read(0), read(2));
        assert_eq!((all.as_str(), end.as_str()), ("b.txt", "txt"));
        assert!(place.transfers.list().is_empty());
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_keeps_what_is_read() {
    timely(async {
        let mut place = Place::new();
        let (at, work, items) = place.with(&["a.txt", "b.txt"]).await;
        sh(&at, "cat a.txt").await;
        assert!(!place.kept.has(&one(), &items[0]));
        let set = place.choices.change(|chosen| {
            let spot = Spot::Item(one(), work.clone());
            chosen.rules.set(spot, Some(Rule::KeepAfterUse));
            Ok(())
        });
        set.expect("keeps");
        assert_eq!(sh(&at, "cat b.txt").await, "b.txt");
        assert!(place.kept.has(&one(), &items[1]));
        // From here on it is not asked for.
        place.files.added.lock().expect("is free")[2].1 = b"other".to_vec();
        assert_eq!(sh(&at, "cat b.txt").await, "b.txt");
        place.end().await;
    })
    .await;
}

/// However a program saves, the file stays the same one and has one version
/// more.
#[tokio::test(flavor = "multi_thread")]
async fn each_way_of_saving_makes_one_version() {
    timely(async {
        for (script, text) in [
            ("printf new > a.txt", "new"),
            ("printf new > a.txt.tmp; mv a.txt.tmp a.txt", "new"),
            (
                "printf new > .goutputstream-X; mv .goutputstream-X a.txt",
                "new",
            ),
            ("sed -i s/txt/new/ a.txt", "a.new"),
            ("printf ' more' >> a.txt", "a.txt more"),
            ("printf 1 > a.txt; printf 2 > a.txt; printf 3 > a.txt", "3"),
            ("(sleep .8; printf late) > a.txt", "late"),
            ("truncate -s 2 a.txt", "a."),
        ] {
            let mut place = Place::new();
            let (at, work, items) = place.with(&["a.txt"]).await;
            // Who reads it right after sees what was written.
            let read = sh(
                &at,
                &format!("{script}; cat a.txt; stat -c ' %s' a.txt; ls"),
            )
            .await;
            assert_eq!(read, format!("{text} {}\na.txt\n", text.len()), "{script}");
            place.uploaded().await;
            assert_eq!(place.content(&items[0].id), text, "{script}");
            let now = place.now(&items[0].id).await;
            assert_eq!(now.version.as_deref(), Some("2"), "{script}");
            assert_eq!(place.names(&work).await, ["a.txt"], "{script}");
            assert!(place.trash().is_empty(), "{script}");
            assert_eq!(sh(&at, "cat a.txt; ls").await, format!("{text}a.txt\n"));
            place.end().await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_may_rename_the_old_file_first() {
    timely(async {
        let mut place = Place::new();
        let (at, work, items) = place.with(&["a.txt"]).await;
        let read = sh(
            &at,
            "mv a.txt a.txt~; printf new > a.txt; rm a.txt~; cat a.txt; ls",
        )
        .await;
        assert_eq!(read, "newa.txt\n");
        place.uploaded().await;
        assert_eq!(place.names(&work).await, ["a.txt"]);
        assert_eq!(place.trash(), [items[0].id.clone()]);
        assert_eq!(sh(&at, "cat a.txt").await, "new");
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn new_files_and_folders_are_added() {
    timely(async {
        let mut place = Place::new();
        let (at, work, _) = place.with(&["a.txt"]).await;
        let from = place.folder.path().join("from");
        std::fs::create_dir(&from).expect("makes");
        let big: Vec<u8> = (0..3_000_000_u32).map(|n| n.to_le_bytes()[1]).collect();
        std::fs::write(from.join("big.bin"), &big).expect("writes");
        std::fs::write(from.join("empty"), "").expect("writes");
        sh(
            &at,
            "cp -rp ../from new; cmp ../from/big.bin new/big.bin; mkdir b",
        )
        .await;
        place.uploaded().await;
        assert_eq!(place.names(&work).await, ["a.txt", "b", "new"]);
        let listed = place.files.list(&work).await.expect("lists");
        let new = listed
            .iter()
            .find(|item| item.name == "new")
            .expect("is there");
        assert_eq!(place.names(&new.id).await, ["big.bin", "empty"]);
        assert!(
            place
                .files
                .added
                .lock()
                .expect("is free")
                .iter()
                .any(|(_, it)| *it == big)
        );
        sh(&at, "cmp ../from/big.bin new/big.bin; test -e new/empty").await;
        // Its own time came with it.
        let same = "test $(stat -c %Y ../from/big.bin) = $(stat -c %Y new/big.bin)";
        sh(&at, same).await;
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_deleted_is_in_the_trash() {
    timely(async {
        let mut place = Place::new();
        let (at, work, items) = place.with(&["a.txt", "b.txt"]).await;
        let sub = place
            .files
            .create_folder(&work, "sub")
            .await
            .expect("makes")
            .id;
        let inside = add(&place.files, &sub, "c.txt").await;
        // The listing from before doesn't have it.
        place.end().await;
        place.mount(Spot::Item(one(), work.clone())).await;
        sh(&at, "rm a.txt; no rmdir sub; test -e sub/c.txt").await;
        assert_eq!(place.trash(), [items[0].id.clone()]);
        sh(&at, "rm -r sub; no test -e sub").await;
        assert_eq!(place.trash(), [items[0].id.clone(), inside.id, sub]);
        // One that nobody uploaded yet leaves nothing behind.
        assert_eq!(sh(&at, "echo x > new.txt; rm new.txt; ls").await, "b.txt\n");
        place.uploaded().await;
        assert_eq!(place.names(&work).await, ["b.txt"]);
        // A program that has a deleted file open goes on.
        let text = sh(&at, "exec 3<b.txt; rm b.txt; cat <&3").await;
        assert_eq!(text, "b.txt");
        // A trash of the desktop's own would be lost.
        sh(&at, "no mkdir .Trash-1000").await;
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn things_get_other_names_and_folders() {
    timely(async {
        let mut place = Place::new();
        let (at, work, items) = place.with(&["a.txt", "b.txt", "c.txt"]).await;
        let number = "stat -c %i";
        let before = sh(&at, &format!("{number} a.txt")).await;
        let after = sh(&at, &format!("mv a.txt z.txt; {number} z.txt")).await;
        assert_eq!(before, after);
        assert_eq!(place.now(&items[0].id).await.name, "z.txt");
        sh(
            &at,
            "mkdir one two; mv z.txt one/y.txt; mv one two/three; cat two/three/y.txt",
        )
        .await;
        let moved = place.now(&items[0].id).await;
        assert_eq!(moved.name, "y.txt");
        let folder = place.now(&moved.parent.expect("is in one")).await;
        assert_eq!(folder.name, "three");
        // A file that is written goes with its folder.
        sh(
            &at,
            "echo x > two/new.txt; mv two/new.txt two/three/new2.txt",
        )
        .await;
        place.uploaded().await;
        assert_eq!(place.names(&folder.id).await, ["new2.txt", "y.txt"]);
        // One that is replaced goes to the trash, and is never just gone.
        sh(
            &at,
            "mv -n b.txt c.txt 2>/dev/null || true; test -e b.txt; mv b.txt c.txt; no test -e b.txt",
        )
        .await;
        assert_eq!(place.trash(), [items[2].id.clone()]);
        assert_eq!(place.now(&items[1].id).await.name, "c.txt");
        assert_eq!(sh(&at, "cat c.txt; ls").await, "b.txtc.txt\ntwo\n");
        assert_eq!(place.names(&work).await, ["c.txt", "two"]);
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_file_stays_here_and_goes_up_later() {
    timely(async {
        let mut place = Place::new();
        let (at, work, _) = place.with(&["a.txt"]).await;
        sh(&at, "printf mine > refused.txt").await;
        let failed = |transfers: Transfers| async move {
            let mut changed = transfers.watch();
            loop {
                let listed = transfers.list();
                if let Some(one) = listed
                    .iter()
                    .find(|one| matches!(one.status, Status::Failed(_)))
                {
                    return one.clone();
                }
                changed.changed().await.expect("goes on");
            }
        };
        let transfer = failed(place.transfers.clone()).await;
        assert_eq!(
            transfer.status,
            Status::Failed(Problem::from(app_core::Problem::Full))
        );
        assert_eq!(
            sh(&at, "cat refused.txt; ls").await,
            "minea.txt\nrefused.txt\n"
        );
        let unsent = place.unsent();
        let files = || {
            let homes = std::fs::read_dir(&unsent).expect("lists").flatten();
            homes
                .map(|home| home.path().join("refused.txt"))
                .find(|file| file.exists())
        };
        let file = files().expect("is there");
        assert_eq!(std::fs::read(&file).expect("reads"), b"mine");
        let mode = |path: &Path| path.metadata().expect("is there").permissions().mode() & 0o777;
        assert_eq!(
            (mode(&file), mode(file.parent().expect("is in one"))),
            (0o600, 0o700)
        );
        // The next start tries it again, and it is refused again.
        place.end().await;
        assert!(files().is_some() && !at.exists());
        let before = place.transfers.list().len();
        let at = place.mount(Spot::Item(one(), work.clone())).await;
        assert_eq!(sh(&at, "cat refused.txt").await, "mine");
        while place.transfers.list().len() == before {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // Under another name it is welcome.
        sh(&at, "mv refused.txt fine.txt").await;
        place.uploaded().await;
        assert_eq!(place.names(&work).await, ["a.txt", "fine.txt"]);
        assert_eq!(sh(&at, "cat fine.txt").await, "mine");
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_left_is_uploaded_at_the_next_start() {
    timely(async {
        let (under, long) = (std::env::temp_dir(), Duration::from_secs(20));
        let mut place = Place::slow(&under, long, long);
        let (at, work, items) = place.with(&["a.txt"]).await;
        sh(
            &at,
            "printf new > a.txt; printf other > b.txt; echo x > x.swp",
        )
        .await;
        place.end().await;
        assert_eq!(place.content(&items[0].id), "a.txt");
        // A folder, a file and a note for each. The one for a moment went with the
        // mount.
        let left = std::fs::read_dir(place.unsent()).expect("lists");
        assert_eq!(left.count(), 6);
        // Nothing has to be mounted for it.
        place.choose(Vec::new());
        place.start();
        place.uploaded().await;
        assert_eq!(place.content(&items[0].id), "new");
        assert_eq!(place.names(&work).await, ["a.txt", "b.txt"]);
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_during_an_upload_counts_last() {
    timely(async {
        let mut place = Place::new();
        let (at, work, _) = place.with(&[]).await;
        sh(&at, "printf first > slow.txt").await;
        while place.transfers.list().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(
            sh(&at, "printf second > slow.txt; cat slow.txt").await,
            "second"
        );
        place.uploaded().await;
        let listed = place.files.list(&work).await.expect("lists");
        assert_eq!(listed.len(), 1);
        assert_eq!(place.content(&listed[0].id), "second");
        assert_eq!(sh(&at, "cat slow.txt").await, "second");
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn some_files_stay_on_this_computer() {
    timely(async {
        let mut place = Place::new();
        let (at, work, _) = place.with(&["a.txt"]).await;
        let names = ".~lock.a.txt# a.txt.swp .directory 4913 x.part a.kate-swp";
        sh(
            &at,
            &format!("for n in {names}; do echo x > $n; cat $n; done"),
        )
        .await;
        // One that gets its real name is a file like any other.
        sh(&at, "mv x.part x.txt").await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        while place.names(&work).await != ["a.txt", "x.txt"] {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(sh(&at, "ls | wc -l").await.trim(), "5");
        place.end().await;
        assert_eq!(place.names(&work).await, ["a.txt", "x.txt"]);
        place.uploaded().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_has_a_folder_for_each_account() {
    timely(async {
        let mut place = Place::new();
        add(&place.files, &place.files.top(), "mine.txt").await;
        add(&place.other, &place.other.top(), "other.txt").await;
        let at = place.mount(Spot::Everything).await;
        let listed = sh(&at, "ls").await;
        let [one, two] = ["one", "two"].map(|name| {
            let account = account(name);
            format!("{} ({})", account.email, account.service.name())
        });
        assert_eq!(listed, format!("{one}\n{two}\n"));
        let (one, two) = (format!("'{one}'"), format!("'{two}'"));
        // Online documents are no files.
        sh(
            &at,
            &format!("test -e {one}/notes.txt; no test -e {one}/Plans"),
        )
        .await;
        sh(&at, &format!("no mkdir x; no rmdir {one}")).await;
        // `mv` copies it itself from one account to the other.
        sh(
            &at,
            &format!("mv {one}/mine.txt {two}/; cat {two}/mine.txt"),
        )
        .await;
        place.uploaded().await;
        assert_eq!(place.trash().len(), 1);
        let other = place.other.list(&place.other.top()).await.expect("lists");
        assert!(other.iter().any(|item| item.name == "mine.txt"));
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_mounted_by_itself() {
    timely(async {
        let mut place = Place::new();
        let item = add(&place.files, &place.files.top(), "a.txt").await;
        let at = place.mount(Spot::Item(one(), item.id.clone())).await;
        assert!(at.is_file());
        let under = place.folder.path().to_owned();
        assert_eq!(
            sh(&under, "cat drive; printf new > drive; cat drive").await,
            "a.txtnew"
        );
        place.uploaded().await;
        assert_eq!(place.content(&item.id), "new");
        assert_eq!(
            sh(&under, "cat drive; printf ' more' >> drive").await,
            "new"
        );
        place.uploaded().await;
        assert_eq!(place.content(&item.id), "new more");
        sh(&under, "echo x > other; no mv -f other drive; cat drive").await;
        place.end().await;
        assert!(!at.exists());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_that_never_ends_holds_up_nobody() {
    timely(async {
        let mut place = Place::patient(Duration::from_secs(3));
        let small = add(&place.files, &place.files.top(), "a.txt").await;
        let at = place.mount(Spot::Account(one())).await;
        let long = at.join(LONG);
        let slow = tokio::task::spawn_blocking(move || {
            let file = File::open(long).expect("opens");
            // What is there is given, and for the rest there is an end to it.
            let mut start = [0; 6];
            file.read_exact_at(&mut start, 0).expect("reads");
            assert_eq!(&start, b"A line");
            let mut bytes = [0; 100];
            file.read_exact_at(&mut bytes, 1_000_000)
                .expect_err("fails")
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!slow.is_finished());
        sh(&at, "cat a.txt; printf new > a.txt; ls").await;
        place.uploaded().await;
        assert_eq!(place.content(&small.id), "new");
        assert!(!slow.is_finished());
        let error = slow.await.expect("ends");
        let unreachable = nix::errno::Errno::EHOSTUNREACH as i32;
        assert!(matches!(error.raw_os_error(), Some(code) if code == unreachable || code == 5));
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_size_never_makes_a_part_look_whole() {
    timely(async {
        for (told, is_read) in [(700_000, true), (2, false)] {
            let mut place = Place::new();
            let top = place.files.top();
            add(&place.files, &top, "a.txt").await;
            place.files.added.lock().expect("is free")[0].0.size = Some(told);
            let at = place.mount(Spot::Account(one())).await.join("a.txt");
            program(move || {
                let first = std::fs::read(&at);
                if is_read {
                    assert_eq!(first.expect("reads"), b"a.txt");
                } else {
                    assert!(first.is_err());
                }
                assert_eq!(std::fs::read(&at).expect("reads"), b"a.txt");
                assert_eq!(at.metadata().expect("is there").len(), 5);
            })
            .await;
            place.end().await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn names_that_an_upload_could_mix_up_are_only_read() {
    timely(async {
        let mut place = Place::new();
        let (_, work, _) = place.with(&["a.txt", "A.txt"]).await;
        place.end().await;
        for name in ["same", "same", "x/y"] {
            let mut one = item(name, Kind::File);
            let mut added = place.files.added.lock().expect("is free");
            one.id = ItemId::new("added", &added.len().to_string());
            one.parent = Some(work.clone());
            added.push((one, name.as_bytes().to_vec()));
        }
        let at = place.mount(Spot::Item(one(), work.clone())).await;
        let listed = sh(&at, "LC_ALL=C ls").await;
        assert_eq!(listed, "A.txt\na (2).txt\nsame\nsame (2)\nx_y\n");
        sh(
            &at,
            "for n in same 'same (2)' x_y; do no cp /etc/hostname \"$n\"; done",
        )
        .await;
        // This one goes to the file it is, whatever it is called here.
        sh(&at, "printf new > 'a (2).txt'").await;
        place.uploaded().await;
        assert_eq!(
            place.names(&work).await,
            ["A.txt", "a.txt", "same", "same", "x/y"]
        );
        place.end().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mounts_come_and_go_with_the_choices() {
    timely(async {
        let mut place = Place::new();
        let at = place.mount(Spot::Account(one())).await;
        assert!(is_mounted(&at));
        let full = place.folder.path().join("full");
        std::fs::create_dir(&full).expect("makes");
        std::fs::write(full.join("mine"), "mine").expect("writes");
        let empty = place.folder.path().join("empty");
        std::fs::create_dir(&empty).expect("makes");
        let mounts = [&full, &empty].map(|at| Mount {
            what: Spot::Everything,
            at: at.clone(),
        });
        place.choose(mounts.to_vec());
        let MountState::Problem(problem) = place.state(&mounts[0]).await else {
            panic!("it is never mounted over something");
        };
        assert!(problem.to_string().contains("There is something in"));
        assert_eq!(place.state(&mounts[1]).await, MountState::Shown);
        // The folder that was made for the first one is gone.
        assert!(!at.exists() && !is_mounted(&at));
        // Another process waits, and knows how they are doing.
        let waiting = Mounts::new(
            Arc::clone(&place.hub),
            place.transfers.clone(),
            place.choices.clone(),
            place.kept.clone(),
        );
        let mut states = waiting.states();
        let task = tokio::spawn(async move { waiting.run().await });
        let told = states
            .wait_for(|states| states.len() == 2)
            .await
            .expect("goes on")
            .clone();
        assert!(matches!(told[0].1, MountState::Problem(_)));
        assert_eq!(told[1].1, MountState::Shown);
        task.abort();
        let _ = task.await;
        place.end().await;
        // One that was there stays.
        assert!(empty.exists() && !is_mounted(&empty));
        assert_eq!(std::fs::read(full.join("mine")).expect("reads"), b"mine");
    })
    .await;
}

/// Not a test by itself: what [`a_crash_leaves_no_mount`] kills.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "another test starts it"]
async fn shows_until_it_is_killed() {
    let Some(under) = std::env::var_os("DRIVE_TEST_UNDER") else {
        return;
    };
    let mut place = Place::under(Path::new(&under), Duration::from_secs(20));
    let at = place.mount(Spot::Account(one())).await;
    sh(&at, "printf mine > mine.txt").await;
    std::fs::write(place.folder.path().join("ready"), "").expect("writes");
    std::future::pending::<()>().await;
}

#[test]
fn a_crash_leaves_no_mount() {
    let wait = |what: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !what() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "takes too long"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    for has_helper in [true, false] {
        let under = tempfile::tempdir().expect("a folder");
        let mut child = Command::new(std::env::current_exe().expect("is known"))
            .args(["--ignored", "--exact"])
            .arg("mounted::tests::shows_until_it_is_killed")
            .env("DRIVE_TEST_UNDER", under.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("starts");
        let place = || {
            let mut entries = std::fs::read_dir(under.path()).expect("lists").flatten();
            entries.next().map(|entry| entry.path())
        };
        wait(&|| place().is_some_and(|place| place.join("ready").exists()));
        let at = place().expect("is there").join("drive");
        assert!(is_mounted(&at));
        if !has_helper {
            let helper = Command::new("pkill")
                .args(["-KILL", "-P", &child.id().to_string()])
                .status();
            assert!(helper.expect("runs").success());
        }
        child.kill().expect("is killed");
        child.wait().expect("ends");
        if has_helper {
            wait(&|| !is_mounted(&at) && !at.exists());
        } else {
            // Any other program of ours that starts now may do it, too.
            place::clean();
            assert!(!is_mounted(&at) && at.exists());
        }
    }
}

#[test]
fn files_for_a_moment_are_known_by_their_names() {
    let is = drafts::is_for_a_moment;
    for name in [
        ".~lock.a.odt#",
        ".a.swp",
        ".goutputstream-X",
        "a.part",
        ".a.kate-swp",
    ] {
        assert!(is(name), "{name}");
    }
    for name in ["a.txt", "a.txt~", "part", "a.lock", "directory", "49130"] {
        assert!(!is(name), "{name}");
    }
}
