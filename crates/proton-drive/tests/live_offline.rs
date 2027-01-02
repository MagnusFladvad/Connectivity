//! What Drive needs to keep files on the computer and to open them in other
//! programs, against the real Proton, on the test account (`docs/testing.md`).
//! It prints what it measures (`ANSWER`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use std::time::{Duration, Instant, UNIX_EPOCH};

use proton_api::{EventId, EventType, LinkId, VolumeEvent, VolumeEvents};
use proton_drive::{BLOCK_SIZE, Drive, FileContent, ItemResult, Node};
use proton_testkit::in_test_folder;

/// Different content for each `seed`.
fn bytes(size: usize, seed: usize) -> Vec<u8> {
    (0..size)
        .map(|at| u8::try_from((at * 31 + at / 251 + seed) % 256).expect("a byte"))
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

async fn load(drive: &Drive, id: &LinkId) -> Node {
    let listing = drive.load_nodes(std::slice::from_ref(id)).await;
    let mut nodes = listing.expect("loads").nodes;
    nodes.pop().expect("it is there")
}

fn all_done(results: &[ItemResult]) {
    assert!(results.iter().all(|item| item.result.is_ok()));
}

/// The change feed, and where we are in it.
struct Feed<'a> {
    drive: &'a Drive,
    cursor: EventId,
}

impl<'a> Feed<'a> {
    async fn start(drive: &'a Drive) -> Self {
        let cursor = drive.api().latest_volume_event(drive.volume_id()).await;
        Self {
            drive,
            cursor: cursor.expect("the latest change"),
        }
    }

    async fn page(&mut self) -> VolumeEvents {
        let api = self.drive.api();
        let page = api.volume_events(self.drive.volume_id(), &self.cursor);
        let page = page.await.expect("the changes");
        self.cursor = page.event_id.clone();
        page
    }

    /// Waits until an item's change looks as `wanted`, and prints every change
    /// of it on the way. An earlier one may come first.
    async fn hear(&mut self, what: &str, id: &LinkId, wanted: impl Fn(&VolumeEvent) -> bool) {
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(40) {
            let page = self.page().await;
            assert!(!page.refresh, "nothing has to be listed again");
            let mut found = false;
            for event in page.events.iter().filter(|event| event.link_id() == id) {
                eprintln!(
                    "ANSWER {what}: {:?}, trashed {}, after {:.1} s",
                    event.event_type,
                    event.is_trashed(),
                    since.elapsed().as_secs_f32()
                );
                found |= wanted(event);
            }
            if found {
                return;
            }
            if !page.more {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
        panic!("{what}: the change never came");
    }
}

fn made_new(event: &VolumeEvent) -> bool {
    event.event_type == EventType::Create
}

/// Changed, and not in the trash.
fn updated(event: &VolumeEvent) -> bool {
    matches!(
        event.event_type,
        EventType::Update | EventType::UpdateMetadata
    ) && !event.is_trashed()
}

/// How each change of a file looks, and whether its listing alone shows that
/// the content is new.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_change_feed_tells_what_happened_to_a_file() {
    in_test_folder(async |drive, folder| {
        let mut feed = Feed::start(drive).await;
        let other = drive.create_folder(folder, "other").await.expect("makes");
        let other = other.link_id;
        feed.hear("a folder is made", &other, made_new).await;
        let data = bytes(5_000, 0);
        let made = drive.upload_file(folder, "a.bin", content(&data)).await;
        let id = made.expect("uploads").link_id;
        feed.hear("a file is made", &id, made_new).await;

        let before = load(drive, &id).await.revision.expect("a file");
        let data = bytes(5_000, 1);
        let new = drive.upload_revision(&id, &before.id, content(&data)).await;
        let new = new.expect("uploads");
        feed.hear("new content", &id, updated).await;
        let after = load(drive, &id).await.revision.expect("a file");
        assert!(after.id != before.id, "the listing shows a new version");
        assert_eq!(after.id, new.id);
        assert!(after.sha1.is_some() && after.sha1 != before.sha1);

        drive.rename(&id, "b.bin").await.expect("renames");
        feed.hear("a new name", &id, updated).await;
        let same = load(drive, &id).await.revision.expect("a file");
        assert!(same.id == after.id, "a new name is no new version");

        let one = std::slice::from_ref(&id);
        all_done(&drive.move_nodes(one, &other).await.expect("moves"));
        let there = |event: &VolumeEvent| event.parent_link_id() == Some(&other);
        feed.hear("another folder", &id, there).await;
        let in_trash = VolumeEvent::is_trashed;
        all_done(&drive.trash(one).await.expect("trashes"));
        feed.hear("into the trash", &id, in_trash).await;
        all_done(&drive.restore(one).await.expect("restores"));
        feed.hear("out of the trash", &id, updated).await;
        all_done(&drive.trash(one).await.expect("trashes"));
        feed.hear("into the trash again", &id, in_trash).await;
        all_done(&drive.delete_from_trash(one).await.expect("deletes"));
        let gone = |event: &VolumeEvent| event.event_type == EventType::Delete;
        feed.hear("deleted", &id, gone).await;
    })
    .await;
}

/// What a program learns that was closed while much changed, and one whose
/// place in the feed Proton doesn't know.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_change_feed_is_read_in_parts_and_from_an_unknown_place() {
    const MANY: usize = 40;
    in_test_folder(async |drive, folder| {
        let mut feed = Feed::start(drive).await;
        let mut ids = Vec::new();
        for number in 0..MANY {
            let made = drive.create_folder(folder, &format!("{number:02}")).await;
            ids.push(made.expect("makes").link_id);
        }
        for _ in 0..3 {
            all_done(&drive.trash(&ids).await.expect("trashes"));
            all_done(&drive.restore(&ids).await.expect("restores"));
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        for part in 1..=20 {
            let page = feed.page().await;
            eprintln!(
                "ANSWER part {part}: {} changes, more {}, list again {}",
                page.events.len(),
                page.more,
                page.refresh
            );
            if !page.more {
                break;
            }
        }

        // Like a real one, but with another first letter.
        let real = feed.cursor.to_string();
        let first = if real.starts_with('a') { 'b' } else { 'a' };
        let place: String = std::iter::once(first).chain(real.chars().skip(1)).collect();
        let place = EventId::new(place);
        match drive.api().volume_events(drive.volume_id(), &place).await {
            Ok(page) => eprintln!(
                "ANSWER an unknown place: {} changes, more {}, list again {}",
                page.events.len(),
                page.more,
                page.refresh
            ),
            Err(error) => eprintln!("ANSWER an unknown place: {error}"),
        }
    })
    .await;
}

/// A mounted file is read in the middle first, as a viewer does.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_block_in_the_middle_is_read_alone() {
    in_test_folder(async |drive, folder| {
        let data = bytes(4 * BLOCK_SIZE + 1_000, 0);
        let made = drive.upload_file(folder, "big.bin", content(&data)).await;
        let file = load(drive, &made.expect("uploads").link_id).await;
        let revision = file.revision.as_ref().expect("a file");
        let sizes = revision.block_sizes.as_ref().expect("the blocks' sizes");
        assert_eq!(sizes.len(), 5, "the listing says where each block begins");
        let api = drive.api();
        for index in [3, 5] {
            let (calls, since) = (api.requests_sent(), Instant::now());
            let page = api
                .revision_blocks(drive.volume_id(), &file.link_id, &revision.id, index, 1)
                .await
                .expect("the block's address");
            assert_eq!(page.blocks.len(), 1);
            let block = &page.blocks[0];
            assert_eq!(block.index, index);
            let address = block.bare_url.as_deref().expect("an address");
            let token = block.token.as_deref().expect("a token");
            let got = api.download_block(address, token).await.expect("downloads");
            let plain = sizes[usize::try_from(index).expect("fits") - 1];
            assert!(got.len() as u64 >= plain, "the whole block came");
            eprintln!(
                "ANSWER block {index}: {} bytes in {:.1} s and {} calls",
                got.len(),
                since.elapsed().as_secs_f32(),
                api.requests_sent() - calls
            );
        }
    })
    .await;
}

/// How long "Always keep" takes for many small files.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn many_small_files_are_listed_and_downloaded() {
    const MANY: usize = 30;
    in_test_folder(async |drive, folder| {
        for number in 0..MANY {
            let data = bytes(20_000, number);
            let name = format!("{number:02}.bin");
            let made = drive.upload_file(folder, &name, content(&data)).await;
            made.expect("uploads");
        }
        let api = drive.api();
        let (calls, since) = (api.requests_sent(), Instant::now());
        let files = drive.list_folder(folder).await.expect("lists").nodes;
        assert_eq!(files.len(), MANY);
        eprintln!(
            "ANSWER listing {MANY} files: {:.1} s and {} calls",
            since.elapsed().as_secs_f32(),
            api.requests_sent() - calls
        );
        let (calls, since) = (api.requests_sent(), Instant::now());
        for file in &files {
            let mut data = Vec::new();
            let report = drive.download(file, &mut data).await.expect("downloads");
            assert!(report.verification.is_valid() && data.len() == 20_000);
        }
        eprintln!(
            "ANSWER downloading {MANY} files, one after the other: {:.1} s and {} calls",
            since.elapsed().as_secs_f32(),
            api.requests_sent() - calls
        );
    })
    .await;
}
