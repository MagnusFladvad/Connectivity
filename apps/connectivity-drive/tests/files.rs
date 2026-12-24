//! Files, folders, search and sharing through the neutral interface.

mod common;

use std::time::Duration;

use common::{FRIEND, Setup, content, names, sign_in};
use connectivity_drive::{Access, Invite, Kind, LinkSettings, Problem, Role, View};
use proton_fake::Fault;

#[tokio::test]
async fn files_are_named_moved_copied_and_deleted() {
    let s = Setup::new().await;
    let top = s.files.top();
    let letters = s
        .files
        .create_folder(&top, " Letters ")
        .await
        .expect("makes");
    assert_eq!(
        (letters.name.as_str(), letters.kind),
        ("Letters", Kind::Folder)
    );
    let file = s.file(&top, "a.txt", "hello").await;
    assert_eq!(file.size, Some(5));
    assert_eq!(file.changed, 1_761_136_496);

    let taken = s.files.create_folder(&top, "Letters").await;
    assert_eq!(
        taken,
        Err(Problem::NameTaken {
            existing: Some(letters.id.clone())
        })
    );
    for bad in ["", "  ", "a/b"] {
        assert_eq!(s.files.rename(&file.id, bad).await, Err(Problem::BadName));
    }
    s.files.rename(&file.id, "b.txt").await.expect("renames");
    let moved = s
        .files
        .move_to(std::slice::from_ref(&file.id), &letters.id)
        .await
        .expect("moves");
    assert_eq!(moved, [(file.id.clone(), Ok(()))]);
    let copy = s
        .files
        .copy_file(&file.id, &top, "copy.txt")
        .await
        .expect("copies");
    assert_eq!(s.text(&copy.id).await, "hello");
    assert_eq!(s.names(&letters.id).await, ["b.txt"]);
    let above = s.files.above(&file.id).await.expect("asks");
    assert_eq!(above.len(), 2);
    assert_eq!(above[1].id, letters.id);
    assert!(above[0].parent.is_none());

    // A folder doesn't go into itself, and the top folder stays.
    let inner = s
        .files
        .create_folder(&letters.id, "Inner")
        .await
        .expect("makes");
    let letters_only = std::slice::from_ref(&letters.id);
    assert!(s.files.move_to(letters_only, &inner.id).await.is_err());
    assert!(s.files.move_to(letters_only, &letters.id).await.is_err());
    assert_eq!(
        s.files.trash(std::slice::from_ref(&top)).await,
        Err(Problem::TopFolder)
    );

    // The trash gives back, and deletes only what is named.
    let two = [copy.id.clone(), file.id.clone()];
    s.files.trash(&two).await.expect("trashes");
    assert_eq!(s.files.trashed().await.expect("lists").len(), 2);
    s.files.restore(&two[..1]).await.expect("restores");
    s.files.delete_forever(&two[1..]).await.expect("deletes");
    assert!(s.files.trashed().await.expect("lists").is_empty());
    assert_eq!(s.names(&top).await, ["Letters", "copy.txt"]);
    assert_eq!(s.files.item(&file.id).await, Err(Problem::Gone));
}

#[tokio::test]
async fn versions_are_kept_read_and_restored() {
    let s = Setup::new().await;
    let file = s.file(&s.files.top(), "a.txt", "one").await;
    s.files
        .upload_version(&file.id, content("second"))
        .await
        .expect("uploads");
    let versions = s.files.versions(&file.id).await.expect("lists");
    assert_eq!(versions.len(), 2);
    assert_eq!((versions[0].current, versions[0].size), (true, Some(6)));
    let mut old = Vec::new();
    s.files
        .download(&file.id, Some(&versions[1].id), &mut old)
        .await
        .expect("downloads");
    assert_eq!(old, b"one");
    s.files
        .restore_version(&file.id, &versions[1].id)
        .await
        .expect("restores");
    assert_eq!(s.text(&file.id).await, "one");
}

#[tokio::test]
async fn search_finds_names_everywhere_and_keeps_up() {
    let s = Setup::new().await;
    let top = s.files.top();
    let deep = s.files.create_folder(&top, "Deep").await.expect("makes");
    let deeper = s
        .files
        .create_folder(&deep.id, "Budget folder")
        .await
        .expect("makes");
    let file = s.file(&deeper.id, "Old budget.ods", "x").await;
    s.file(&top, "budget.ods", "y").await;
    s.file(&top, "notes.txt", "z").await;
    let _computer = proton_testkit::add_computer(&s.fake, &s.keys().await, "budget laptop");

    let find = async |text: &str| -> Vec<String> {
        let found = s.files.search(text).await.expect("searches");
        found.into_iter().map(|item| item.name).collect()
    };
    assert_eq!(
        find("BUDGET").await,
        ["budget.ods", "Budget folder", "Old budget.ods"]
    );
    assert_eq!(find("ods old").await, ["Old budget.ods"]);
    assert!(find("").await.is_empty());
    assert!(find("nothing like it").await.is_empty());

    // Changes made here are seen at once.
    s.files.rename(&file.id, "plan.ods").await.expect("renames");
    assert_eq!(find("budget").await, ["budget.ods", "Budget folder"]);
    // What is in a trashed folder isn't found.
    s.files
        .trash(std::slice::from_ref(&deep.id))
        .await
        .expect("trashes");
    assert!(find("plan").await.is_empty());
    s.files
        .restore(std::slice::from_ref(&deep.id))
        .await
        .expect("restores");
    assert_eq!(find("plan").await, ["plan.ods"]);
    let recent = s.files.recent().await.expect("lists");
    assert_eq!(names(recent), ["budget.ods", "notes.txt", "plan.ods"]);

    // Started again, it reads what it stored and asks only for changes.
    let again = Setup::hub(&s.service, s.folder.path());
    let files = again.files(&s.account).await.expect("opens");
    s.fake.clear_requests();
    assert_eq!(files.search("plan").await.expect("searches").len(), 1);
    assert!(
        s.fake.requests_to("children").is_empty(),
        "nothing is listed again"
    );
    // The names are not on disk.
    let index = s
        .folder
        .path()
        .join(format!("drive/index-{}.json", s.account));
    let stored = std::fs::read_to_string(index).expect("is there");
    assert!(!stored.contains("plan.ods") && !stored.contains("budget"));
}

#[tokio::test]
async fn sharing_through_the_neutral_interface() {
    let s = Setup::new().await;
    let _friend = s.friend();
    let trip = s
        .files
        .create_folder(&s.files.top(), "Trip")
        .await
        .expect("makes");
    let invite = |email: &str| Invite {
        email: email.to_owned(),
        role: Role::View,
        message: Some("  ".to_owned()),
        names_item: true,
    };
    for bad in ["", "friend", "a b@example.com", "@example.com"] {
        assert_eq!(
            s.files.invite(&trip.id, &invite(bad)).await,
            Err(Problem::BadEmail)
        );
    }
    s.files
        .invite(&trip.id, &invite(FRIEND))
        .await
        .expect("invites");
    let sent = s.fake.requests_to("/invitations");
    let sent = sent.iter().find(|r| r.method == "POST").expect("sent");
    let details = &sent.json.as_ref().expect("a body")["EmailDetails"];
    assert_eq!(details["ItemName"], "Trip");
    assert!(details.get("Message").is_none(), "an empty message is none");

    let person = s
        .files
        .sharing(&trip.id)
        .await
        .expect("asks")
        .people
        .remove(0);
    assert_eq!((person.role, person.access), (Role::View, Access::Invited));
    s.files
        .invite_again(&trip.id, &person)
        .await
        .expect("sends again");
    s.files
        .set_role(&trip.id, &person, Role::Edit)
        .await
        .expect("changes");
    let settings = LinkSettings {
        role: Role::View,
        password: None,
        ends: None,
    };
    let link = s
        .files
        .set_link(&trip.id, &settings)
        .await
        .expect("makes a link");
    let sharing = s.files.sharing(&trip.id).await.expect("asks");
    assert_eq!(sharing.link, Some(link));
    assert_eq!(sharing.people[0].role, Role::Edit);
    assert_eq!(
        names(s.files.shared_by_me().await.expect("lists")),
        ["Trip"]
    );
    s.files.remove_link(&trip.id).await.expect("removes");
    s.files
        .remove_person(&trip.id, &person)
        .await
        .expect("removes");
    assert!(s.files.shared_by_me().await.expect("lists").is_empty());
    s.files
        .stop_sharing(&trip.id)
        .await
        .expect("nothing to stop is fine");
}

#[tokio::test]
async fn what_others_share_is_used_like_ones_own() {
    let s = Setup::new().await;
    let friend = s.friend();
    let keys = s.keys().await;
    let _cabin = friend.invite(&s.fake, &keys, "Cabin", drive_testkit::EDIT);
    let invitation = s.hub.invitations().await.expect("asks").found.remove(0).1;
    assert_eq!(
        (invitation.name.as_str(), invitation.from.as_str()),
        ("Cabin", FRIEND)
    );
    assert!(invitation.verified);
    s.files
        .answer_invitation(&invitation.id, true)
        .await
        .expect("accepts");

    let cabin = s.files.shared_with_me().await.expect("lists").remove(0);
    let list = s.file(&cabin.id, "list.txt", "wood").await;
    assert_eq!(s.names(&cabin.id).await, ["list.txt"]);
    assert_eq!(s.text(&list.id).await, "wood");
    let page = s.files.web_page(&list).expect("a page");
    assert!(page.starts_with("https://drive.proton.me/received-") && page.contains("/file/"));
    let link = s.files.set_link(
        &list.id,
        &LinkSettings {
            role: Role::View,
            password: None,
            ends: None,
        },
    );
    assert_eq!(link.await, Err(Problem::NotOwner));

    // Out of it only by copying.
    let top = s.files.top();
    assert!(
        s.files
            .move_to(std::slice::from_ref(&list.id), &top)
            .await
            .is_err()
    );
    s.files
        .copy_file(&list.id, &top, "list.txt")
        .await
        .expect("copies");
    assert_eq!(s.names(&top).await, ["list.txt"]);
    // Both at once, although they are in different places.
    let both = [
        list.id.clone(),
        s.files.list(&top).await.expect("lists")[0].id.clone(),
    ];
    let each = s.files.trash(&both).await.expect("trashes");
    assert!(each.len() == 2 && each.iter().all(|(_, result)| result.is_ok()));

    s.files.leave(&cabin.id).await.expect("leaves");
    assert!(s.files.shared_with_me().await.expect("lists").is_empty());
    assert_eq!(s.files.list(&cabin.id).await, Err(Problem::Gone));
    let _password = friend.save_link(&s.fake, &keys, "TOKEN", "Recipes", "");
    let saved = s.files.saved_links().await.expect("lists");
    assert_eq!(saved[0].name, "Recipes");
    s.files
        .remove_saved_link(&saved[0].id)
        .await
        .expect("forgets");
}

#[tokio::test]
async fn computers_and_storage() {
    let s = Setup::new().await;
    let _root = proton_testkit::add_computer(&s.fake, &s.keys().await, "laptop");
    let laptop = s.files.computers().await.expect("lists").remove(0);
    s.file(&laptop.folder, "on laptop.txt", "x").await;
    s.files
        .rename_computer(&laptop.id, "Stue-PC")
        .await
        .expect("renames");
    assert_eq!(s.files.computers().await.expect("lists")[0].name, "Stue-PC");
    let storage = s.files.storage().await.expect("asks");
    assert!(storage.used > 0 && storage.used < storage.total);
    s.files.remove_computer(&laptop.id).await.expect("removes");
    assert!(s.files.computers().await.expect("lists").is_empty());
}

#[tokio::test]
async fn one_failing_account_leaves_the_others() {
    let s = Setup::new().await;
    s.file(&s.files.top(), "a.txt", "x").await;
    s.fake.set_user_id("user-2");
    let second = sign_in(&s.fake, &s.service).await;
    assert_ne!(second, s.account);
    let recent = s.hub.view(&View::Recent).await.expect("asks");
    assert_eq!((recent.found.len(), recent.failed.len()), (2, 0));

    let accounts =
        accounts_client::Accounts::at(s.service.socket(), accounts_client::App::Accounts);
    accounts.pause(&second).await.expect("pauses");
    let deleted = s.hub.view(&View::Deleted).await.expect("asks");
    assert_eq!(deleted.failed.len(), 1);
    assert_eq!(deleted.failed[0].0.id, second);
    assert!(matches!(deleted.failed[0].1, Problem::Account(_)));

    // Left out of combined views, it isn't asked at all.
    accounts
        .set_combined(&second, false)
        .await
        .expect("changes");
    let shared = s.hub.view(&View::SharedByMe).await.expect("asks");
    assert!(shared.failed.is_empty());

    // Gone from Accounts, its index goes too.
    let index = |id| s.folder.path().join(format!("drive/index-{id}.json"));
    assert!(index(&second).exists());
    accounts.set_name(&s.account, "Test").await.expect("names");
    accounts.sign_out(&second).await.expect("signs out");
    s.hub.forget_gone().await.expect("forgets");
    assert!(!index(&second).exists() && index(&s.account).exists());
    assert_eq!(
        s.hub.find_account("test").await.expect("finds").id,
        s.account
    );
    assert!(s.hub.find_account("nobody").await.is_err());
    assert_eq!(s.hub.default_account().await.expect("finds").id, s.account);
}

#[tokio::test]
async fn an_index_that_is_too_old_or_broken_is_made_anew() {
    let s = Setup::new().await;
    s.file(&s.files.top(), "a.txt", "x").await;
    assert_eq!(s.files.search("a").await.expect("searches").len(), 1);
    let index = s
        .folder
        .path()
        .join(format!("drive/index-{}.json", s.account));
    let stored = std::fs::read_to_string(&index).expect("is there");
    let unknown = stored.replace("\"cursor\":\"event-", "\"cursor\":\"unknown-");
    assert_ne!(stored, unknown);
    for content in [unknown.as_str(), "{ broken"] {
        std::fs::write(&index, content).expect("writes");
        let hub = Setup::hub(&s.service, s.folder.path());
        let files = hub.files(&s.account).await.expect("opens");
        assert_eq!(files.search("a").await.expect("searches").len(), 1);
    }
}

#[tokio::test]
async fn problems_have_words_for_the_user() {
    let s = Setup::new().await;
    s.fake.inject(Fault::ApiError {
        path: "/folders".to_owned(),
        status: 422,
        code: 2011,
    });
    let refused = s.files.create_folder(&s.files.top(), "X").await;
    assert_eq!(
        refused,
        Err(Problem::Other("Proton said: injected error".to_owned()))
    );
    tokio::time::sleep(Duration::from_millis(1)).await;
}
