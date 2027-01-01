//! What Proton refuses, and that we understand it, on the test account
//! (`docs/testing.md`). Only refusals a careful user can meet: a taken name,
//! something that changed or is gone. Nothing here looks like an attack.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use std::time::{Duration, UNIX_EPOCH};

use accounts_client::App;
use proton_api::LinkId;
use proton_drive::{BLOCK_SIZE, Drive, DriveError, FileContent, Node, Resume};
use proton_testkit::{TestAccount, in_test_folder};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncRead, AsyncReadExt};

fn content(data: &[u8]) -> FileContent<&[u8]> {
    FileContent {
        reader: data,
        size: data.len() as u64,
        modified: UNIX_EPOCH + Duration::from_secs(1_761_136_496),
        way: None,
    }
}

/// Proton's own code and status. Printed, so that a run shows what
/// docs/apis/proton.md should say.
fn answer(what: &str, error: &DriveError) {
    match error {
        DriveError::Api(proton_api::ApiError::Api { status, code, .. }) => {
            eprintln!("ANSWER {what}: HTTP {status}, code {code}");
        }
        other => eprintln!("ANSWER {what}: {other}"),
    }
}

fn is_taken_by(error: &DriveError, id: &LinkId) -> bool {
    matches!(error, DriveError::NameTaken { existing: Some(taken) } if taken == id)
}

async fn put(drive: &Drive, folder: &LinkId, name: &str, data: &[u8]) -> Node {
    let made = drive.upload_file(folder, name, content(data)).await;
    made.expect("uploads")
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_taken_name_is_refused_everywhere() {
    in_test_folder(async |drive, folder| {
        let taken = put(drive, folder, "taken.txt", b"one").await.link_id;
        let other = put(drive, folder, "other.txt", b"two").await.link_id;
        let inner = drive.create_folder(folder, "inner").await.expect("makes");
        let clash = put(drive, &inner.link_id, "taken.txt", b"three").await;

        let small = drive.upload_file(folder, "taken.txt", content(b"x")).await;
        let small = small.expect_err("a small file");
        assert!(is_taken_by(&small, &taken), "small file: {small:?}");
        let big = vec![7; 200_000];
        let large = drive.upload_file(folder, "taken.txt", content(&big)).await;
        let large = large.expect_err("a large file");
        assert!(is_taken_by(&large, &taken), "large file: {large:?}");
        let made = drive.create_folder(folder, "taken.txt").await;
        let made = made.expect_err("a folder");
        assert!(is_taken_by(&made, &taken), "folder: {made:?}");
        let renamed = drive.rename(&other, "taken.txt").await;
        let renamed = renamed.expect_err("a rename");
        answer("rename to a taken name", &renamed);
        assert!(
            matches!(renamed, DriveError::NameTaken { .. }),
            "{renamed:?}"
        );
        let copied = drive.copy_file(&other, folder, "taken.txt").await;
        let copied = copied.expect_err("a copy");
        answer("copy to a taken name", &copied);
        assert!(matches!(copied, DriveError::NameTaken { .. }), "{copied:?}");
        let moved = drive.move_nodes(&[clash.link_id], folder).await;
        let moved = moved.expect("answers").remove(0).result;
        let moved = moved.expect_err("a move");
        answer("move to a taken name", &moved);
        assert!(matches!(moved, DriveError::NameTaken { .. }), "{moved:?}");

        // Nothing changed.
        let left = drive.list_folder(folder).await.expect("lists");
        assert_eq!(left.nodes.len(), 3);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_name_in_the_trash_is_free_until_it_comes_back() {
    in_test_folder(async |drive, folder| {
        let old = put(drive, folder, "a.txt", b"old").await.link_id;
        let old = std::slice::from_ref(&old);
        drive
            .trash(old)
            .await
            .expect("answers")
            .remove(0)
            .result
            .expect("trashes");
        put(drive, folder, "a.txt", b"new").await;
        let back = drive.restore(old).await.expect("answers").remove(0).result;
        let error = back.expect_err("the name is taken now");
        answer("restore to a taken name", &error);
        assert!(matches!(error, DriveError::NameTaken { .. }), "{error:?}");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn changes_from_elsewhere_are_noticed() {
    in_test_folder(async |drive, folder| {
        let file = put(drive, folder, "a.txt", b"one").await;
        let id = &file.link_id;
        let first = file.revision.as_ref().expect("a file").id.clone();
        let elsewhere = TestAccount::find(App::Drive).await.drive().await;
        let seen = elsewhere.load_nodes(std::slice::from_ref(id)).await;
        assert_eq!(seen.expect("loads").nodes.len(), 1);
        drive.rename(id, "b.txt").await.expect("renames");
        drive
            .upload_revision(id, &first, content(b"two"))
            .await
            .expect("uploads a version");

        let renamed = elsewhere.rename(id, "c.txt").await;
        let renamed = renamed.expect_err("an old name");
        answer("rename from an old name", &renamed);
        assert!(
            matches!(renamed, DriveError::OutOfSync { .. }),
            "{renamed:?}"
        );
        let small = elsewhere
            .upload_revision(id, &first, content(b"three"))
            .await;
        let small = small.expect_err("an old version");
        answer("small version over an old one", &small);
        assert!(matches!(small, DriveError::OutOfSync { .. }), "{small:?}");
        let big = vec![7; 200_000];
        let large = elsewhere.upload_revision(id, &first, content(&big)).await;
        let large = large.expect_err("an old version");
        answer("large version over an old one", &large);
        assert!(matches!(large, DriveError::OutOfSync { .. }), "{large:?}");

        // Read again, it works.
        let fresh = elsewhere.load_nodes(std::slice::from_ref(id)).await;
        assert_eq!(fresh.expect("loads").nodes[0].name, "b.txt");
        elsewhere.rename(id, "c.txt").await.expect("renames now");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn what_was_deleted_is_gone() {
    in_test_folder(async |drive, folder| {
        let file = put(drive, folder, "a.txt", b"one").await;
        let id = std::slice::from_ref(&file.link_id);
        let revision = file.revision.as_ref().expect("a file").id.clone();
        drive
            .trash(id)
            .await
            .expect("answers")
            .remove(0)
            .result
            .expect("trashes");
        let deleted = drive.delete_from_trash(id).await.expect("answers");
        assert!(deleted.iter().all(|item| item.result.is_ok()));

        let seen = drive.load_nodes(id).await.expect("answers");
        assert!(seen.nodes.is_empty(), "it can't be loaded");
        let renamed = drive.rename(&id[0], "b.txt").await;
        answer("rename what is gone", &renamed.expect_err("gone"));
        let version = drive
            .upload_revision(&id[0], &revision, content(b"x"))
            .await;
        answer("new version of what is gone", &version.expect_err("gone"));
        let copied = drive.copy_file(&id[0], folder, "copy.txt").await;
        answer("copy what is gone", &copied.expect_err("gone"));
        let versions = drive.versions(&id[0]).await;
        answer("versions of what is gone", &versions.expect_err("gone"));
        let mut data = Vec::new();
        let read = drive.download(&file, &mut data).await;
        answer("download what is gone", &read.expect_err("gone"));
        for (what, results) in [
            ("trash what is gone", drive.trash(id).await),
            ("restore what is gone", drive.restore(id).await),
            ("delete what is gone", drive.delete_from_trash(id).await),
        ] {
            match results {
                Ok(mut items) => match items.pop().map(|item| item.result) {
                    Some(Err(error)) => answer(what, &error),
                    // Asking again for what is done already does no harm.
                    Some(Ok(())) => eprintln!("ANSWER {what}: accepted"),
                    None => eprintln!("ANSWER {what}: no answer for the item"),
                },
                Err(error) => answer(what, &error),
            }
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn mistakes_are_caught_before_or_by_proton() {
    in_test_folder(async |drive, folder| {
        let file = put(drive, folder, "a.txt", b"one").await;
        let root = drive.root().link_id.clone();
        let renamed = drive.rename(&root, "x").await;
        assert!(matches!(renamed, Err(DriveError::IsRoot)), "{renamed:?}");
        let moved = drive.move_nodes(std::slice::from_ref(&root), folder).await;
        let moved = moved.expect("answers").remove(0).result;
        assert!(matches!(moved, Err(DriveError::IsRoot)), "{moved:?}");
        let inside = drive.create_folder(&file.link_id, "x").await;
        assert!(matches!(inside, Err(DriveError::NotAFolder)), "{inside:?}");
        let versions = drive.versions(folder).await;
        assert!(matches!(versions, Err(DriveError::NotAFile)));
        let copied = drive.copy_file(folder, folder, "x").await;
        assert!(matches!(copied, Err(DriveError::NotAFile)), "{copied:?}");

        // A folder can't go into a folder inside it.
        let outer = drive
            .create_folder(folder, "outer")
            .await
            .expect("makes")
            .link_id;
        let inner = drive
            .create_folder(&outer, "inner")
            .await
            .expect("makes")
            .link_id;
        let moved = drive.move_nodes(std::slice::from_ref(&outer), &inner).await;
        let moved = moved.expect("answers").remove(0).result;
        assert!(matches!(moved, Err(DriveError::IntoItself)), "{moved:?}");
        let left = drive.list_folder(folder).await.expect("lists");
        assert_eq!(left.nodes.len(), 2, "nothing moved");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_upload_that_breaks_off_leaves_nothing_behind() {
    in_test_folder(async |drive, folder| {
        let data = vec![7; BLOCK_SIZE + 1000];
        // The file got shorter while it was read: small, and in blocks.
        for size in [1000, BLOCK_SIZE as u64 + 5000] {
            let short = FileContent {
                size: size + 1,
                ..content(&data[..usize::try_from(size.min(data.len() as u64)).expect("fits")])
            };
            let failed = drive.upload_file(folder, "a.bin", short).await;
            let _error = failed.expect_err("too short");
        }
        let left = drive.list_folder(folder).await.expect("lists");
        assert!(left.nodes.is_empty());
        // The name is free again.
        let file = drive.upload_file(folder, "a.bin", content(&data)).await;
        let file = file.expect("uploads");

        // The same for a new version: the old one stays.
        let revision = file.revision.as_ref().expect("a file").id.clone();
        let short = FileContent {
            size: data.len() as u64 + 1,
            ..content(&data)
        };
        let failed = drive.upload_revision(&file.link_id, &revision, short).await;
        let _error = failed.expect_err("too short");
        let versions = drive.versions(&file.link_id).await.expect("lists");
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].revision.id, revision);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_upload_cut_off_by_a_crash_does_not_hold_the_name() {
    in_test_folder(async |drive, folder| {
        let data = vec![7; BLOCK_SIZE];
        // The content never comes to its end, and the upload is dropped in the
        // middle, as when the app is killed: no clean-up runs.
        let (_open, never) = tokio::io::duplex(1);
        let upload = drive.upload_file(folder, "a.bin", endless(&data, never));
        let cut = tokio::time::timeout(Duration::from_secs(10), upload).await;
        cut.expect_err("it was still running");
        let shown = drive.list_folder(folder).await.expect("lists");
        assert!(shown.nodes.is_empty(), "an unfinished upload is not shown");
        let made = drive.upload_file(folder, "a.bin", content(b"done")).await;
        let file = made.expect("the name is free for us");

        // The same for a new version.
        let id = &file.link_id;
        let revision = file.revision.as_ref().expect("a file").id.clone();
        let (_open, never) = tokio::io::duplex(1);
        let upload = drive.upload_revision(id, &revision, endless(&data, never));
        let cut = tokio::time::timeout(Duration::from_secs(10), upload).await;
        cut.expect_err("it was still running");
        let versions = drive.versions(id).await.expect("lists");
        assert_eq!(versions.len(), 1, "an unfinished version is not shown");
        let made = drive.upload_revision(id, &revision, content(&data)).await;
        made.expect("the file is free for us");
    })
    .await;
}

/// `data`, and then nothing more, without an end.
fn endless(
    data: &[u8],
    never: tokio::io::DuplexStream,
) -> FileContent<impl AsyncRead + Unpin + Send> {
    FileContent {
        reader: data.chain(never),
        size: data.len() as u64 * 2,
        modified: UNIX_EPOCH,
        way: None,
    }
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_download_that_goes_on_from_the_wrong_part_is_refused() {
    in_test_folder(async |drive, folder| {
        let data = vec![7; BLOCK_SIZE + 1000];
        let file = drive.upload_file(folder, "a.bin", content(&data)).await;
        let file = file.expect("uploads");
        let mut wrong = Sha1::new();
        wrong.update(b"something else");
        let resume = Resume {
            blocks: 1,
            bytes: BLOCK_SIZE as u64,
            sha1: wrong,
        };
        let mut rest = Vec::new();
        let read = drive.download_from(&file, &mut rest, Some(resume)).await;
        assert!(matches!(read, Err(DriveError::Integrity(_))), "{read:?}");
    })
    .await;
}
