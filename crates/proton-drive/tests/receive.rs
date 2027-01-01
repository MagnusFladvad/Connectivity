//! What someone gets that the test account shares with (`docs/testing.md`).
//!
//! The receiver is a real account, so it only answers the test's invitations
//! and reads the test's folder, by their IDs ([`proton_testkit::Receiver`]).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use std::time::{Duration, UNIX_EPOCH};

use accounts_client::App;
use proton_api::{LinkId, SharedWithMe};
use proton_drive::{Access, Drive, FileContent, Letter, Person, Role};
use proton_testkit::{Receiver, TestAccount, in_test_folder, receiver_address};

/// Invites the receiver and returns the invitation.
async fn invite(drive: &Drive, item: &LinkId, to: &str) -> Person {
    let sent = drive
        .invite(item, to, Role::Viewer, Letter::default())
        .await;
    sent.expect("invites");
    let sharing = drive.sharing(item).await.expect("asks");
    let mut people = sharing.people.into_iter();
    let person = people.next().expect("is invited");
    assert_eq!(person.access, Access::Invited, "a Proton account is named");
    person
}

/// Keeps what is wrong for later: each run sends an email, so one run shows as
/// much as it can.
#[derive(Default)]
struct Wrong(Vec<String>);

impl Wrong {
    fn unless(&mut self, right: bool, what: &str) {
        println!("{what}: {right}");
        if !right {
            self.0.push(what.to_owned());
        }
    }
}

/// Asks a few times, as others may see a change a little later.
async fn soon(is_so: impl AsyncFn() -> bool) -> bool {
    for _ in 0..5 {
        if is_so().await {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    false
}

#[tokio::test]
#[ignore = "calls Proton, on the test account and one that receives"]
async fn a_declined_invitation_still_looks_open_to_the_sender() {
    let Some(to) = receiver_address() else {
        return;
    };
    let sender = TestAccount::find(App::Drive).await;
    let receiver = Receiver::find(&to, &sender).await;
    in_test_folder(async |drive, top| {
        let folder = drive.create_folder(top, "Shared").await.expect("makes");
        let folder = &folder.link_id;
        let person = invite(drive, folder, &to).await;
        receiver.decline(&person.id).await.expect("declines");
        // Proton doesn't tell the sender. It can be taken back as before.
        let people = drive.sharing(folder).await.expect("asks").people;
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].access, Access::Invited);
        let removed = drive.remove_person(folder, &people[0]).await;
        removed.expect("takes it back");
        let people = drive.sharing(folder).await.expect("asks").people;
        assert!(people.is_empty(), "nobody is invited");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account and one that receives"]
async fn an_invitation_is_accepted_and_the_folder_read() {
    let Some(to) = receiver_address() else {
        return;
    };
    let sender = TestAccount::find(App::Drive).await;
    let receiver = Receiver::find(&to, &sender).await;
    in_test_folder(async |drive, top| {
        let mut wrong = Wrong::default();
        let folder = drive.create_folder(top, "Shared").await.expect("makes");
        let folder = &folder.link_id;
        let content = FileContent {
            reader: &b"for you"[..],
            size: 7,
            modified: UNIX_EPOCH,
            way: None,
        };
        let uploaded = drive.upload_file(folder, "a.txt", content).await;
        uploaded.expect("uploads");

        let invited = invite(drive, folder, &to).await;
        match receiver.invitation(&invited.id).await {
            Ok(got) => {
                wrong.unless(got.name == "Shared", "the name is read");
                wrong.unless(got.is_folder, "it is a folder");
                wrong.unless(got.role == Role::Viewer, "it is to view");
                wrong.unless(got.verification.is_valid(), "it is proven who invites");
            }
            Err(error) => wrong.unless(false, &format!("the invitation is read ({error})")),
        }
        receiver.accept(&invited.id).await.expect("accepts");
        let mut people = drive.sharing(folder).await.expect("asks").people;
        wrong.unless(people.len() == 1, "one person has access");
        let member = people.pop().expect("has access");
        wrong.unless(member.access == Access::Member, "they are a member");

        let ids = std::slice::from_ref(folder);
        let details = drive.load_nodes(ids).await.expect("loads").details;
        let share = details[0].sharing.as_ref().expect("is shared");
        let item = SharedWithMe {
            volume_id: drive.volume_id().clone(),
            share_id: share.share_id.clone(),
            link_id: folder.clone(),
        };
        match receiver.open(&item).await {
            Ok(shared) => {
                wrong.unless(shared.item().name == "Shared", "the folder has its name");
                match shared.inside().await.as_deref() {
                    Ok([file]) => match shared.read(file).await {
                        Ok((text, verified)) => {
                            wrong.unless(text == b"for you", "the file is read");
                            wrong.unless(verified, "it is proven who made the file");
                        }
                        Err(error) => {
                            wrong.unless(false, &format!("the file is read ({error})"));
                        }
                    },
                    Ok(files) => {
                        wrong.unless(false, &format!("one file is there, not {}", files.len()));
                    }
                    Err(error) => {
                        wrong.unless(false, &format!("the folder is listed ({error})"));
                    }
                }
            }
            Err(error) => wrong.unless(false, &format!("the folder is opened ({error})")),
        }

        match drive.set_role(folder, &member, Role::Editor).await {
            Ok(()) => {
                let people = drive.sharing(folder).await.expect("asks").people;
                let edits = people.first().is_some_and(|one| one.role == Role::Editor);
                wrong.unless(edits, "they may edit now");
            }
            Err(error) => wrong.unless(false, &format!("they may edit now ({error})")),
        }
        let removed = drive.remove_person(folder, &member).await;
        removed.expect("ends it");
        let closed = soon(async || receiver.open(&item).await.is_err()).await;
        wrong.unless(closed, "it can't be opened any more");
        assert!(wrong.0.is_empty(), "wrong: {:#?}", wrong.0);
    })
    .await;
}
