//! Inviting people from every side of the app, on the test account
//! (`docs/testing.md`). It sends five emails to someone who agreed to get them.
//! That person never has to answer, and nothing is done as them.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use std::sync::Arc;

use app_testkit::{Page, Scheme};
use common::{Live, ask, does, live, soon};
use connectivity_drive::mcp::DriveTools;
use connectivity_drive::{Access, Invite, Person, Problem, Role};
use proton_testkit::receiver_address;
use serde_json::json;

async fn person(s: &Live) -> Option<Person> {
    let place = s.hub.place(&s.path("/Trip")).await.expect("is there");
    let sharing = s.files.sharing(&place.item.id).await.expect("asks");
    sharing.people.into_iter().next()
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_assistant_invites_someone() {
    let Some(email) = receiver_address() else {
        return;
    };
    live(async |s| {
        let a = &DriveTools::new(Arc::clone(&s.hub));
        let trip = s.make("Trip").await;
        let item = s.path("/Trip");
        let invite = json!({
            "item": item, "email": email, "role": "view",
            "message": "This is a test of Connectivity.", "name_in_email": true,
        });
        does(a, "invite", invite.clone()).await;
        let twice = ask(a, "invite", invite).await.expect_err("refused");
        assert!(twice.ends_with("has been invited already."));
        let invited = person(s).await.expect("is listed");
        assert_eq!(
            (invited.role, invited.access),
            (Role::View, Access::Invited)
        );
        let role = json!({ "item": item, "email": email, "role": "edit" });
        does(a, "set_role", role).await;
        let who = json!({ "item": item, "email": email });
        does(a, "invite_again", who.clone()).await;
        let sharing = does(a, "get_sharing", json!({ "item": item })).await;
        assert_eq!(sharing["people"][0]["role"], "edit");
        assert_eq!(sharing["people"][0]["state"], "invited");
        does(a, "remove_person", who).await;
        assert_eq!(person(s).await, None);

        // What is not an address is never sent.
        for bad in ["", "someone", "a@b", "a b@example.org"] {
            let invite = Invite {
                email: bad.to_owned(),
                role: Role::View,
                message: None,
                names_item: false,
            };
            let refused = s.files.invite(&trip.id, &invite).await;
            assert_eq!(refused, Err(Problem::BadEmail), "{bad}");
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn someone_is_invited_from_the_terminal() {
    let Some(email) = receiver_address() else {
        return;
    };
    live(async |s| {
        s.make("Trip").await;
        let trip = s.path("/Trip");
        let words = [
            "share",
            &trip,
            &email,
            "view",
            "--message",
            "This is a test.",
            "--name-in-email",
        ];
        assert_eq!(s.says(&words).await, "Invited.\n");
        assert_eq!(
            s.says(&["share", &trip, &email, "edit"]).await,
            "Changed.\n"
        );
        let sharing = s.says(&["sharing", &trip]).await;
        assert!(sharing.contains("edit, invited"));
        assert_eq!(s.says(&["unshare", &trip, &email]).await, "Removed.\n");
        assert_eq!(s.says(&["sharing", &trip]).await, "Only you can open it.\n");
        let again = s.refuses(&["unshare", &trip, &email]).await;
        assert!(again.starts_with("It is not shared with"));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn someone_is_invited_on_the_page() {
    let Some(email) = receiver_address() else {
        return;
    };
    live(async |s| {
        s.make("Trip").await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Dark).await;
        page.click("button", &s.folder.name).await;
        page.click("button", "Trip").await;
        page.see("heading", "Trip").await;
        page.click("button", "Share").await;
        page.see("heading", "Share Trip").await;
        page.read("Nobody else.").await;

        // Nothing is sent, and what was typed stays.
        page.write("textbox", "Email", "someone").await;
        page.click("button", "Invite").await;
        page.read("That is not an email address.").await;
        page.click("button", "Close").await;

        page.write("textbox", "Email", &email).await;
        page.set("combobox", "They can", "Edit").await;
        page.write("textbox", "Message", "This is a test.").await;
        page.click("switch", "Include the name in the email").await;
        page.click("button", "Invite").await;
        page.read("Status: invited.").await;
        assert_eq!(person(s).await.expect("is listed").role, Role::Edit);
        page.check("someone invited").await;

        page.set("combobox", &format!("{email} can"), "View").await;
        soon("the role is changed", async || {
            person(s)
                .await
                .is_some_and(|person| person.role == Role::View)
        })
        .await;
        page.click("button", "Send again").await;
        page.read("The invitation is sent again.").await;
        page.click("button", "Remove").await;
        page.read("Nobody else.").await;
        assert_eq!(person(s).await, None);
    })
    .await;
}
