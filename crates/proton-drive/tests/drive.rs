//! Drive operations end to end: real keys and crypto, against the fake Proton.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proton_api::{LinkId, LinkState};
use proton_drive::{Drive, DriveError, FileContent, Listing, Node, Verification};
use proton_fake::{FakeProton, Fault};
use sha1::{Digest, Sha1};

const KIB: usize = 1024;
const MTIME: i64 = 1_761_136_496;

async fn open(fake: &FakeProton, client_uid: &str) -> Drive {
    let (api, keys) = proton_testkit::signed_in(fake).await;
    Drive::open(Arc::new(api), &keys, client_uid)
        .await
        .expect("the drive opens")
}

/// Content that doesn't repeat within a block.
fn content(size: usize) -> Vec<u8> {
    (0..size)
        .map(|i| u8::try_from((i * 7 + i / 251) % 256).expect("below 256"))
        .collect()
}

fn file(data: &[u8]) -> FileContent<&[u8]> {
    FileContent {
        reader: data,
        size: data.len() as u64,
        modified: UNIX_EPOCH + Duration::from_secs(MTIME.unsigned_abs()),
    }
}

fn names(listing: &Listing) -> BTreeSet<String> {
    listing.nodes.iter().map(|n| n.name.clone()).collect()
}

fn find<'a>(listing: &'a Listing, name: &str) -> &'a Node {
    listing
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap_or_else(|| panic!("{name} is listed"))
}

async fn download(drive: &Drive, node: &Node) -> (Vec<u8>, proton_drive::Downloaded) {
    let mut out = Vec::new();
    let downloaded = drive.download(node, &mut out).await.expect("downloads");
    (out, downloaded)
}

fn sha1_hex(data: &[u8]) -> String {
    hex::encode(Sha1::digest(data))
}

fn root_id(drive: &Drive) -> LinkId {
    drive.root().link_id.clone()
}

/// Details calls (`POST …/links`) since the requests were last cleared.
fn details_calls(fake: &FakeProton) -> usize {
    fake.requests()
        .iter()
        .filter(|r| r.method == "POST" && r.path.ends_with("/links"))
        .count()
}

#[tokio::test]
async fn only_the_children_not_known_have_their_details_fetched() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "a").await;
    let root = root_id(&drive);
    let mut links = Vec::new();
    for name in ["one", "two", "three"] {
        links.push(
            drive
                .create_folder(&root, name)
                .await
                .expect("creates")
                .link_id,
        );
    }
    let fresh = open(&fake, "b").await;
    let known = |id: &LinkId| *id == links[0] || *id == links[1];
    let listing = fresh.list_new_children(&root, &known).await.expect("lists");
    assert_eq!(names(&listing), BTreeSet::from(["three".to_owned()]));
    let all = fresh
        .list_new_children(&root, &|_| false)
        .await
        .expect("lists");
    assert_eq!(all.nodes.len(), 3);
}

#[tokio::test]
async fn a_download_goes_on_after_the_blocks_already_written() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "a").await;
    let root = root_id(&drive);
    let block = proton_drive::BLOCK_SIZE;
    let data = content(2 * block + 12_345);
    let up = drive
        .upload_file(&root, "big.bin", file(&data))
        .await
        .expect("uploads");
    let (whole, report) = download(&drive, &up).await;
    assert_eq!(whole, data);

    // The first block is on disk already: only the other two are fetched.
    let mut sha1 = Sha1::new();
    sha1.update(&data[..block]);
    let resume = proton_drive::Resume {
        blocks: 1,
        bytes: block as u64,
        sha1,
    };
    fake.clear_requests();
    let mut rest = Vec::new();
    let again = drive
        .download_from(&up, &mut rest, Some(resume.clone()))
        .await
        .expect("goes on");
    assert_eq!(rest, data[block..]);
    assert_eq!(again.sha1, report.sha1, "the SHA1 covers the whole file");
    assert_eq!(again.size, data.len() as u64);
    assert!(again.verification.is_valid(), "the manifest checks out");
    assert_eq!(fake.requests_to("storage").len(), 2, "two blocks fetched");

    // A wrong first part is refused: the whole must match what was uploaded.
    let mut wrong = Sha1::new();
    wrong.update(b"not the first block");
    let bad = proton_drive::Resume {
        sha1: wrong,
        ..resume
    };
    let mut sink = Vec::new();
    let refused = drive.download_from(&up, &mut sink, Some(bad)).await;
    assert!(
        matches!(refused, Err(DriveError::Integrity(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn opening_decrypts_the_root() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    assert_eq!(drive.root().name, "root");
    assert!(drive.root().is_folder());
    assert!(drive.root().name_verified.is_valid());
    assert!(drive.root().key_verified.is_valid());
}

#[tokio::test]
async fn folders_are_created_listed_and_named_once() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let docs = drive.create_folder(&root, "Docs").await.expect("creates");
    assert_eq!(docs.name, "Docs");
    drive
        .create_folder(&root, "Bilder æøå")
        .await
        .expect("creates");

    let listing = drive.list_folder(&root).await.expect("lists");
    assert_eq!(
        names(&listing),
        BTreeSet::from(["Docs".to_owned(), "Bilder æøå".to_owned()])
    );
    for node in &listing.nodes {
        assert!(node.name_verified.is_valid() && node.key_verified.is_valid());
    }
    assert_eq!(find(&listing, "Docs").link_id, docs.link_id);

    let taken = drive.create_folder(&root, "Docs").await;
    assert!(
        matches!(taken, Err(DriveError::NameTaken { existing: Some(ref id) }) if *id == docs.link_id),
        "{taken:?}"
    );
}

#[tokio::test]
async fn nested_folders_load_cold_one_level_per_call() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let a = drive.create_folder(&root_id(&drive), "a").await.expect("a");
    let b = drive.create_folder(&a.link_id, "b").await.expect("b");
    let c = drive.create_folder(&b.link_id, "c").await.expect("c");

    let fresh = open(&fake, "client-a").await;
    fake.clear_requests();
    let listing = fresh
        .load_nodes(std::slice::from_ref(&c.link_id))
        .await
        .expect("loads");
    assert_eq!(names(&listing), BTreeSet::from(["c".to_owned()]));
    assert_eq!(listing.nodes[0].parent_id.as_ref(), Some(&b.link_id));
    assert_eq!(details_calls(&fake), 3, "c, then b, then a");

    let missing = fresh
        .load_nodes(&[LinkId::new("no-such-link")])
        .await
        .expect("loads");
    assert_eq!(missing.missing, vec![LinkId::new("no-such-link")]);
}

/// Details kept by the caller, as pd-store keeps them.
struct Stored(std::sync::Mutex<std::collections::HashMap<LinkId, proton_api::LinkDetails>>);

impl proton_drive::DetailsSource for Stored {
    fn details(&self, id: &LinkId) -> Option<proton_api::LinkDetails> {
        self.0.lock().expect("lock").get(id).cloned()
    }
}

#[tokio::test]
async fn stored_details_decrypt_without_api_calls() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let a = drive.create_folder(&root_id(&drive), "a").await.expect("a");
    let b = drive.create_folder(&a.link_id, "b").await.expect("b");
    let data = content(KIB);
    let doc = drive
        .upload_file(&b.link_id, "doc.txt", file(&data))
        .await
        .expect("uploads");

    // What a first listing would have stored.
    let listing = open(&fake, "client-a")
        .await
        .load_nodes(&[a.link_id.clone(), b.link_id.clone(), doc.link_id.clone()])
        .await
        .expect("loads");
    assert_eq!(listing.details.len(), 3);
    let stored = Stored(std::sync::Mutex::new(
        listing
            .details
            .into_iter()
            .map(|d| (d.link.link_id.clone(), d))
            .collect(),
    ));

    // After a restart: the drive decrypts from what's stored.
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let restarted = Drive::open(Arc::new(api), &keys, "client-a")
        .await
        .expect("opens")
        .with_details_source(Arc::new(stored));
    fake.clear_requests();
    let node = find(&listing_of(&doc), "doc.txt").clone();
    let (downloaded, _) = download(&restarted, &node).await;
    assert_eq!(downloaded, data);
    assert_eq!(details_calls(&fake), 0, "no details were fetched");
}

fn listing_of(node: &Node) -> Listing {
    Listing {
        nodes: vec![node.clone()],
        ..Listing::default()
    }
}

/// A copy is made by Proton: the same content under a new name in another
/// folder, with one call and nothing uploaded.
#[tokio::test]
async fn a_copy_is_made_on_proton_without_sending_the_content() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "a").await;
    let root = root_id(&drive);
    let block = proton_drive::BLOCK_SIZE;
    let data = content(2 * block + 777);
    let original = drive
        .upload_file(&root, "big.bin", file(&data))
        .await
        .expect("uploads");
    let docs = drive.create_folder(&root, "Docs").await.expect("folder");
    fake.clear_requests();
    let copy = drive
        .copy_file(&original.link_id, &docs.link_id, "copy.bin")
        .await
        .expect("copies");
    assert_ne!(copy.link_id, original.link_id, "a new link");
    assert_eq!(copy.name, "copy.bin");
    assert_eq!(copy.parent_id.as_ref(), Some(&docs.link_id));
    let sent: Vec<String> = fake
        .requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert!(
        sent.iter()
            .all(|r| !r.contains("/files") && !r.contains("storage") && !r.contains("blocks")),
        "no upload: {sent:?}"
    );
    assert_eq!(
        sent.iter().filter(|r| r.ends_with("/copy")).count(),
        1,
        "one copy call: {sent:?}"
    );
    // Another device reads it: the same content, and the original is as it was.
    let other = open(&fake, "b").await;
    let listing = other.list_folder(&docs.link_id).await.expect("lists");
    let (copied, _) = download(&other, find(&listing, "copy.bin")).await;
    assert_eq!(copied, data);
    let (kept, _) = download(&other, &original).await;
    assert_eq!(kept, data);
    assert_eq!(
        copy.revision.as_ref().and_then(|r| r.sha1.clone()),
        original.revision.as_ref().and_then(|r| r.sha1.clone()),
        "the same digest"
    );
}

/// A taken name is refused, and so is a folder: Proton's call is for a single
/// file.
#[tokio::test]
async fn a_copy_over_a_name_or_of_a_folder_is_refused() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "a").await;
    let root = root_id(&drive);
    let one = drive
        .upload_file(&root, "one.txt", file(b"one"))
        .await
        .expect("one");
    drive
        .upload_file(&root, "two.txt", file(b"two"))
        .await
        .expect("two");
    let docs = drive.create_folder(&root, "Docs").await.expect("folder");
    let taken = drive.copy_file(&one.link_id, &root, "two.txt").await;
    assert!(
        matches!(taken, Err(DriveError::NameTaken { .. })),
        "{taken:?}"
    );
    let folder = drive.copy_file(&docs.link_id, &root, "Docs 2").await;
    assert!(matches!(folder, Err(DriveError::NotAFile)), "{folder:?}");
}

#[tokio::test]
async fn renames_show_up_and_stale_renames_are_refused() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let docs = drive.create_folder(&root, "Docs").await.expect("creates");
    drive
        .rename(&docs.link_id, "Documents")
        .await
        .expect("renames");

    let other = open(&fake, "client-b").await;
    let listing = other.list_folder(&root).await.expect("lists");
    assert_eq!(names(&listing), BTreeSet::from(["Documents".to_owned()]));

    // Renamed again by the first client: the second's view is stale.
    drive
        .rename(&docs.link_id, "Papers")
        .await
        .expect("renames");
    let stale = other.rename(&docs.link_id, "Mine").await;
    assert!(
        matches!(stale, Err(DriveError::OutOfSync { .. })),
        "{stale:?}"
    );

    assert!(matches!(
        drive.rename(&root, "x").await,
        Err(DriveError::IsRoot)
    ));
}

#[tokio::test]
async fn moved_items_still_decrypt_in_their_new_folder() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let src = drive.create_folder(&root, "src").await.expect("src");
    let dst = drive.create_folder(&root, "dst").await.expect("dst");
    let data = content(3 * KIB);
    let doc = drive
        .upload_file(&src.link_id, "doc.txt", file(&data))
        .await
        .expect("uploads");
    let sub = drive.create_folder(&src.link_id, "sub").await.expect("sub");

    let results = drive
        .move_nodes(
            &[doc.link_id.clone(), sub.link_id.clone(), root.clone()],
            &dst.link_id,
        )
        .await
        .expect("moves");
    assert_eq!(results.len(), 3);
    for result in &results {
        if result.link_id == root {
            assert!(matches!(result.result, Err(DriveError::IsRoot)));
        } else {
            assert!(result.result.is_ok(), "{result:?}");
        }
    }

    let fresh = open(&fake, "client-a").await;
    let listing = fresh.list_folder(&dst.link_id).await.expect("lists");
    assert_eq!(
        names(&listing),
        BTreeSet::from(["doc.txt".to_owned(), "sub".to_owned()])
    );
    assert!(listing.nodes.iter().all(|n| n.key_verified.is_valid()));
    let (downloaded, _) = download(&fresh, find(&listing, "doc.txt")).await;
    assert_eq!(downloaded, data);
    // The moved folder can still name new children.
    fresh
        .create_folder(&sub.link_id, "deeper")
        .await
        .expect("creates in the moved folder");
    assert!(
        fresh
            .list_folder(&src.link_id)
            .await
            .expect("lists")
            .nodes
            .is_empty()
    );
}

#[tokio::test]
async fn big_folders_are_paged_and_batched() {
    let fake = proton_testkit::start().await;
    fake.set_children_page_size(100);
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let many = drive.create_folder(&root, "many").await.expect("many");
    let dst = drive.create_folder(&root, "dst").await.expect("dst");
    let mut ids = Vec::new();
    for i in 0..250 {
        let node = drive
            .create_folder(&many.link_id, &format!("folder {i}"))
            .await
            .expect("creates");
        ids.push(node.link_id);
    }

    let fresh = open(&fake, "client-a").await;
    fake.clear_requests();
    let listing = fresh.list_folder(&many.link_id).await.expect("lists");
    assert_eq!(listing.nodes.len(), 250);
    assert_eq!(fake.requests_to("/children").len(), 3, "3 pages of 100");
    // One for "many" itself (not cached yet), then 100 + 100 + 50.
    assert_eq!(details_calls(&fake), 4);

    fake.clear_requests();
    let results = fresh.move_nodes(&ids, &dst.link_id).await.expect("moves");
    assert!(results.iter().all(|r| r.result.is_ok()));
    assert_eq!(fake.requests_to("move-multiple").len(), 2, "150 + 100");
    assert_eq!(details_calls(&fake), 1, "only dst wasn't loaded");

    let moved = open(&fake, "client-a")
        .await
        .list_folder(&dst.link_id)
        .await
        .expect("lists");
    assert_eq!(moved.nodes.len(), 250);
}

#[tokio::test]
async fn signers_from_outside_the_account_are_looked_up_once() {
    // Items another address signed: its public keys come from Proton
    // (`core/v4/keys/all`), once per address. Whatever the signature says, the
    // item stays readable.
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let mut made = Vec::new();
    for name in ["by-friend", "by-stranger", "by-unknown", "by-friend-too"] {
        made.push(drive.create_folder(&root, name).await.expect("creates"));
    }
    // Signed with the account's address key, but said to be by others:
    // friend@ publishes that key, stranger@ another one, unknown@ none.
    let (_, keys) = proton_testkit::signed_in(&fake).await;
    let armored = |key: &proton_crypto::PublicKey| {
        String::from_utf8(
            key.export(proton_rpgp::DataEncoding::Armored)
                .expect("exports"),
        )
        .expect("armor is text")
    };
    let address = keys.addresses[0].public_keys();
    let other = proton_crypto::AsPublicKeyRef::as_public_key(&keys.user_keys[0]).clone();
    fake.set_public_keys(
        "friend@proton.me",
        serde_json::json!([{ "PublicKey": armored(&address[0]), "Flags": 3 }]),
    );
    fake.set_public_keys(
        "stranger@proton.me",
        serde_json::json!([{ "PublicKey": armored(&other), "Flags": 3 }]),
    );
    for (node, email) in made.iter().zip([
        "friend@proton.me",
        "stranger@proton.me",
        "unknown@proton.me",
        "Friend@Proton.me",
    ]) {
        fake.set_signer(node.link_id.as_str(), email);
    }

    let fresh = open(&fake, "client-b").await;
    fake.clear_requests();
    let listing = fresh.list_folder(&root).await.expect("lists");
    let lookups: Vec<String> = fake
        .requests_to("keys/all")
        .iter()
        .map(|r| r.query.clone())
        .collect();
    assert_eq!(
        lookups.len(),
        3,
        "one lookup per address, whatever its case: {lookups:?}"
    );
    for name in ["by-friend", "by-friend-too"] {
        let node = find(&listing, name);
        assert_eq!(node.name_verified, Verification::Valid, "{name}");
        assert_eq!(node.key_verified, Verification::Valid, "{name}");
    }
    for name in ["by-stranger", "by-unknown"] {
        let node = find(&listing, name);
        assert!(!node.name_verified.is_valid(), "{name}: wrong or no key");
        assert!(!node.key_verified.is_valid(), "{name}: wrong or no key");
    }

    // Known now: listing again asks for nobody's keys.
    fake.clear_requests();
    fresh.list_folder(&root).await.expect("lists again");
    assert!(fake.requests_to("keys/all").is_empty());
}

#[tokio::test]
async fn trash_and_restore() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let old = drive.create_folder(&root, "old").await.expect("creates");

    let trashed = drive
        .trash(std::slice::from_ref(&old.link_id))
        .await
        .expect("trashes");
    assert!(trashed[0].result.is_ok());
    assert!(
        drive
            .list_folder(&root)
            .await
            .expect("lists")
            .nodes
            .is_empty()
    );
    let trash = drive.trashed().await.expect("lists the trash");
    assert_eq!(names(&trash), BTreeSet::from(["old".to_owned()]));
    assert_eq!(trash.nodes[0].state, LinkState::Trashed);

    let restored = drive
        .restore(std::slice::from_ref(&old.link_id))
        .await
        .expect("restores");
    assert!(restored[0].result.is_ok());
    assert_eq!(
        names(&drive.list_folder(&root).await.expect("lists")),
        BTreeSet::from(["old".to_owned()])
    );
    assert!(drive.trashed().await.expect("lists").nodes.is_empty());
    assert!(
        fake.requests_to("trash/delete_multiple").is_empty(),
        "nothing is ever deleted for good"
    );
}

#[tokio::test]
async fn files_of_every_size_round_trip() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let sizes = [0, KIB, 128 * KIB, 128 * KIB + 1, 9 * KIB * KIB];
    for size in sizes {
        let data = content(size);
        let node = drive
            .upload_file(&root, &format!("file-{size}.bin"), file(&data))
            .await
            .unwrap_or_else(|e| panic!("uploads {size} bytes: {e}"));
        let revision = node.revision.as_ref().expect("a file has a revision");
        assert_eq!(revision.size, Some(size as u64));
        assert_eq!(revision.sha1.as_deref(), Some(sha1_hex(&data).as_str()));
    }
    assert_eq!(
        fake.requests_to("files/small").len(),
        3,
        "0 B, 1 KiB, 128 KiB"
    );
    // 128 KiB + 1 is one block, 9 MiB three; one links call each.
    assert_eq!(fake.requests_to("drive/blocks").len(), 2);
    assert_eq!(
        fake.requests()
            .iter()
            .filter(|r| r.method == "POST" && r.path.starts_with("storage/"))
            .count(),
        4
    );

    let fresh = open(&fake, "client-b").await;
    let listing = fresh.list_folder(&root).await.expect("lists");
    for size in sizes {
        let data = content(size);
        let node = find(&listing, &format!("file-{size}.bin"));
        assert_eq!(node.mime_type.as_deref(), Some("application/octet-stream"));
        let revision = node.revision.as_ref().expect("a file has a revision");
        assert_eq!(revision.attributes_verified, Verification::Valid);
        assert_eq!(revision.size, Some(size as u64));
        assert_eq!(revision.modification_time, Some(MTIME));
        fake.clear_requests();
        let (downloaded, report) = download(&fresh, node).await;
        assert!(downloaded == data, "{size} bytes come back unchanged");
        let block_lists = fake
            .requests()
            .iter()
            .filter(|r| r.method == "GET" && r.path.contains("/revisions/"))
            .count();
        assert_eq!(block_lists, 1, "one block-list page for {size} bytes");
        assert_eq!(report.size, size as u64);
        assert_eq!(report.sha1, sha1_hex(&data));
        assert_eq!(report.verification, Verification::Valid, "{size} bytes");
    }
}

#[tokio::test]
async fn block_lists_longer_than_a_page_are_followed() {
    // 20 blocks fill one page of the block list (BLOCKS_PAGE) exactly; 21
    // need a second. The count from the attributes says when to stop, so no
    // empty page is asked for either way.
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let block = proton_drive::BLOCK_SIZE;
    let page = usize::try_from(proton_api::BLOCKS_PAGE).expect("small");
    for (blocks, pages) in [(page, 1), (page + 1, 2)] {
        let data = content((blocks - 1) * block + KIB);
        let name = format!("{blocks}-blocks.bin");
        drive
            .upload_file(&root, &name, file(&data))
            .await
            .unwrap_or_else(|e| panic!("uploads {blocks} blocks: {e}"));
        let fresh = open(&fake, "client-b").await;
        let listing = fresh.list_folder(&root).await.expect("lists");
        let node = find(&listing, &name);
        fake.clear_requests();
        let (downloaded, report) = download(&fresh, node).await;
        assert!(downloaded == data, "{blocks} blocks come back unchanged");
        assert_eq!(report.verification, Verification::Valid);
        let block_lists: Vec<String> = fake
            .requests()
            .iter()
            .filter(|r| r.method == "GET" && r.path.contains("/revisions/"))
            .map(|r| r.path.clone())
            .collect();
        assert_eq!(block_lists.len(), pages, "{blocks} blocks: {block_lists:?}");
        let fetched = fake
            .requests()
            .iter()
            .filter(|r| r.method == "GET" && r.path.starts_with("storage/"))
            .count();
        assert_eq!(fetched, blocks);
    }
}

#[tokio::test]
async fn new_versions_replace_the_content() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);
    let first = content(10 * KIB);
    let node = drive
        .upload_file(&root, "notes.txt", file(&first))
        .await
        .expect("uploads");
    let original = node.revision.expect("revision").id;

    let second = content(20 * KIB);
    let small = drive
        .upload_revision(&node.link_id, &original, file(&second))
        .await
        .expect("small version");
    let third = content(600 * KIB);
    let large = drive
        .upload_revision(&node.link_id, &small.id, file(&third))
        .await
        .expect("large version");
    assert_eq!(large.size, Some(third.len() as u64));

    let fresh = open(&fake, "client-b").await;
    let listing = fresh.list_folder(&root).await.expect("lists");
    let current = find(&listing, "notes.txt");
    assert_eq!(current.revision.as_ref().map(|r| &r.id), Some(&large.id));
    assert_eq!(download(&fresh, current).await.0, third);

    let stale_small = drive
        .upload_revision(&node.link_id, &original, file(&second))
        .await;
    assert!(
        matches!(stale_small, Err(DriveError::OutOfSync { .. })),
        "{stale_small:?}"
    );
    let stale_large = drive
        .upload_revision(&node.link_id, &small.id, file(&third))
        .await;
    assert!(
        matches!(stale_large, Err(DriveError::OutOfSync { .. })),
        "{stale_large:?}"
    );
}

#[tokio::test]
async fn our_own_unfinished_draft_doesnt_block_the_name() {
    let fake = proton_testkit::start().await;
    let ours = open(&fake, "client-a").await;
    let root = root_id(&ours);
    let data = content(300 * KIB);
    // The upload fails after its draft exists, and so does the clean-up.
    fake.inject(Fault::ApiError {
        path: "drive/blocks".to_owned(),
        status: 422,
        code: 2001,
    });
    fake.inject(Fault::ApiError {
        path: "delete_multiple".to_owned(),
        status: 422,
        code: 2001,
    });
    let failed = ours.upload_file(&root, "report.pdf", file(&data)).await;
    assert!(matches!(failed, Err(DriveError::Api(_))), "{failed:?}");

    let theirs = open(&fake, "client-b").await;
    let blocked = theirs.upload_file(&root, "report.pdf", file(&data)).await;
    assert!(
        matches!(blocked, Err(DriveError::NameTaken { .. })),
        "another install's draft holds the name: {blocked:?}"
    );

    let node = ours
        .upload_file(&root, "report.pdf", file(&data))
        .await
        .expect("our own draft is removed and the upload retried");
    assert_eq!(node.mime_type.as_deref(), Some("application/pdf"));
    let listing = theirs.list_folder(&root).await.expect("lists");
    assert_eq!(names(&listing), BTreeSet::from(["report.pdf".to_owned()]));
    assert_eq!(
        download(&theirs, find(&listing, "report.pdf")).await.0,
        data
    );
}

#[tokio::test]
async fn a_block_upload_that_fails_is_retried_with_a_fresh_link() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let data = content(300 * KIB);
    // proton-api retries a 5xx once by itself; the second makes the block fail.
    for _ in 0..2 {
        fake.inject(Fault::ServerError {
            path: "storage/".to_owned(),
        });
    }
    fake.clear_requests();
    let node = drive
        .upload_file(&root_id(&drive), "big.bin", file(&data))
        .await
        .expect("the retry gets it through");
    assert_eq!(fake.requests_to("drive/blocks").len(), 2, "one fresh link");
    assert_eq!(download(&drive, &node).await.0, data);
}

#[tokio::test]
async fn thumbnails_are_part_of_the_manifest() {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let drive = Drive::open(Arc::new(api), &keys, "client-a")
        .await
        .expect("opens");
    let data = content(KIB);
    let node = drive
        .upload_file(&root_id(&drive), "photo.jpg", file(&data))
        .await
        .expect("uploads");
    let link = node.link_id.as_str();

    // What Proton's apps do: a thumbnail, and a manifest over its hash first.
    let thumbnail = [9u8; 32];
    fake.add_thumbnail(link, &thumbnail);
    let block = fake.active_block(link, 1).expect("the block is stored");
    let mut manifest = thumbnail.to_vec();
    manifest.extend(proton_crypto::block_hash(&block));
    let signer = keys.addresses[0].primary();
    let signature = proton_crypto::sign_manifest(&manifest, signer).expect("signs");

    // Signed without the thumbnail, the check must fail...
    let (_, report) = download(&drive, &node).await;
    assert!(matches!(report.verification, Verification::Invalid(_)));
    // ...and with it, pass.
    fake.set_manifest_signature(link, &signature);
    let (downloaded, report) = download(&drive, &node).await;
    assert_eq!(downloaded, data);
    assert_eq!(report.verification, Verification::Valid);
}

#[tokio::test]
async fn damaged_or_changing_content_is_refused() {
    let fake = proton_testkit::start().await;
    let drive = open(&fake, "client-a").await;
    let root = root_id(&drive);

    let data = content(KIB);
    let node = drive
        .upload_file(&root, "a.txt", file(&data))
        .await
        .expect("uploads");
    fake.corrupt_block(node.link_id.as_str(), 1);
    fake.clear_requests();
    let mut out = Vec::new();
    let damaged = drive.download(&node, &mut out).await;
    let fetches = fake
        .requests()
        .iter()
        .filter(|r| r.method == "GET" && r.path.starts_with("storage/"))
        .count();
    assert_eq!(
        fetches, 3,
        "a damaged block is fetched 3 times before giving up"
    );
    assert!(
        matches!(damaged, Err(DriveError::Integrity(_))),
        "{damaged:?}"
    );

    // A file that shrinks while it's read.
    let data = content(300 * KIB);
    let shrinking = FileContent {
        reader: &data[..200 * KIB],
        size: data.len() as u64,
        modified: SystemTime::now(),
    };
    let short = drive.upload_file(&root, "b.bin", shrinking).await;
    assert!(matches!(short, Err(DriveError::Integrity(_))), "{short:?}");
    assert_eq!(
        fake.requests_to("delete_multiple").len(),
        1,
        "its draft is removed"
    );
    // Another install can take the name, so the draft is really gone.
    open(&fake, "client-b")
        .await
        .upload_file(&root, "b.bin", file(&data))
        .await
        .expect("the name is free");

    // A small file that grows while it's read.
    let growing = FileContent {
        reader: &data[..],
        size: KIB as u64,
        modified: SystemTime::now(),
    };
    let long = drive.upload_file(&root, "c.bin", growing).await;
    assert!(matches!(long, Err(DriveError::Integrity(_))), "{long:?}");

    let folder = drive.create_folder(&root, "dir").await.expect("creates");
    assert!(matches!(
        drive.download(&folder, &mut Vec::new()).await,
        Err(DriveError::NotAFile)
    ));
}
