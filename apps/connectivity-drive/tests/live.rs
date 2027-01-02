//! Drive against the real Proton, on the test account (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::time::Duration;

use accounts_client::{Accounts, App};
use common::{content, live, names, new_word, soon};
use connectivity_drive::handed::Handed;
use connectivity_drive::{
    Hub, IfTaken, ItemId, Job, Kind, LinkSettings, Problem, Role, Status, View,
};

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_are_named_moved_copied_and_deleted() {
    live(async |s| {
        let top = &s.folder.id;
        let made = s.files.create_folder(top, " Letters ").await;
        let letters = made.expect("makes");
        assert_eq!(
            (letters.name.as_str(), letters.kind),
            ("Letters", Kind::Folder)
        );
        let file = s.file(top, "a.txt", "hello").await;
        assert_eq!((file.size, file.changed), (Some(5), 1_761_136_496));
        assert!(file.verified && file.checksum.is_some());

        let taken = s.files.create_folder(top, "Letters").await;
        assert_eq!(
            taken,
            Err(Problem::NameTaken {
                existing: Some(letters.id.clone())
            })
        );
        s.files.rename(&file.id, "b.txt").await.expect("renames");
        let one = std::slice::from_ref(&file.id);
        let moved = s.files.move_to(one, &letters.id).await.expect("moves");
        assert_eq!(moved, [(file.id.clone(), Ok(()))]);
        let copy = s
            .files
            .copy_file(&file.id, top, "copy.txt")
            .await
            .expect("copies");
        assert_eq!(s.text(&copy.id).await, "hello");
        assert_eq!(s.names(&letters.id).await, ["b.txt"]);
        let above = s.files.above(&file.id).await.expect("asks");
        assert_eq!(above.last().map(|folder| &folder.id), Some(&letters.id));

        let two = [copy.id.clone(), file.id.clone()];
        s.files.trash(&two).await.expect("trashes");
        let trashed = names(&s.files.trashed().await.expect("lists"));
        assert!(trashed.contains(&"b.txt".to_owned()) && trashed.contains(&"copy.txt".to_owned()));
        s.files.restore(&two[..1]).await.expect("restores");
        s.files.delete_forever(&two[1..]).await.expect("deletes");
        assert_eq!(s.names(top).await, ["Letters", "copy.txt"]);
        assert!(s.names(&letters.id).await.is_empty());
        assert_eq!(
            s.files.item(&file.id).await,
            Err(app_core::Problem::Gone.into())
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn search_finds_and_keeps_up() {
    live(async |s| {
        let word = new_word();
        let deep = s
            .files
            .create_folder(&s.folder.id, "Deep")
            .await
            .expect("makes");
        let file = s.file(&deep.id, &format!("Old {word}.txt"), "x").await;
        let find = async |hub: &Hub, text: String| -> Vec<String> {
            let found = hub.view(&View::Search(text)).await.expect("searches").found;
            found.into_iter().map(|(_, item)| item.name).collect()
        };
        // The first search reads every name, and tells how far it is. It goes
        // on when nobody waits for it any more.
        assert_eq!(s.files.names_read(), None);
        let given_up = tokio::time::timeout(Duration::from_secs(5), find(&s.hub, word.clone()));
        if given_up.await.is_err() {
            let before = s.files.names_read().expect("it goes on");
            tokio::time::sleep(Duration::from_secs(15)).await;
            assert!(s.hub.names_read().is_none_or(|now| now > before));
        }
        assert_eq!(
            find(&s.hub, format!("{word} old")).await,
            [format!("Old {word}.txt")]
        );
        assert_eq!(s.files.names_read(), None);
        // A change made here is seen, as soon as Proton tells about it.
        s.files
            .rename(&file.id, &format!("New {word}.txt"))
            .await
            .expect("renames");
        soon("the new name is found", async || {
            find(&s.hub, format!("new {word}")).await.len() == 1
        })
        .await;
        assert_eq!(
            find(&s.hub, word.clone()).await,
            [format!("New {word}.txt")]
        );

        // Started again, it goes on from what it stored, which has no names.
        let folder = s.hub.folder();
        let stored = std::fs::read_to_string(folder.join(format!("index-{}.json", s.account.id)));
        assert!(!stored.expect("is there").contains(&word));
        let accounts = Accounts::connect(App::Drive).await.expect("connects");
        let again = Hub::new(accounts, folder.to_owned());
        assert_eq!(find(&again, word.clone()).await.len(), 1);
        let recent = s.files.recent().await.expect("lists");
        assert!(
            recent
                .windows(2)
                .all(|two| two[0].touched >= two[1].touched)
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_public_link_is_made_changed_and_removed() {
    live(async |s| {
        let file = s.file(&s.folder.id, "plan.txt", "plan").await;
        let settings = LinkSettings {
            role: Role::View,
            password: None,
            ends: None,
        };
        let link = s
            .files
            .set_link(&file.id, &settings)
            .await
            .expect("makes a link");
        assert!(link.url.starts_with("https://drive.proton.me/urls/"));
        assert_eq!(
            s.files.sharing(&file.id).await.expect("asks").link.as_ref(),
            Some(&link)
        );
        assert!(s.files.item(&file.id).await.expect("asks").shared);

        let ends = i64::try_from(chrono_now() + 7 * 24 * 3600).expect("a time");
        let changed = LinkSettings {
            role: Role::View,
            password: Some("a test word".to_owned()),
            ends: Some(ends),
        };
        let changed = s.files.set_link(&file.id, &changed).await.expect("changes");
        assert_eq!(changed.url, link.url, "the address stays");
        let read = s
            .files
            .sharing(&file.id)
            .await
            .expect("asks")
            .link
            .expect("a link");
        assert_eq!(
            (read.password.as_deref(), read.ends),
            (Some("a test word"), Some(ends))
        );
        let mine = names(&s.files.shared_by_me().await.expect("lists"));
        assert!(mine.contains(&"plan.txt".to_owned()));

        s.files.remove_link(&file.id).await.expect("removes");
        assert_eq!(s.files.sharing(&file.id).await.expect("asks").link, None);
        s.files.stop_sharing(&file.id).await.expect("stops");
        assert!(!s.files.item(&file.id).await.expect("asks").shared);
    })
    .await;
}

fn chrono_now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.expect("after 1970").as_secs()
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn what_the_account_has_can_be_read() {
    live(async |s| {
        let storage = s.files.storage().await.expect("asks");
        assert!(storage.files <= storage.used && storage.used <= storage.total);
        let shared = s.files.shared_with_me().await;
        shared.expect("lists what others share");
        s.files.invitations().await.expect("lists invitations");
        // What another program needs to show an item.
        let item = s.files.item(&s.folder.id).await.expect("asks");
        let page = s.files.web_page(&item).expect("a page");
        let start = page.strip_prefix("https://drive.proton.me/");
        assert!(start.expect("Proton's").contains("/folder/"));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn what_cannot_be_done_says_why() {
    live(async |s| {
        let (f, top) = (&s.files, &s.folder.id);
        let folder = s.make("Folder").await.id;
        let inside = f.create_folder(&folder, "Inside").await.expect("makes").id;
        let file = s.file(top, "a.txt", "a").await.id;
        let other = s.file(top, "b.txt", "b").await.id;
        let too_long = "x".repeat(256);
        for bad in ["", "  ", "a/b", &too_long] {
            assert_eq!(f.create_folder(top, bad).await, Err(Problem::BadName));
            assert_eq!(f.rename(&file, bad).await, Err(Problem::BadName));
            assert_eq!(f.copy_file(&file, top, bad).await, Err(Problem::BadName));
            assert_eq!(
                f.upload(top, bad, content("a")).await,
                Err(Problem::BadName)
            );
        }

        let taken = |id: &ItemId| Problem::NameTaken {
            existing: Some(id.clone()),
        };
        assert_eq!(f.rename(&other, "a.txt").await, Err(taken(&file)));
        assert_eq!(f.copy_file(&other, top, "a.txt").await, Err(taken(&file)));
        assert_eq!(
            f.upload(top, "a.txt", content("x")).await,
            Err(taken(&file))
        );
        s.file(&folder, "a.txt", "in the way").await;
        let one = std::slice::from_ref(&file);
        let moved = f.move_to(one, &folder).await.expect("asks").remove(0);
        assert!(
            matches!(moved.1, Err(Problem::NameTaken { .. })),
            "{moved:?}"
        );

        // The top folder, and a folder inside itself.
        let my_files = f.top();
        let all = std::slice::from_ref(&my_files);
        assert_eq!(f.trash(all).await, Err(Problem::TopFolder));
        assert_eq!(f.rename(&my_files, "x").await, Err(Problem::TopFolder));
        for target in [&folder, &inside] {
            let moved = f.move_to(std::slice::from_ref(&folder), target).await;
            let why = moved.expect_err("refused").to_string();
            assert_eq!(why, "A folder can't be moved into itself.");
        }

        // A folder where a file belongs, and the other way round.
        let version = f.upload_version(&folder, content("x")).await;
        assert_eq!(version, Err(Problem::NotAFile));
        let read = f.download(&folder, None, &mut Vec::new()).await;
        assert_eq!(read, Err(Problem::NotAFile));
        assert_eq!(f.list(&file).await, Err(Problem::NotAFolder));
        let copied = f.copy_file(&folder, top, "copy").await;
        assert_eq!(copied, Err(Problem::NotAFile));
        let read = f
            .download(&file, Some("no such version"), &mut Vec::new())
            .await;
        assert_eq!(read, Err(app_core::Problem::Gone.into()));
        assert_eq!(f.leave(&folder).await, Err(app_core::Problem::Gone.into()));
        assert_eq!(s.text(&file).await, "a", "nothing of this changed it");
        assert_eq!(f.search("  ").await, Ok(Vec::new()));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn versions_and_thumbnails_are_read() {
    live(async |s| {
        let file = s.file(&s.folder.id, "a.txt", "first").await;
        let second = s.files.upload_version(&file.id, content("second")).await;
        second.expect("uploads");
        let versions = s.files.versions(&file.id).await.expect("lists");
        assert_eq!((versions.len(), versions[0].current), (2, true));
        let old = &versions[1];
        assert_eq!((old.current, old.size), (false, Some(5)));
        let mut read = Vec::new();
        let done = s.files.download(&file.id, Some(&old.id), &mut read).await;
        done.expect("downloads");
        assert_eq!(read, b"first");
        s.files
            .restore_version(&file.id, &old.id)
            .await
            .expect("restores");
        assert_eq!(s.text(&file.id).await, "first");

        assert_eq!(s.files.thumbnail(&file.id).await, Ok(None));
        s.picture("dot.png").await;
        let listed = s.files.list(&s.folder.id).await.expect("lists");
        let dot = listed.iter().find(|item| item.name == "dot.png");
        let dot = dot.expect("is there");
        assert!(dot.has_thumbnail && !file.has_thumbnail);
        let small = s.files.thumbnail(&dot.id).await.expect("reads");
        assert_eq!(small.as_deref(), Some(common::DOT));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_computer_is_renamed_and_removed() {
    live(async |s| {
        let name = format!("Connectivity test {}", new_word());
        s.maker
            .with_computer(&name, async |id| {
                let find = async || {
                    let listed = s.files.computers().await.expect("lists");
                    listed.into_iter().find(|computer| computer.id == id)
                };
                let computer = find().await.expect("is there");
                assert_eq!(computer.name, name);
                assert!(s.names(&computer.folder).await.is_empty());
                let new = format!("{name} renamed");
                s.files.rename_computer(id, &new).await.expect("renames");
                assert_eq!(find().await.expect("is there").name, new);
                assert_eq!(s.files.rename_computer(id, "").await, Err(Problem::BadName));
                s.files.remove_computer(id).await.expect("removes");
                assert_eq!(find().await, None);
                assert_eq!(
                    s.files.remove_computer(id).await,
                    Err(app_core::Problem::Gone.into())
                );
            })
            .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_saved_link_is_listed_and_forgotten() {
    live(async |s| {
        let settings = LinkSettings {
            role: Role::View,
            password: Some("a test word".to_owned()),
            ends: None,
        };
        let link = s.files.set_link(&s.folder.id, &settings).await;
        let link = link.expect("makes a link");
        let id = s.maker.save_link(&link.url, "a test word").await;
        let find = async || {
            let listed = s.files.saved_links().await.expect("lists");
            listed.into_iter().find(|saved| saved.id == id)
        };
        let saved = find().await.expect("is listed");
        assert_eq!(
            (saved.name.as_str(), saved.is_folder),
            (s.folder.name.as_str(), true)
        );
        assert_eq!(saved.url, link.url);
        assert_eq!(saved.password.as_deref(), Some("a test word"));
        s.files.remove_saved_link(&id).await.expect("forgets");
        assert_eq!(find().await, None);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_folder_goes_up_and_comes_down_again() {
    live(async |s| {
        s.write("Trip/plan.txt", b"plan");
        s.write("Trip/Pictures/a.jpg", &vec![7; 300_000]);
        let trip = s.local.path().join("Trip");
        std::fs::create_dir(trip.join("Empty")).expect("makes");
        std::os::unix::fs::symlink(&trip, trip.join("loop")).expect("links");
        let up = s.run(s.upload(trip, IfTaken::Ask)).await;
        assert_eq!((up.status.clone(), up.done), (Status::Done, 300_004));
        let there = s.files.list(&s.folder.id).await.expect("lists").remove(0);
        assert_eq!(s.names(&there.id).await, ["Empty", "Pictures", "plan.txt"]);

        let to = s.local.path().join("down");
        std::fs::create_dir(&to).expect("makes");
        let down = Job::Download {
            account: s.account.id.clone(),
            item: there,
            version: None,
            to: to.clone(),
            if_taken: IfTaken::KeepBoth,
            merge: false,
            then_trash: false,
        };
        assert_eq!(s.run(down.clone()).await.result, Some(to.join("Trip")));
        let read = std::fs::read(to.join("Trip/plan.txt"));
        assert_eq!(read.expect("is there"), b"plan");
        let picture = std::fs::read(to.join("Trip/Pictures/a.jpg")).expect("is there");
        assert!(picture.iter().all(|byte| *byte == 7) && picture.len() == 300_000);
        // Nothing is replaced, and nothing half done is left.
        assert_eq!(s.run(down).await.result, Some(to.join("Trip (2)")));
        assert_eq!(
            std::fs::read_dir(to.join("Trip")).expect("reads").count(),
            3
        );
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn what_is_moved_leaves_its_old_place_last() {
    live(async |s| {
        let trip = s.local.path().join("Trip");
        s.write("Trip/plan.txt", b"plan");
        s.write("Trip/Pictures/a.jpg", &vec![7; 300_000]);
        let Job::Upload {
            from,
            account,
            folder,
            if_taken,
            ..
        } = s.upload(trip.clone(), IfTaken::Ask)
        else {
            panic!("not an upload");
        };
        let up = Job::Upload {
            from,
            account,
            folder,
            if_taken,
            then_delete: true,
        };
        assert_eq!(s.run(up).await.status, Status::Done);
        assert!(!trip.exists());
        let there = s.files.list(&s.folder.id).await.expect("lists").remove(0);
        assert_eq!(s.names(&there.id).await, ["Pictures", "plan.txt"]);

        // Out again. One name is taken, and that file is skipped: it stays.
        let to = s.local.path().join("down");
        std::fs::create_dir_all(to.join("Trip")).expect("makes");
        std::fs::write(to.join("Trip/plan.txt"), "mine").expect("writes");
        let down = Job::Download {
            account: s.account.id.clone(),
            item: there.clone(),
            version: None,
            to: to.clone(),
            if_taken: IfTaken::Skip,
            merge: true,
            then_trash: true,
        };
        assert_eq!(s.run(down).await.status, Status::Done);
        let read = |name| std::fs::read(to.join("Trip").join(name)).expect("is there");
        assert_eq!(read("plan.txt"), b"mine");
        assert_eq!(read("Pictures/a.jpg").len(), 300_000);
        assert_eq!(s.names(&there.id).await, ["plan.txt"]);
    })
    .await;
}

/// What a file manager does when something that was cut is pasted there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "calls Proton, on the test account"]
async fn another_program_moves_a_folder_out() {
    live(async |s| {
        let trip = s.files.create_folder(&s.folder.id, "Trip").await;
        let trip = trip.expect("makes");
        s.file(&trip.id, "plan.txt", "the plan").await;
        let stays = s.file(&s.folder.id, "stays.txt", "a copy").await;
        let handed = Handed::new(s.hub.clone(), &s.local.path().join("open"));
        let mut moved = handed.watch();
        let account = &s.account.id;
        let cut = handed.hand_out(&[(account.clone(), trip)], true);
        let copied = handed.hand_out(&[(account.clone(), stays)], false);
        let to = s.local.path().join("out");
        std::fs::create_dir(&to).expect("makes");
        for (how, places) in [("mv", cut), ("cp", copied)] {
            let run = tokio::process::Command::new(how)
                .args(places.expect("hands out"))
                .arg(&to)
                .output();
            let run = tokio::time::timeout(Duration::from_mins(2), run).await;
            let run = run.expect("is answered").expect("runs");
            assert!(run.status.success(), "{run:?}");
        }
        let read = |name| std::fs::read_to_string(to.join(name)).expect("is there");
        assert_eq!(read("Trip/plan.txt"), "the plan");
        assert_eq!(read("stays.txt"), "a copy");
        let told = moved.recv().await.expect("tells");
        assert_eq!((told.name.as_str(), told.result), ("Trip", Ok(())));
        assert_eq!(s.names(&s.folder.id).await, ["stays.txt"]);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_taken_name_is_the_users_choice() {
    live(async |s| {
        let new = s.write("a.txt", b"new");
        let old = s.file(&s.folder.id, "a.txt", "old").await;
        let id = s.transfers.start(s.upload(new.clone(), IfTaken::Ask));
        let asked = s.over(id).await;
        assert!(
            matches!(asked.status, Status::Failed(Problem::NameTaken { .. })),
            "{asked:?}"
        );
        s.transfers.try_again(id, Some(IfTaken::KeepBoth));
        assert_eq!(s.over(id).await.status, Status::Done);
        assert_eq!(s.names(&s.folder.id).await, ["a (2).txt", "a.txt"]);
        assert_eq!(
            s.run(s.upload(new.clone(), IfTaken::Skip)).await.status,
            Status::Done
        );
        assert_eq!(s.text(&old.id).await, "old");
        assert_eq!(
            s.run(s.upload(new, IfTaken::Replace)).await.status,
            Status::Done
        );
        assert_eq!(s.text(&old.id).await, "new");
        assert_eq!(s.files.versions(&old.id).await.expect("lists").len(), 2);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_transfer_is_paused_cancelled_and_tried_again() {
    live(async |s| {
        let big = vec![1; 9 * 1024 * 1024];
        let file = s.write("big.bin", &big);
        let id = s.transfers.start(s.upload(file, IfTaken::Ask));
        s.transfers.pause(id, true);
        tokio::time::sleep(Duration::from_secs(1)).await;
        let held = s.transfers.list().remove(0);
        assert_eq!(held.status, Status::Paused);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(s.transfers.list()[0].done, held.done, "nothing moves");
        s.transfers.cancel(id);
        assert_eq!(s.over(id).await.status, Status::Cancelled);
        assert!(
            s.names(&s.folder.id).await.is_empty(),
            "nothing half done is shown"
        );
        s.transfers.try_again(id, None);
        assert_eq!(s.over(id).await.status, Status::Done);
        let there = s.files.list(&s.folder.id).await.expect("lists").remove(0);
        let mut back = Vec::new();
        s.files
            .download(&there.id, None, &mut back)
            .await
            .expect("downloads");
        assert!(back.iter().all(|byte| *byte == 1) && back.len() == big.len());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_folder_is_copied_in_the_account() {
    live(async |s| {
        let from = s
            .files
            .create_folder(&s.folder.id, "From")
            .await
            .expect("makes");
        s.file(&from.id, "a.txt", "text").await;
        let copy = s.run(Job::Copy {
            account: s.account.id.clone(),
            item: from.clone(),
            to: s.account.id.clone(),
            folder: from.id.clone(),
            if_taken: IfTaken::Ask,
            then_trash: false,
        });
        // Into itself, which ends all the same.
        assert_eq!(copy.await.status, Status::Done);
        assert_eq!(s.names(&from.id).await, ["From", "a.txt"]);

        // A file, with every answer to a name that is taken.
        let to = s.make("To").await.id;
        let new = s.file(&s.folder.id, "b.txt", "new").await;
        let old = s.file(&to, "b.txt", "old").await;
        let copy = async |folder: &ItemId, if_taken: IfTaken, then_trash: bool| {
            let job = Job::Copy {
                account: s.account.id.clone(),
                item: new.clone(),
                to: s.account.id.clone(),
                folder: folder.clone(),
                if_taken,
                then_trash,
            };
            s.run(job).await.status
        };
        let asked = copy(&to, IfTaken::Ask, true).await;
        assert!(
            matches!(asked, Status::Failed(Problem::NameTaken { .. })),
            "{asked:?}"
        );
        assert_eq!(copy(&to, IfTaken::Skip, false).await, Status::Done);
        assert_eq!(s.text(&old.id).await, "old");
        assert_eq!(copy(&to, IfTaken::KeepBoth, false).await, Status::Done);
        assert_eq!(s.names(&to).await, ["b (2).txt", "b.txt"]);
        assert_eq!(copy(&to, IfTaken::Replace, false).await, Status::Done);
        assert_eq!(s.text(&old.id).await, "new");
        // Beside the original it always gets a number.
        assert_eq!(copy(&s.folder.id, IfTaken::Ask, false).await, Status::Done);
        assert_eq!(
            s.names(&s.folder.id).await,
            ["From", "To", "b (2).txt", "b.txt"]
        );
        // The original goes only once the copy is there.
        assert_eq!(copy(&from.id, IfTaken::Ask, true).await, Status::Done);
        assert_eq!(s.names(&s.folder.id).await, ["From", "To", "b (2).txt"]);
    })
    .await;
}
