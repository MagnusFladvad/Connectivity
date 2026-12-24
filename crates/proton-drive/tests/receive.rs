//! What someone gets that the test account shares with (`docs/testing.md`).
//!
//! The receiver is a real account, so it only answers the test's invitations
//! and reads the test's folder, by their IDs ([`proton_testkit::Receiver`]).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use std::time::UNIX_EPOCH;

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

#[tokio::test]
#[ignore = "calls Proton, on the test account and one that receives"]
async fn an_invitation_is_declined_or_accepted_and_the_folder_read() {
    let Some(to) = receiver_address() else {
        return;
    };
    let sender = TestAccount::find(App::Drive).await;
    let receiver = Receiver::find(&to, &sender).await;
    in_test_folder(async |drive, top| {
        let folder = drive.create_folder(top, "Shared").await.expect("makes");
        let folder = &folder.link_id;
        let content = FileContent {
            reader: &b"for you"[..],
            size: 7,
            modified: UNIX_EPOCH,
        };
        let uploaded = drive.upload_file(folder, "a.txt", content).await;
        uploaded.expect("uploads");

        let first = invite(drive, folder, &to).await;
        receiver.decline(&first.id).await.expect("declines");
        let sharing = drive.sharing(folder).await.expect("asks");
        assert!(sharing.people.is_empty(), "nobody has access");

        let second = invite(drive, folder, &to).await;
        let got = receiver.invitation(&second.id).await.expect("reads it");
        assert_eq!((got.name.as_str(), got.is_folder), ("Shared", true));
        assert_eq!(got.role, Role::Viewer);
        assert!(got.verification.is_valid(), "it is proven who invites");
        receiver.accept(&second.id).await.expect("accepts");
        let mut people = drive.sharing(folder).await.expect("asks").people;
        let member = people.pop().expect("has access");
        assert_eq!(member.access, Access::Member);

        let ids = std::slice::from_ref(folder);
        let details = drive.load_nodes(ids).await.expect("loads").details;
        let share = details[0].sharing.as_ref().expect("is shared");
        let item = SharedWithMe {
            volume_id: drive.volume_id().clone(),
            share_id: share.share_id.clone(),
            link_id: folder.clone(),
        };
        let shared = receiver.open(&item).await.expect("opens");
        assert_eq!(shared.item().name, "Shared");
        let inside = shared.inside().await.expect("lists");
        assert_eq!(inside.len(), 1);
        let (text, verified) = shared.read(&inside[0]).await.expect("reads");
        assert_eq!((text.as_slice(), verified), (&b"for you"[..], true));

        let changed = drive.set_role(folder, &member, Role::Editor).await;
        changed.expect("changes what a member may do");
        let people = drive.sharing(folder).await.expect("asks").people;
        assert_eq!(people[0].role, Role::Editor);
        drive
            .remove_person(folder, &people[0])
            .await
            .expect("ends it");
        assert!(receiver.open(&item).await.is_err(), "it can't be opened");
    })
    .await;
}
