//! Download rules and a mount against the real Proton, on the test account
//! (`docs/testing.md`). It needs `fusermount3`.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{content, live};
use connectivity_drive::{Choices, Keeper, Kept, Mounts, Rule, Spot, set_mount};

/// Waits for what a service may take a while to tell.
async fn in_time(what: &str, is_so: impl AsyncFn() -> bool) {
    let waited = tokio::time::timeout(Duration::from_mins(3), async {
        while !is_so().await {
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });
    assert!(waited.await.is_ok(), "not in time: {what}");
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_folder_is_always_kept_and_mounted() {
    live(async |s| {
        let folder = s.make("Kept").await;
        let file = s.file(&folder.id, "a.txt", "one").await;
        let choices = Choices::of(s.hub.folder());
        let kept = Kept::of(s.hub.folder());
        let at = s.local.path().join("mnt");
        let spot = Spot::Item(s.account.id.clone(), folder.id.clone());
        choices
            .change(|chosen| {
                chosen.rules.set(spot.clone(), Some(Rule::AlwaysKeep));
                set_mount(&mut chosen.mounts, spot.clone(), true, at.clone())
            })
            .expect("chooses");
        let follow = choices.clone();
        let following = tokio::spawn(async move { follow.follow().await });
        let keeping = tokio::spawn(Keeper::run(
            Arc::clone(&s.hub),
            s.transfers.clone(),
            choices.clone(),
            kept.clone(),
        ));
        let mounts = Mounts::new(
            Arc::clone(&s.hub),
            s.transfers.clone(),
            choices.clone(),
            kept.clone(),
        );
        let running = mounts.clone();
        let mounting = tokio::spawn(async move { running.run().await });

        in_time("the file is kept", async || kept.has(&s.account.id, &file)).await;
        // Each call on the mount goes to a thread of its own, so that the
        // mount can answer it.
        let local = async |name: &'static str| {
            let path = at.join(name);
            let read = tokio::task::spawn_blocking(move || std::fs::read_to_string(path));
            read.await.expect("reads").ok()
        };
        in_time("mounted", async || {
            local("a.txt").await.as_deref() == Some("one")
        })
        .await;

        let path = at.join("b.txt");
        let written = tokio::task::spawn_blocking(move || std::fs::write(path, "two"));
        written.await.expect("writes").expect("writes");
        in_time("the new file is at Proton", async || {
            s.names(&folder.id).await == ["a.txt", "b.txt"]
        })
        .await;

        let uploaded = s.files.upload(&folder.id, "c.txt", content("three")).await;
        uploaded.expect("uploads");
        in_time("a file from elsewhere shows", async || {
            local("c.txt").await.as_deref() == Some("three")
        })
        .await;

        let path = at.join("b.txt");
        let removed = tokio::task::spawn_blocking(move || std::fs::remove_file(path));
        removed.await.expect("removes").expect("removes");
        in_time("the removed file is gone at Proton", async || {
            s.names(&folder.id).await == ["a.txt", "c.txt"]
        })
        .await;

        choices
            .change(|chosen| {
                chosen.mounts.clear();
                chosen.rules.set(spot, None);
                Ok(())
            })
            .expect("chooses");
        in_time("unmounted", async || local("a.txt").await.is_none()).await;
        mounting.abort();
        keeping.abort();
        following.abort();
    })
    .await;
}
