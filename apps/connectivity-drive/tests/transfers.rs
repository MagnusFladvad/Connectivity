//! Uploads, downloads and copies.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{Setup, sign_in};
use connectivity_drive::{IfTaken, Job, Problem, Status, Transfer};
use proton_fake::Fault;

fn write(folder: &Path, name: &str, text: &[u8]) -> std::path::PathBuf {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("makes");
    std::fs::write(&path, text).expect("writes");
    path
}

impl Setup {
    fn upload(&self, from: &Path, if_taken: IfTaken) -> Job {
        Job::Upload {
            from: from.to_owned(),
            account: self.account.clone(),
            folder: self.files.top(),
            if_taken,
        }
    }

    async fn over(&self, id: u64) -> Transfer {
        let wait = self.transfers.wait(id);
        tokio::time::timeout(Duration::from_secs(30), wait)
            .await
            .expect("ends")
            .expect("is known")
    }

    async fn run(&self, job: Job) -> Transfer {
        self.over(self.transfers.start(job)).await
    }

    /// A folder on this computer.
    fn place(&self, name: &str) -> std::path::PathBuf {
        let path = self.folder.path().join(name);
        std::fs::create_dir_all(&path).expect("makes");
        path
    }
}

#[tokio::test]
async fn a_folder_goes_up_and_comes_down_again() {
    let s = Setup::new().await;
    let here = s.place("here");
    write(&here, "Trip/plan.txt", b"plan");
    write(&here, "Trip/Pictures/a.jpg", &vec![7; 300_000]);
    std::fs::create_dir(here.join("Trip/Empty")).expect("makes");
    std::os::unix::fs::symlink(&here, here.join("Trip/loop")).expect("links");
    let up = s.run(s.upload(&here.join("Trip"), IfTaken::Ask)).await;
    assert_eq!((up.status.clone(), up.percent()), (Status::Done, 100));
    assert_eq!(
        (up.name.as_str(), up.done, up.total),
        ("Trip", 300_004, 300_004)
    );

    let trip = s.files.list(&s.files.top()).await.expect("lists").remove(0);
    assert_eq!(s.names(&trip.id).await, ["Empty", "Pictures", "plan.txt"]);

    let down = |to: &Path| Job::Download {
        account: s.account.clone(),
        item: trip.clone(),
        version: None,
        to: to.to_owned(),
    };
    let there = s.place("there");
    let first = s.run(down(&there)).await;
    assert_eq!(first.status, Status::Done);
    assert_eq!(first.result, Some(there.join("Trip")));
    assert_eq!(
        std::fs::read(there.join("Trip/plan.txt")).expect("is there"),
        b"plan"
    );
    let picture = there.join("Trip/Pictures/a.jpg");
    assert_eq!(std::fs::read(&picture).expect("is there").len(), 300_000);
    let changed = |path: &Path| {
        path.metadata()
            .and_then(|m| m.modified())
            .expect("has a time")
    };
    let apart =
        changed(&here.join("Trip/plan.txt")).duration_since(changed(&there.join("Trip/plan.txt")));
    assert!(
        apart.expect("not later") < Duration::from_secs(1),
        "the time is kept"
    );
    // Nothing is replaced, and nothing half done is left.
    let second = s.run(down(&there)).await;
    assert_eq!(second.result, Some(there.join("Trip (2)")));
    assert_eq!(
        std::fs::read_dir(there.join("Trip"))
            .expect("reads")
            .count(),
        3
    );
}

#[tokio::test]
async fn a_taken_name_is_the_users_choice() {
    let s = Setup::new().await;
    let here = s.place("here");
    let file = write(&here, "a.txt", b"new");
    s.file(&s.files.top(), "a.txt", "old").await;

    let id = s.transfers.start(s.upload(&file, IfTaken::Ask));
    let asked = s.over(id).await;
    assert!(
        matches!(asked.status, Status::Failed(Problem::NameTaken { .. })),
        "{asked:?}"
    );
    s.transfers.try_again(id, Some(IfTaken::KeepBoth));
    assert_eq!(s.over(id).await.status, Status::Done);
    assert_eq!(s.names(&s.files.top()).await, ["a (2).txt", "a.txt"]);

    assert_eq!(
        s.run(s.upload(&file, IfTaken::Skip)).await.status,
        Status::Done
    );
    let old = s.files.list(&s.files.top()).await.expect("lists");
    let old = old
        .into_iter()
        .find(|item| item.name == "a.txt")
        .expect("is there");
    assert_eq!(s.text(&old.id).await, "old");
    assert_eq!(
        s.run(s.upload(&file, IfTaken::Replace)).await.status,
        Status::Done
    );
    assert_eq!(s.text(&old.id).await, "new");
    assert_eq!(s.files.versions(&old.id).await.expect("lists").len(), 2);

    // Gone from the list once it is no longer interesting.
    s.transfers.clear();
    assert!(s.transfers.list().is_empty());
}

#[tokio::test]
async fn what_fails_in_a_folder_is_tried_again_alone() {
    let s = Setup::new().await;
    let here = s.place("here");
    for name in ["Box/a.txt", "Box/b.txt", "Box/c.txt"] {
        write(&here, name, name.as_bytes());
    }
    s.fake.inject(Fault::ApiError {
        path: "files/small".to_owned(),
        status: 422,
        code: 2011,
    });
    let id = s.transfers.start(s.upload(&here.join("Box"), IfTaken::Ask));
    assert!(matches!(s.over(id).await.status, Status::Failed(_)));
    let folder = s.files.list(&s.files.top()).await.expect("lists").remove(0);
    assert_eq!(s.names(&folder.id).await.len(), 2, "the others went on");
    s.fake.clear_requests();
    s.transfers.try_again(id, None);
    assert_eq!(s.over(id).await.status, Status::Done);
    assert_eq!(s.names(&folder.id).await, ["a.txt", "b.txt", "c.txt"]);
    assert_eq!(
        s.fake.requests_to("files/small").len(),
        1,
        "only what was missing"
    );
}

#[tokio::test]
async fn a_transfer_is_paused_and_cancelled() {
    let s = Setup::new().await;
    let big = vec![1; 9 * 1024 * 1024];
    let file = write(&s.place("here"), "big.bin", &big);
    let id = s.transfers.start(s.upload(&file, IfTaken::Ask));
    s.transfers.pause(id, true);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let held = s.transfers.list().remove(0);
    assert_eq!(held.status, Status::Paused);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(s.transfers.list()[0].done, held.done, "nothing moves");
    s.transfers.pause(id, false);
    assert_eq!(s.over(id).await.status, Status::Done);

    let item = s.files.list(&s.files.top()).await.expect("lists").remove(0);
    let there = s.place("there");
    s.fake.inject(Fault::Delay {
        path: "storage".to_owned(),
        millis: 5_000,
    });
    let id = s.transfers.start(Job::Download {
        account: s.account.clone(),
        item,
        version: None,
        to: there.clone(),
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    s.transfers.cancel(id);
    assert_eq!(s.over(id).await.status, Status::Cancelled);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        std::fs::read_dir(&there).expect("reads").count(),
        0,
        "nothing is left"
    );
    s.transfers.try_again(id, None);
    assert_eq!(s.over(id).await.status, Status::Done);
    assert_eq!(std::fs::read(there.join("big.bin")).expect("is there"), big);
}

#[tokio::test]
async fn copies_go_to_other_folders_and_accounts() {
    let s = Setup::new().await;
    let top = s.files.top();
    let from = s.files.create_folder(&top, "From").await.expect("makes");
    let to = s.files.create_folder(&top, "To").await.expect("makes");
    let file = s.file(&from.id, "a.txt", "text").await;
    let copy = |item, to_account: &_, folder: &_, then_trash| Job::Copy {
        account: s.account.clone(),
        item,
        to: Clone::clone(to_account),
        folder: Clone::clone(folder),
        if_taken: IfTaken::Ask,
        then_trash,
    };
    // Beside itself it gets a number.
    let beside = s.run(copy(file.clone(), &s.account, &from.id, false)).await;
    assert_eq!(beside.status, Status::Done);
    assert_eq!(s.names(&from.id).await, ["a (2).txt", "a.txt"]);
    // A folder into itself ends.
    let itself = s.run(copy(from.clone(), &s.account, &from.id, false)).await;
    assert_eq!(itself.status, Status::Done);
    assert_eq!(s.names(&from.id).await, ["From", "a (2).txt", "a.txt"]);

    s.fake.set_user_id("user-2");
    let second = sign_in(&s.fake, &s.service).await;
    s.fake.clear_requests();
    let moved = s.run(copy(from.clone(), &second, &to.id, true)).await;
    assert_eq!(moved.status, Status::Done);
    let landed = s.files.list(&to.id).await.expect("lists").remove(0);
    assert_eq!(s.names(&landed.id).await, ["From", "a (2).txt", "a.txt"]);
    assert!(
        s.fake.requests_to("/copy").is_empty(),
        "accounts don't see each other"
    );
    assert_eq!(s.names(&top).await, ["To"], "the original is in the trash");
    assert_eq!(s.files.trashed().await.expect("lists").len(), 1);

    // Something left behind: the original stays.
    let more = s.files.list(&landed.id).await.expect("lists");
    let one = more
        .into_iter()
        .find(|item| item.name == "a.txt")
        .expect("is there");
    s.file(&to.id, "a.txt", "taken").await;
    let refused = s.run(copy(one, &second, &to.id, true)).await;
    assert!(matches!(
        refused.status,
        Status::Failed(Problem::NameTaken { .. })
    ));
    assert_eq!(s.names(&landed.id).await.len(), 3);
}
