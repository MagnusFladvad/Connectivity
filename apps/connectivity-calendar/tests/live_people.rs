//! Inviting people and answering invitations with the app, against the real
//! Proton on the test account (`docs/testing.md`). Both send emails, so they
//! run only when somebody agreed to it.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use app_testkit::{Page, Scheme};
use chrono::{Duration, Utc};
use common::{ask, does, live, new_word, soon};
use connectivity_calendar::{Answer, Role, written};
use proton_testkit::test_guests;
use serde_json::json;

/// What the title of an invitation for these tests starts with. Another
/// account sends it to the test account by hand.
const INVITED: &str = "Connectivity test";

/// Two emails to the first guest: an invitation, and that it is cancelled.
#[tokio::test]
#[ignore = "calls Proton, on the test account, and sends emails"]
async fn people_are_invited_in_the_page() {
    let guest = test_guests().remove(0);
    live(async |s| {
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.see("checkbox", s.name()).await;
        let day = Utc::now().date_naive() + Duration::days(7);
        page.click("button", "Go to date").await;
        page.set("Date", "Date", &day.to_string()).await;
        page.click("button", "Show").await;
        page.click("button", "New event").await;
        let calendar = format!("{}, in {}", s.name(), s.account.title());
        page.set("combobox", "Calendar", &calendar).await;
        let word = new_word();
        page.write("textbox", "Title", &word).await;
        page.write("textbox", "Email address", "nobody").await;
        page.click("button", "Add person").await;
        page.read("is not like someone@example.org").await;
        page.write("textbox", "Email address", &guest).await;
        page.click("button", "Add person").await;
        page.click("button", &format!("Remove {guest}")).await;
        // What was typed counts, also without the button.
        page.write("textbox", "Email address", &guest).await;
        page.click("button", "Save").await;
        page.see("dialog", "Save and invite people").await;
        page.check("who gets an invitation").await;
        page.click("button", "Save and send").await;
        page.read("The event is saved.").await;

        s.look_again().await;
        let found = s.service.everything(&s.calendar.id).await.expect("reads");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].role, &found[0].event.title), (Role::Host, &word));
        assert!(found[0].event.people.iter().any(|one| one.is(&guest)));

        page.write("searchbox", "Search events", &word).await;
        page.see("heading", &format!("Search: {word}")).await;
        page.until(
            "it is found",
            "(document.querySelector('.row')?.click(), !!document.querySelector('.detail'))",
        )
        .await;
        // The address stays out of what a failed test prints.
        page.see("link", "Email people").await;
        page.click("button", "Copy addresses").await;
        page.read("The addresses are copied.").await;
        page.click("button", "Delete").await;
        page.see("dialog", "Delete event").await;
        page.read("an email that it is cancelled").await;
        page.click("button", "Delete for good").await;
        page.read("Deleted.").await;
        s.look_again().await;
        let left = s.service.everything(&s.calendar.id).await.expect("reads");
        assert!(left.is_empty());
    })
    .await;
}

/// Answers every invitation for these tests in each way there is: three emails
/// to whoever sent it. Then it deletes the event.
#[tokio::test]
#[ignore = "calls Proton, on the test account, and sends emails"]
async fn an_invitation_is_answered() {
    live(async |s| {
        let open = async || {
            s.look_again().await;
            let today = Utc::now().date_naive();
            let found = s.hub.invitations(today, common::ZONE).await;
            let mut found = found.expect("lists the invitations").found;
            found.retain(|one| one.entry.event.title.starts_with(INVITED));
            found
        };
        let invitations = open().await;
        assert!(
            !invitations.is_empty(),
            "invite the test account to an event called \"{INVITED}\" first"
        );
        let now = async |id: &str| {
            s.look_again().await;
            s.hub.place(id).await.expect("is there").entry.role
        };
        for shown in invitations {
            let id = written(&shown);
            let site = s.site().await;
            let page = Page::open(site.link(), Scheme::Dark).await;
            // How many wait comes after the name, a moment later.
            page.until(
                "the invitations",
                "[...document.querySelectorAll('.side button')].some((one) => \
                 one.textContent.startsWith('Invitations') && (one.click(), true))",
            )
            .await;
            let title = &shown.entry.event.title;
            page.click("button", &format!("Show in calendar {title}"))
                .await;
            page.see("heading", "Are you coming?").await;
            page.check("an invitation").await;
            page.click("button", "Maybe").await;
            page.read("You answered maybe.").await;
            assert_eq!(now(&id).await, Role::Guest(Answer::Maybe));

            let tools = s.tools();
            let yes = json!({ "event": id, "answer": "yes" });
            let answer = does(&tools, "answer_invitation", yes).await;
            assert_eq!(answer["your_answer"], "yes");
            assert_eq!(answer["writable"], false);
            assert_eq!(now(&id).await, Role::Guest(Answer::Yes));

            let no = json!({ "event": id, "answer": "no" });
            let answer = does(&tools, "answer_invitation", no).await;
            assert_eq!(answer["your_answer"], "no");
            // It isn't the user's to change.
            let change = json!({ "event": id, "title": "x", "scope": "all" });
            let refused = ask(&tools, "change_event", change).await;
            let refused = refused.expect_err("is refused");
            assert!(refused.contains("who invited can change"), "says why");

            s.hub.delete_event(&id, None).await.expect("deletes it");
            soon("it is gone", async || open().await.is_empty()).await;
            assert!(s.hub.place(&id).await.is_err());
        }
    })
    .await;
}
