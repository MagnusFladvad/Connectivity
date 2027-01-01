//! The calls behind Drive that `live.rs` does not reach, against the real
//! Proton, on the test account (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use std::collections::{BTreeSet, HashSet};
use std::time::{Duration, UNIX_EPOCH};

use accounts_client::App;
use proton_api::{EventType, LinkId};
use proton_drive::{Drive, FileContent, Listing};
use proton_testkit::{TestAccount, in_test_folder};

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

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_account_and_its_drive_are_read() {
    let account = TestAccount::find(App::Drive).await;
    let (api, keys) = account.proton().await;
    let user = api.user().await.expect("the user");
    assert!(user.space().account_max > user.space().account_used);
    let addresses = api.addresses().await.expect("the addresses");
    let own = addresses.first().expect("an address");
    let public = api.public_keys(&own.email).await.expect("its public keys");
    assert!(!public.is_empty());
    assert!(keys.own_public_keys(&own.email).is_some());

    let files = api.my_files().await.expect("the drive");
    let volume = api.volume(files.volume_id()).await.expect("the volume");
    assert_eq!(&volume.volume_id, files.volume_id());
    // A new connection, as after the computer slept.
    let before = api.requests_sent();
    api.reset_connections().expect("resets");
    api.user().await.expect("answers on a new connection");
    assert_eq!(api.requests_sent(), before + 1);

    let drive = account.drive().await;
    assert!(drive.root().is_folder());
    assert!(drive.root().key_verified.is_valid());
    let computers = drive.computers().await.expect("the computers");
    if computers.is_empty() {
        eprintln!("NOT TESTED: a computer's folder, because the account has none");
    }
}

/// Waits until Proton's change feed has told of these changes.
async fn hear(
    drive: &Drive,
    cursor: &mut proton_api::EventId,
    id: &LinkId,
    wanted: impl Fn(EventType, bool) -> bool,
) {
    for _ in 0..20 {
        let news = drive.api().volume_events(drive.volume_id(), cursor).await;
        let news = news.expect("the changes");
        assert!(!news.refresh, "nothing has to be listed again");
        *cursor = news.event_id;
        for event in &news.events {
            if event.link_id() == id {
                eprintln!(
                    "ANSWER event: {:?}, trashed: {}",
                    event.event_type,
                    event.is_trashed()
                );
                if wanted(event.event_type, event.is_trashed()) {
                    return;
                }
            }
        }
        if !news.more {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    panic!("the change never came");
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_change_feed_tells_of_every_change() {
    in_test_folder(async |drive, folder| {
        let start = drive.api().latest_volume_event(drive.volume_id()).await;
        let cursor = &mut start.expect("the latest change");
        let item = drive
            .create_folder(folder, "a")
            .await
            .expect("makes")
            .link_id;
        hear(drive, cursor, &item, |kind, _| kind == EventType::Create).await;
        drive.rename(&item, "b").await.expect("renames");
        let changed = |kind: EventType, trashed: bool| {
            matches!(kind, EventType::Update | EventType::UpdateMetadata) && !trashed
        };
        hear(drive, cursor, &item, changed).await;
        let one = std::slice::from_ref(&item);
        drive
            .trash(one)
            .await
            .expect("answers")
            .remove(0)
            .result
            .expect("trashes");
        hear(drive, cursor, &item, |_, trashed| trashed).await;
        let deleted = drive.delete_from_trash(one).await.expect("answers");
        assert!(deleted[0].result.is_ok());
        hear(drive, cursor, &item, |kind, _| kind == EventType::Delete).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn folders_are_read_in_every_way() {
    in_test_folder(async |drive, folder| {
        let one = drive
            .create_folder(folder, "one")
            .await
            .expect("makes")
            .link_id;
        let two = drive
            .create_folder(folder, "two")
            .await
            .expect("makes")
            .link_id;
        let deep = drive
            .create_folder(&two, "deep")
            .await
            .expect("makes")
            .link_id;

        // Another start of the app knows none of the keys.
        let fresh = TestAccount::find(App::Drive).await.drive().await;
        let loaded = fresh.load_nodes(std::slice::from_ref(&deep)).await;
        let loaded = loaded.expect("loads what is deep down first");
        assert_eq!(loaded.nodes[0].parent_id.as_ref(), Some(&two));
        let both = fresh.list_folders(&[one.clone(), two.clone()]).await;
        let both = both.expect("lists two folders");
        assert!(both[0].1.nodes.is_empty());
        assert_eq!(names(&both[1].1), BTreeSet::from(["deep"]));
        let new = fresh.list_new_children(folder, &|id| *id == one).await;
        assert_eq!(names(&new.expect("lists")), BTreeSet::from(["two"]));

        // Which names are free.
        let taken = drive.name_hash(folder, "one").await.expect("hashes");
        let free = drive.name_hash(folder, "free").await.expect("hashes");
        let both = [taken.clone(), free.clone()];
        let asked = drive.api().check_available_hashes(
            drive.volume_id(),
            folder,
            &both,
            Some(drive.client_uid()),
        );
        let hashes = asked.await.expect("answers").available_hashes;
        assert!(hashes.contains(&free) && !hashes.contains(&taken));

        // The trash holds ours. What else is in it is nobody's business.
        drive
            .trash(std::slice::from_ref(&one))
            .await
            .expect("trashes");
        let trash = drive.api().trashed_links(drive.volume_id()).await;
        assert!(trash.expect("lists the trash").contains(&one));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn any_name_is_kept_as_it_is() {
    in_test_folder(async |drive, folder| {
        let long = "x".repeat(255);
        let odd = [
            "æøå ÆØÅ",
            "e\u{301} and \u{e9}",
            "👩‍👩‍👧 日本語 עברית",
            ".hidden",
            "a \"b\" 'c' <d> & e; 100% #1 ?",
            "two  spaces",
            &long,
        ];
        for name in odd {
            drive.create_folder(folder, name).await.expect(name);
        }
        let listing = TestAccount::find(App::Drive).await.drive().await;
        let listing = listing.list_folder(folder).await.expect("lists");
        assert_eq!(names(&listing), odd.into_iter().collect());
        assert!(
            listing
                .nodes
                .iter()
                .all(|node| node.name_verified.is_valid())
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn many_versions_are_kept_and_one_can_be_dropped() {
    in_test_folder(async |drive, folder| {
        let file = drive.upload_file(folder, "a.txt", content(b"0")).await;
        let file = file.expect("uploads");
        let id = &file.link_id;
        let mut current = file.revision.as_ref().expect("a file").id.clone();
        let oldest = current.clone();
        // Small ones, and one that goes in blocks.
        let big = vec![b'2'; 200_000];
        for data in [&b"1"[..], &big, b"3"] {
            let made = drive.upload_revision(id, &current, content(data)).await;
            current = made.expect("uploads a version").id;
        }
        let versions = drive.versions(id).await.expect("lists");
        assert_eq!(versions.len(), 4);
        assert!(
            versions
                .iter()
                .any(|v| v.current && v.revision.id == current)
        );

        let dropped = drive
            .api()
            .delete_revision(drive.volume_id(), id, &oldest)
            .await;
        dropped.expect("drops an old version");
        let left = drive.versions(id).await.expect("lists");
        assert_eq!(left.len(), 3);
        assert!(left.iter().all(|version| version.revision.id != oldest));
    })
    .await;
}

/// More than fit in one answer, one details call, one trash call or one move.
/// It takes about two minutes, at the pace every app keeps.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_big_folder_is_read_moved_and_trashed_in_parts() {
    const MANY: usize = 155;
    in_test_folder(async |drive, folder| {
        let from = drive
            .create_folder(folder, "from")
            .await
            .expect("makes")
            .link_id;
        let to = drive
            .create_folder(folder, "to")
            .await
            .expect("makes")
            .link_id;
        let mut ids = Vec::new();
        for number in 0..MANY {
            let made = drive.create_folder(&from, &format!("{number:03}")).await;
            ids.push(made.expect("makes").link_id);
        }
        let fresh = TestAccount::find(App::Drive).await.drive().await;
        let listing = fresh.list_folder(&from).await.expect("lists");
        assert_eq!(names(&listing).len(), MANY);
        let moved = fresh.move_nodes(&ids, &to).await.expect("answers");
        assert_eq!(moved.len(), MANY);
        assert!(moved.iter().all(|item| item.result.is_ok()));
        let trashed = fresh.trash(&ids).await.expect("answers");
        assert!(trashed.iter().all(|item| item.result.is_ok()));
        let trash = fresh.api().trashed_links(fresh.volume_id()).await;
        let trash: HashSet<LinkId> = trash.expect("lists").into_iter().collect();
        assert!(ids.iter().all(|id| trash.contains(id)));
        let deleted = fresh.delete_from_trash(&ids).await.expect("answers");
        assert!(deleted.iter().all(|item| item.result.is_ok()));
    })
    .await;
}
