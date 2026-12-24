//! Sharing with people and by link, against the fake Proton with real keys.
//! Not tested against Proton itself yet.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use drive_testkit::{EDIT, Friend, VIEW};
use proton_auth::AccountKeys;
use proton_drive::{
    Access, Drive, DriveError, FileContent, Letter, LinkSettings, Node, Role, Verification,
};
use proton_fake::{FakeProton, Fault};

const FRIEND: &str = "friend@proton.me";
const OUTSIDER: &str = "someone@example.com";

struct Setup {
    fake: FakeProton,
    keys: AccountKeys,
    drive: Drive,
    friend: Friend,
}

async fn setup() -> Setup {
    let fake = proton_testkit::start().await;
    let (api, keys) = proton_testkit::signed_in(&fake).await;
    let friend = Friend::new(&fake, FRIEND);
    let drive = Drive::open(Arc::new(api), &keys, "test")
        .await
        .expect("opens");
    Setup {
        fake,
        keys,
        drive,
        friend,
    }
}

fn text(data: &[u8]) -> FileContent<&[u8]> {
    FileContent {
        reader: data,
        size: data.len() as u64,
        modified: UNIX_EPOCH + Duration::from_secs(1_761_136_496),
    }
}

impl Setup {
    async fn folder(&self, name: &str) -> Node {
        let root = &self.drive.root().link_id;
        self.drive.create_folder(root, name).await.expect("creates")
    }
}

fn plain_link() -> LinkSettings {
    LinkSettings {
        role: Role::Viewer,
        password: None,
        expires: None,
    }
}

#[tokio::test]
async fn a_folder_is_shared_with_people_who_get_other_roles_and_lose_access() {
    let s = setup().await;
    let folder = s.folder("Trip").await;
    let id = &folder.link_id;
    let none = s.drive.sharing(id).await.expect("asks");
    assert!(none.people.is_empty() && none.link.is_none());

    s.drive
        .invite(
            id,
            FRIEND,
            Role::Viewer,
            Letter {
                message: Some("Have a look"),
                names_item: false,
            },
        )
        .await
        .expect("invites");
    s.drive
        .invite(id, OUTSIDER, Role::Editor, Letter::default())
        .await
        .expect("invites someone without Proton");
    let again = s
        .drive
        .invite(id, "Friend@proton.me", Role::Editor, Letter::default())
        .await;
    assert!(
        matches!(again, Err(DriveError::AlreadyInvited(_))),
        "{again:?}"
    );
    let sent = &s.fake.requests_to("/invitations")[1..];
    let sent = sent.iter().find(|r| r.method == "POST").expect("sent");
    let details = &sent.json.as_ref().expect("a body")["EmailDetails"];
    assert_eq!(details["Message"], "Have a look");
    assert!(
        details.get("ItemName").is_none(),
        "Proton never sees the name"
    );

    let people = s.drive.sharing(id).await.expect("lists").people;
    let seen: Vec<_> = people
        .iter()
        .map(|p| (p.email.as_str(), p.role, p.access))
        .collect();
    assert_eq!(
        seen,
        [
            (FRIEND, Role::Viewer, Access::Invited),
            (OUTSIDER, Role::Editor, Access::NeedsAccount),
        ]
    );
    let listed = s.drive.shared_by_me().await.expect("lists");
    assert_eq!(listed.nodes.len(), 1);
    assert!(listed.nodes[0].shared);
    assert_eq!(listed.nodes[0].name, "Trip");

    s.drive
        .resend_invitation(id, &people[0])
        .await
        .expect("resends");
    s.drive
        .set_role(id, &people[0], Role::Editor)
        .await
        .expect("changes");
    assert!(s.fake.accept_as(FRIEND));
    let member = s.drive.sharing(id).await.expect("lists").people.remove(0);
    assert_eq!((member.access, member.role), (Access::Member, Role::Editor));
    s.drive
        .set_role(id, &member, Role::Viewer)
        .await
        .expect("changes");
    s.drive.remove_person(id, &member).await.expect("removes");
    assert_eq!(s.drive.shared_by_me().await.expect("lists").nodes.len(), 1);
    // The last one out: the item isn't shared any more.
    s.drive
        .remove_person(id, &people[1])
        .await
        .expect("takes it back");
    assert!(
        s.drive
            .shared_by_me()
            .await
            .expect("lists")
            .nodes
            .is_empty()
    );
}

#[tokio::test]
async fn an_outside_invitation_is_completed_only_if_it_is_ours() {
    let s = setup().await;
    let folder = s.folder("Trip").await;
    let id = &folder.link_id;
    s.drive
        .invite(id, OUTSIDER, Role::Editor, Letter::default())
        .await
        .expect("invites");
    s.fake.register_invited(OUTSIDER);
    let _now_has_keys = Friend::new(&s.fake, OUTSIDER);
    let person = s.drive.sharing(id).await.expect("lists").people.remove(0);
    assert_eq!(person.access, Access::HasAccountNow);
    s.drive
        .complete_invitation(id, &person)
        .await
        .expect("completes");
    let people = s.drive.sharing(id).await.expect("lists").people;
    assert_eq!(people.len(), 1);
    assert_eq!(
        (people[0].access, people[0].role),
        (Access::Invited, Role::Editor)
    );

    // An address nobody here invited: its signature is another's.
    let other = s.folder("Other").await;
    s.drive
        .invite(
            &other.link_id,
            "a@example.com",
            Role::Viewer,
            Letter::default(),
        )
        .await
        .expect("invites");
    s.fake.change_invited("a@example.com", FRIEND);
    let person = s
        .drive
        .sharing(&other.link_id)
        .await
        .expect("lists")
        .people
        .remove(0);
    let refused = s.drive.complete_invitation(&other.link_id, &person).await;
    assert!(
        matches!(refused, Err(DriveError::Integrity(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_public_link_keeps_its_address_when_it_changes() {
    let s = setup().await;
    let folder = s.folder("Trip").await;
    let id = &folder.link_id;
    let made = s
        .drive
        .set_link(id, &plain_link())
        .await
        .expect("makes a link");
    let (address, random) = made.url.split_once('#').expect("a password in the address");
    assert!(address.starts_with("https://drive.proton.me/urls/"));
    assert_eq!(random.len(), 12);
    assert_eq!(
        s.drive.sharing(id).await.expect("reads").link,
        Some(made.clone())
    );

    let settings = LinkSettings {
        role: Role::Editor,
        password: Some("sommerferie".to_owned()),
        expires: Some(1_900_000_000),
    };
    let changed = s.drive.set_link(id, &settings).await.expect("changes it");
    assert_eq!(changed.url, made.url);
    let stored = s
        .drive
        .sharing(id)
        .await
        .expect("reads")
        .link
        .expect("a link");
    assert_eq!(stored, changed);
    assert_eq!(stored.password.as_deref(), Some("sommerferie"));
    assert_eq!(stored.expires, Some(1_900_000_000));

    s.drive.remove_link(id).await.expect("removes");
    assert_eq!(s.drive.sharing(id).await.expect("reads").link, None);
    assert!(
        s.drive
            .shared_by_me()
            .await
            .expect("lists")
            .nodes
            .is_empty()
    );
}

#[tokio::test]
async fn stopping_ends_the_link_and_everyones_access() {
    let s = setup().await;
    let folder = s.folder("Trip").await;
    let id = &folder.link_id;
    s.drive
        .set_link(id, &plain_link())
        .await
        .expect("makes a link");
    s.drive
        .invite(id, FRIEND, Role::Viewer, Letter::default())
        .await
        .expect("invites");
    s.drive.stop_sharing(id).await.expect("stops");
    let after = s.drive.sharing(id).await.expect("asks");
    assert!(after.people.is_empty() && after.link.is_none());
    s.drive
        .stop_sharing(id)
        .await
        .expect("nothing to stop is fine");
}

#[tokio::test]
async fn an_item_shared_meanwhile_uses_that_share() {
    let s = setup().await;
    let folder = s.folder("Trip").await;
    s.drive
        .invite(&folder.link_id, FRIEND, Role::Viewer, Letter::default())
        .await
        .expect("invites");
    s.drive
        .set_link(&folder.link_id, &plain_link())
        .await
        .expect("adds a link");
    let created = s.fake.requests_to("/shares");
    let created = created
        .iter()
        .filter(|r| r.method == "POST" && r.path.ends_with("volume-1/shares"));
    assert_eq!(created.count(), 1);

    let root = s
        .drive
        .invite(
            &s.drive.root().link_id,
            FRIEND,
            Role::Viewer,
            Letter::default(),
        )
        .await;
    assert!(matches!(root, Err(DriveError::IsRoot)), "{root:?}");
    s.fake.inject(Fault::ApiError {
        path: "volume-1/shares".to_owned(),
        status: 422,
        code: 2011,
    });
    let other = s.folder("Other").await;
    let failed = s.drive.set_link(&other.link_id, &plain_link()).await;
    assert!(matches!(failed, Err(DriveError::Api(_))), "{failed:?}");
}

#[tokio::test]
async fn an_invitation_is_read_accepted_used_and_left() {
    let s = setup().await;
    let folder = s.friend.invite(&s.fake, &s.keys, "Cabin", EDIT);
    let _unwanted = s.friend.invite(&s.fake, &s.keys, "Spam", VIEW);
    let _third = s
        .friend
        .invite(&s.fake, &s.keys, "Third, on the next page", VIEW);
    let received = s.drive.received_invitations().await.expect("lists");
    assert_eq!(received.len(), 3);
    let cabin = &received[0];
    assert_eq!((cabin.name.as_str(), cabin.role), ("Cabin", Role::Editor));
    assert_eq!(cabin.invited_by, FRIEND);
    assert_eq!(cabin.verification, Verification::Valid);
    assert!(cabin.is_folder);
    assert!(s.drive.shared_with_me().await.expect("lists").is_empty());

    s.drive.accept_invitation(&cabin.id).await.expect("accepts");
    s.drive
        .decline_invitation(&received[1].id)
        .await
        .expect("declines");
    assert_eq!(
        s.drive.received_invitations().await.expect("lists").len(),
        1
    );
    let shared = s.drive.shared_with_me().await.expect("lists");
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].link_id.as_str(), folder);

    let cabin = s.drive.open_shared(&shared[0]).await.expect("opens");
    assert!(cabin.is_shared_with_me());
    let root = cabin.root().clone();
    assert_eq!((root.name.as_str(), root.parent_id), ("Cabin", None));
    assert!(root.name_verified.is_valid() && root.key_verified.is_valid());
    let file = cabin
        .upload_file(&root.link_id, "list.txt", text(b"wood"))
        .await
        .expect("uploads");
    let listed = cabin.list_folder(&root.link_id).await.expect("lists");
    assert_eq!(listed.nodes.len(), 1);
    // A copy in the account's own files, made by Proton.
    let mine = s.drive.root().link_id.clone();
    let copy = cabin
        .copy_file_to(&file.link_id, &s.drive, &mine, "my list.txt")
        .await
        .expect("copies");
    assert_eq!(copy.parent_id, Some(mine));
    let mut out = Vec::new();
    s.drive.download(&copy, &mut out).await.expect("downloads");
    assert_eq!(out, b"wood");
    let mut out = Vec::new();
    cabin
        .download(&listed.nodes[0], &mut out)
        .await
        .expect("downloads");
    assert_eq!(out, b"wood");
    // Loaded again, the folder above it stays out of sight.
    let again = cabin
        .load_nodes(std::slice::from_ref(&root.link_id))
        .await
        .expect("loads");
    assert_eq!(again.nodes[0].parent_id, None);
    assert!(matches!(
        cabin.rename(&root.link_id, "Mine").await,
        Err(DriveError::IsRoot)
    ));
    let link = cabin.set_link(&file.link_id, &plain_link()).await;
    assert!(matches!(link, Err(DriveError::NotOwner)), "{link:?}");

    // The two drives' trash and changes are apart.
    cabin
        .trash(std::slice::from_ref(&file.link_id))
        .await
        .expect("trashes")[0]
        .result
        .as_ref()
        .expect("done");
    assert_eq!(cabin.trashed().await.expect("lists").nodes.len(), 1);
    assert!(s.drive.trashed().await.expect("lists").nodes.is_empty());

    cabin.leave().await.expect("leaves");
    assert!(s.drive.shared_with_me().await.expect("lists").is_empty());
}

#[tokio::test]
async fn a_forged_invitation_shows_as_unverified() {
    let s = setup().await;
    let _folder = s.friend.invite(&s.fake, &s.keys, "Cabin", VIEW);
    // Someone else's key under the friend's address.
    let _other = Friend::new(&s.fake, FRIEND);
    let received = s.drive.received_invitations().await.expect("lists");
    assert!(!received[0].verification.is_valid());
}

#[tokio::test]
async fn saved_links_show_their_name_and_address() {
    let s = setup().await;
    let random = s
        .friend
        .save_link(&s.fake, &s.keys, "TOKEN1", "Recipes", "kake");
    let plain = s.friend.save_link(&s.fake, &s.keys, "TOKEN2", "Songs", "");
    let saved = s.drive.saved_links().await.expect("lists");
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].name, "Recipes");
    assert_eq!(
        saved[0].url,
        format!("https://drive.proton.me/urls/TOKEN1#{random}")
    );
    assert_eq!(saved[0].password.as_deref(), Some("kake"));
    assert_eq!(
        saved[1].url,
        format!("https://drive.proton.me/urls/TOKEN2#{plain}")
    );
    assert_eq!(saved[1].password, None);
    s.drive.remove_saved_link("TOKEN1").await.expect("forgets");
    assert_eq!(s.drive.saved_links().await.expect("lists").len(), 1);
}
