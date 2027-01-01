//! Drive against the real Proton, on the test account (`docs/testing.md`).
//! Each test works in a folder of its own, which is deleted afterwards.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use std::collections::BTreeSet;
use std::time::{Duration, UNIX_EPOCH};

use accounts_client::App;
use proton_api::LinkId;
use proton_drive::{
    BLOCK_SIZE, ComputerSystem, Drive, DriveError, FileContent, Listing, Node, Resume,
};
use proton_testkit::{Maker, TestAccount, in_test_folder};
use sha1::{Digest, Sha1};

fn bytes(size: usize) -> Vec<u8> {
    (0..size)
        .map(|at| u8::try_from((at * 31 + at / 251) % 256).expect("a byte"))
        .collect()
}

fn content(data: &[u8]) -> FileContent<&[u8]> {
    FileContent {
        reader: data,
        size: data.len() as u64,
        modified: UNIX_EPOCH + Duration::from_secs(1_761_136_496),
        way: None,
    }
}

fn names(listing: &Listing) -> BTreeSet<&str> {
    listing
        .nodes
        .iter()
        .map(|node| node.name.as_str())
        .collect()
}

async fn load(drive: &Drive, id: &LinkId) -> Node {
    let listing = drive.load_nodes(std::slice::from_ref(id)).await;
    let mut nodes = listing.expect("loads").nodes;
    nodes.pop().expect("it is there")
}

async fn read(drive: &Drive, file: &Node) -> Vec<u8> {
    let mut data = Vec::new();
    let report = drive.download(file, &mut data).await.expect("downloads");
    assert!(report.verification.is_valid(), "the signature checks out");
    data
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn folders_are_made_listed_and_named_once() {
    in_test_folder(async |drive, folder| {
        let made = drive.create_folder(folder, "Bilder æøå").await;
        let made = made.expect("makes");
        let listing = drive.list_folder(folder).await.expect("lists");
        assert_eq!(names(&listing), BTreeSet::from(["Bilder æøå"]));
        assert!(listing.undecryptable.is_empty());
        let node = &listing.nodes[0];
        assert_eq!(node.link_id, made.link_id);
        assert!(node.is_folder());
        assert!(node.name_verified.is_valid() && node.key_verified.is_valid());

        let taken = drive.create_folder(folder, "Bilder æøå").await;
        assert!(
            matches!(&taken, Err(DriveError::NameTaken { existing: Some(id) }) if *id == made.link_id),
            "{taken:?}"
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_of_every_size_come_back_the_same() {
    in_test_folder(async |drive, folder| {
        // Empty, small (one call), one block, and several blocks.
        for size in [0, 22, 300_000, BLOCK_SIZE + 12_345] {
            let data = bytes(size);
            let name = format!("{size}.bin");
            let made = drive.upload_file(folder, &name, content(&data)).await;
            let made = made.expect("uploads");
            let file = load(drive, &made.link_id).await;
            assert_eq!(file.name, name);
            assert_eq!(file.size(), size as u64);
            let revision = file.revision.as_ref().expect("a file");
            assert_eq!(revision.modification_time, Some(1_761_136_496));
            assert!(read(drive, &file).await == data, "{size} bytes changed");
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_download_goes_on_where_it_stopped() {
    in_test_folder(async |drive, folder| {
        let data = bytes(BLOCK_SIZE + 5_000);
        let made = drive.upload_file(folder, "big.bin", content(&data)).await;
        let file = load(drive, &made.expect("uploads").link_id).await;
        let mut sha1 = Sha1::new();
        sha1.update(&data[..BLOCK_SIZE]);
        let resume = Resume {
            blocks: 1,
            bytes: BLOCK_SIZE as u64,
            sha1,
        };
        let mut rest = Vec::new();
        let report = drive.download_from(&file, &mut rest, Some(resume)).await;
        assert_eq!(report.expect("goes on").size, data.len() as u64);
        assert!(rest == data[BLOCK_SIZE..], "the rest is different");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn items_are_renamed_moved_and_copied() {
    in_test_folder(async |drive, folder| {
        let target = drive.create_folder(folder, "Target").await.expect("makes");
        let made = drive.upload_file(folder, "a.txt", content(b"hello")).await;
        let id = made.expect("uploads").link_id;

        drive.rename(&id, "b.txt").await.expect("renames");
        assert_eq!(load(drive, &id).await.name, "b.txt");

        let moved = drive.move_nodes(std::slice::from_ref(&id), &target.link_id);
        for item in moved.await.expect("answers") {
            item.result.expect("moves");
        }
        let there = drive.list_folder(&target.link_id).await.expect("lists");
        assert_eq!(names(&there), BTreeSet::from(["b.txt"]));
        assert_eq!(read(drive, &there.nodes[0]).await, b"hello");

        let copy = drive.copy_file(&id, folder, "copy.txt").await;
        let copy = load(drive, &copy.expect("copies").link_id).await;
        assert_eq!(read(drive, &copy).await, b"hello");
        let here = drive.list_folder(folder).await.expect("lists");
        assert_eq!(names(&here), BTreeSet::from(["Target", "copy.txt"]));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_older_version_can_be_read_and_restored() {
    in_test_folder(async |drive, folder| {
        let made = drive
            .upload_file(folder, "notes.txt", content(b"first"))
            .await;
        let made = made.expect("uploads");
        let id = &made.link_id;
        let first = &made.revision.as_ref().expect("a file").id;
        drive
            .upload_revision(id, first, content(b"the second"))
            .await
            .expect("uploads a version");

        let versions = drive.versions(id).await.expect("lists");
        assert_eq!(versions.len(), 2);
        let older = versions.iter().find(|version| !version.current);
        let older = older.expect("an older version");
        let mut file = load(drive, id).await;
        assert_eq!(read(drive, &file).await, b"the second");
        file.revision = Some(older.revision.clone());
        assert_eq!(read(drive, &file).await, b"first");

        drive
            .restore_version(id, &older.revision.id)
            .await
            .expect("restores");
        assert_eq!(read(drive, &load(drive, id).await).await, b"first");
        let versions = drive.versions(id).await.expect("lists");
        let mut kept = versions.iter().filter(|version| !version.current);
        let second = kept.any(|version| version.revision.size == Some(10));
        assert!(second, "what it held is an older version now");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_trash_gives_back_and_deletes_only_what_is_named() {
    in_test_folder(async |drive, folder| {
        let mut ids = Vec::new();
        for name in ["back", "gone", "stays"] {
            let made = drive.create_folder(folder, name).await.expect("makes");
            ids.push(made.link_id);
        }
        for item in drive.trash(&ids[..2]).await.expect("answers") {
            item.result.expect("goes to the trash");
        }
        let left = drive.list_folder(folder).await.expect("lists");
        assert_eq!(names(&left), BTreeSet::from(["stays"]));

        for item in drive.restore(&ids[..1]).await.expect("answers") {
            item.result.expect("comes back");
        }
        for item in drive.delete_from_trash(&ids[1..2]).await.expect("answers") {
            item.result.expect("is deleted");
        }
        // What is not in the trash can't be deleted this way.
        let refused = drive.delete_from_trash(&ids[2..]).await.expect("answers");
        assert!(refused.iter().all(|item| item.result.is_err()));
        let left = drive.list_folder(folder).await.expect("lists");
        assert_eq!(names(&left), BTreeSet::from(["back", "stays"]));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_computer_is_listed_renamed_and_removed() {
    let account = TestAccount::find(App::Drive).await;
    let drive = account.drive().await;
    let maker = Maker::new(&account).await;
    let name = format!("Connectivity test {:08x}", rand::random::<u32>());
    maker
        .with_computer(&name, async |id| {
            let find = async || {
                let listed = drive.computers().await.expect("lists");
                listed.into_iter().find(|computer| computer.id == id)
            };
            let computer = find().await.expect("it is listed");
            assert_eq!(computer.name, name);
            assert_eq!(computer.system, ComputerSystem::Linux);
            let folder = drive.create_folder(&computer.root, "Documents").await;
            folder.expect("makes a folder in it");
            let inside = drive.list_folder(&computer.root).await.expect("lists");
            assert_eq!(names(&inside), BTreeSet::from(["Documents"]));
            let new = format!("{name} renamed");
            let renamed = drive.rename_computer(&computer, &new).await;
            renamed.expect("renames");
            assert_eq!(find().await.expect("it is listed").name, new);
            drive.remove_computer(&computer).await.expect("removes");
            assert!(find().await.is_none());
        })
        .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_thumbnail_is_read() {
    let account = TestAccount::find(App::Drive).await;
    let maker = Maker::new(&account).await;
    in_test_folder(async |drive, folder| {
        maker.picture(folder, "a.png", b"large", b"small").await;
        let file = drive.list_folder(folder).await.expect("lists").nodes;
        let thumbnail = drive.thumbnail(&file[0]).await.expect("reads");
        assert_eq!(thumbnail.as_deref(), Some(&b"small"[..]));
        // The manifest covers the thumbnail too.
        assert_eq!(read(drive, &file[0]).await, b"large");
        let plain = drive.upload_file(folder, "b.txt", content(b"b")).await;
        let plain = load(drive, &plain.expect("uploads").link_id).await;
        assert_eq!(drive.thumbnail(&plain).await.expect("asks"), None);
    })
    .await;
}
