//! Older versions, deleting from the trash and computers, against the fake
//! Proton with real keys and crypto.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use proton_api::LinkId;
use proton_drive::{ComputerSystem, Drive, DriveError, FileContent, Node};

fn content(data: &[u8]) -> FileContent<&[u8]> {
    FileContent {
        reader: data,
        size: data.len() as u64,
        modified: UNIX_EPOCH + Duration::from_secs(1_761_136_496),
    }
}

async fn text_of(drive: &Drive, file: &Node) -> Vec<u8> {
    let mut out = Vec::new();
    drive.download(file, &mut out).await.expect("downloads");
    out
}

async fn reload(drive: &Drive, id: &LinkId) -> Node {
    let listing = drive
        .load_nodes(std::slice::from_ref(id))
        .await
        .expect("loads");
    listing.nodes.into_iter().next().expect("the file is there")
}

#[tokio::test]
async fn an_older_version_can_be_read_and_restored() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let drive = Drive::open(Arc::new(api), &keys, "test")
        .await
        .expect("opens");
    let root = drive.root().link_id.clone();
    let file = drive
        .upload_file(&root, "notes.txt", content(b"first"))
        .await
        .expect("uploads");
    drive
        .upload_revision(
            &file.link_id,
            &file.revision.as_ref().expect("a file").id,
            content(b"the second"),
        )
        .await
        .expect("uploads a version");

    let versions = drive.versions(&file.link_id).await.expect("lists");
    assert_eq!(versions.len(), 2);
    assert!(versions[0].current && !versions[1].current);
    assert_eq!(versions[0].revision.size, Some(10));
    assert_eq!(versions[1].revision.size, Some(5));
    assert!(versions[1].revision.attributes_verified.is_valid());

    let mut older = reload(&drive, &file.link_id).await;
    assert_eq!(text_of(&drive, &older).await, b"the second");
    older.revision = Some(versions[1].revision.clone());
    assert_eq!(text_of(&drive, &older).await, b"first");

    drive
        .restore_version(&file.link_id, &versions[1].revision.id)
        .await
        .expect("restores");
    let now = reload(&drive, &file.link_id).await;
    assert_eq!(text_of(&drive, &now).await, b"first");
    let after = drive.versions(&file.link_id).await.expect("lists");
    assert_eq!(after.len(), 2, "the replaced version is kept");
    assert_eq!(after[0].revision.id, versions[1].revision.id);
}

#[tokio::test]
async fn a_folder_has_no_versions() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let drive = Drive::open(Arc::new(api), &keys, "test")
        .await
        .expect("opens");
    let root = drive.root().link_id.clone();
    assert!(matches!(
        drive.versions(&root).await,
        Err(DriveError::NotAFile)
    ));
}

#[tokio::test]
async fn only_named_items_in_the_trash_are_deleted() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let drive = Drive::open(Arc::new(api), &keys, "test")
        .await
        .expect("opens");
    let root = drive.root().link_id.clone();
    let mut ids = Vec::new();
    for name in ["a", "b", "c"] {
        ids.push(
            drive
                .create_folder(&root, name)
                .await
                .expect("makes")
                .link_id,
        );
    }
    // "c" is not in the trash: it must survive being named.
    drive.trash(&ids[..2]).await.expect("trashes");
    let results = drive
        .delete_from_trash(&[ids[0].clone(), ids[2].clone()])
        .await
        .expect("asks");
    assert!(results[0].result.is_ok());
    assert!(results[1].result.is_err());

    let left: Vec<String> = drive
        .trashed()
        .await
        .expect("lists")
        .nodes
        .into_iter()
        .map(|node| node.name)
        .collect();
    assert_eq!(left, ["b"]);
    assert_eq!(
        drive.list_folder(&root).await.expect("lists").nodes.len(),
        1
    );
    assert!(
        fake.requests().iter().all(|r| r.method != "DELETE"),
        "the call that empties the whole trash is never used"
    );
}

#[tokio::test]
async fn a_computers_folders_open_like_any_other() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let root = proton_testkit::add_computer(&fake, &keys, "Workshop PC");
    let drive = Drive::open(Arc::new(api), &keys, "test")
        .await
        .expect("opens");

    let computers = drive.computers().await.expect("lists");
    assert_eq!(computers.len(), 1);
    assert_eq!(computers[0].name, "Workshop PC");
    assert_eq!(computers[0].system, ComputerSystem::Linux);
    assert_eq!(computers[0].root.as_str(), root);

    drive
        .create_folder(&computers[0].root, "Documents")
        .await
        .expect("makes a folder there");
    let listing = drive.list_folder(&computers[0].root).await.expect("lists");
    assert_eq!(listing.nodes[0].name, "Documents");

    // The share is unlocked once, not per look.
    fake.clear_requests();
    drive.computers().await.expect("lists again");
    assert!(fake.requests_to("drive/shares/").is_empty());
}

#[tokio::test]
async fn a_computer_is_renamed_and_removed() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let _laptop = proton_testkit::add_computer(&fake, &keys, "laptop");
    let root = proton_testkit::add_computer(&fake, &keys, "desktop");
    let drive = Drive::open(Arc::new(api), &keys, "test")
        .await
        .expect("opens");
    let computers = drive.computers().await.expect("lists");
    let desktop = computers
        .iter()
        .find(|c| c.root.as_str() == root)
        .expect("listed");
    drive
        .rename_computer(desktop, "Stue-PC")
        .await
        .expect("renames");
    let names = |computers: Vec<proton_drive::Computer>| -> Vec<String> {
        computers.into_iter().map(|c| c.name).collect()
    };
    let now = names(drive.computers().await.expect("lists"));
    assert_eq!(now, ["laptop", "Stue-PC"]);
    drive.remove_computer(desktop).await.expect("removes");
    let now = names(drive.computers().await.expect("lists"));
    assert_eq!(now, ["laptop"]);
}

#[tokio::test]
async fn a_thumbnail_is_checked_and_decrypted() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let drive = Drive::open(Arc::new(api), &keys, "test")
        .await
        .expect("opens");
    let root = drive.root().link_id.clone();
    let file = drive
        .upload_file(&root, "photo.jpg", content(b"a photo"))
        .await
        .expect("uploads");
    let plain = reload(&drive, &file.link_id).await;
    assert_eq!(drive.thumbnail(&plain).await.expect("asks"), None);
    drive_testkit::add_thumbnail(&fake, drive.api(), &keys, &file.link_id, b"small photo").await;
    let with = reload(&drive, &file.link_id).await;
    let small = drive.thumbnail(&with).await.expect("fetches");
    assert_eq!(small.as_deref(), Some(b"small photo".as_slice()));

    let mut changed = with.clone();
    let revision = changed.revision.as_mut().expect("a file");
    revision.thumbnails[0].hash = "AAAA".to_owned();
    let refused = drive.thumbnail(&changed).await;
    assert!(
        matches!(refused, Err(DriveError::Integrity(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn stored_details_are_read_without_asking_proton() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let api = Arc::new(api);
    let drive = Drive::open(Arc::clone(&api), &keys, "test")
        .await
        .expect("opens");
    let root = drive.root().link_id.clone();
    let folder = drive.create_folder(&root, "Letters").await.expect("makes");
    let file = drive
        .upload_file(&folder.link_id, "a.txt", content(b"a"))
        .await
        .expect("uploads");
    let both = [folder.link_id.clone(), file.link_id.clone()];
    let stored = drive.load_nodes(&both).await.expect("loads").details;

    let later = Drive::open(api, &keys, "test").await.expect("opens");
    fake.clear_requests();
    let read = later.read_details(stored.clone()).await.expect("reads");
    assert_eq!(read.nodes.len(), 2);
    assert!(read.nodes.iter().any(|node| node.name == "a.txt"));
    assert!(fake.requests().is_empty());

    let other = Drive::open(Arc::clone(later.api()), &keys, "test")
        .await
        .expect("opens");
    let orphan = stored
        .into_iter()
        .filter(|d| d.link.link_id == file.link_id);
    let read = other.read_details(orphan.collect()).await.expect("reads");
    assert_eq!((read.nodes.len(), read.undecryptable.len()), (0, 1));
}
