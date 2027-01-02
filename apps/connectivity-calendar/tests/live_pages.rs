//! The pages, as a person uses them in a browser, against the real Proton on
//! the test account (`docs/testing.md`). Every page is also checked for
//! accessibility.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use app_testkit::{Page, Scheme};
use common::{Live, ask, day, event, ids, live, new_word, soon, these, time};
use connectivity_calendar::{Alert, Answer, Moment, Person};
use serde_json::json;

/// The page on a day of March 2027.
async fn on(page: &Page, day: &str) {
    page.click("button", "Go to date").await;
    page.set("Date", "Date", day).await;
    page.click("button", "Show").await;
}

/// A calendar of the test's account, as the page writes it.
fn in_account(s: &Live, name: &str) -> String {
    format!("{name}, in {}", s.account.title())
}

impl Live {
    /// What the button of an event is called.
    fn button(&self, title: &str, when: &str) -> String {
        format!("{title}, {when}, {}", in_account(self, self.name()))
    }
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_event_is_made_changed_and_deleted_in_the_page() {
    live(async |s| {
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.see("checkbox", s.name()).await;
        on(&page, "2027-03-10").await;
        page.see("heading", "March 2027").await;
        page.click("button", "New event").await;
        page.see("heading", "New event").await;
        page.focused("Title").await;
        page.check("a new event").await;
        let calendar = in_account(s, s.name());
        page.set("combobox", "Calendar", &calendar).await;
        page.write("textbox", "Title", "Choir").await;
        page.write("textbox", "Where", "Storgata 1").await;
        page.write("textbox", "Note", "https://meet.jit.si/connectivity-test")
            .await;
        page.set("InputTime", "Start time", "18:00").await;
        page.set("InputTime", "End time", "17:00").await;
        page.click("button", "Save").await;
        page.read("The event ends before it starts.").await;
        page.check("a wrong event").await;
        page.set("InputTime", "End time", "20:00").await;
        page.set("combobox", "Alerts", "Only for this event").await;
        page.read("No alert.").await;
        page.set("combobox", "Another alert", "30 minutes before")
            .await;
        page.click("button", "Add alert").await;
        page.see("button", "Remove alert: 30 minutes before").await;
        page.set("combobox", "Another alert", "1 day before").await;
        page.set("combobox", "Tell me by", "Email").await;
        page.click("button", "Add alert").await;
        page.check("alerts").await;
        page.click("button", "Remove alert: 30 minutes before")
            .await;
        page.click("button", "Save").await;

        let when = "Wed 10 March 2027, 18:00 to 20:00";
        page.click("button", &s.button("Choir", when)).await;
        page.see("heading", "Choir").await;
        page.read("1 day before, by email").await;
        page.see("link", "Join call").await;
        page.check("an event").await;
        assert_eq!(s.march().await, these(&[("Choir", "03-10 18:00")]));

        page.click("button", "Edit").await;
        page.see("heading", "Edit event").await;
        page.write("textbox", "Title", "Practice").await;
        // The end follows the start.
        page.set("Date", "Starts", "2027-03-12").await;
        page.set("Date", "Ends", "2027-03-12").await;
        page.set("Date", "Starts", "2027-03-11").await;
        page.set("combobox", "Time zone of the event", "Asia/Tokyo")
            .await;
        page.set("combobox", "Time zone of the event", "Europe/Oslo")
            .await;
        page.set("combobox", "Color", "Fern").await;
        page.click("button", "Save").await;
        let when = "Thu 11 March 2027, 18:00 to 20:00";
        page.see("button", &s.button("Practice", when)).await;
        let color = s.shown("Practice").await.entry.event.color;
        assert_eq!(color.as_deref(), Some("#3CBB3A"));
        page.click("button", &s.button("Practice", when)).await;
        page.click("button", "Duplicate").await;
        page.see("heading", "New event").await;
        page.click("checkbox", "All day").await;
        page.set("Date", "Last day", "2027-03-12").await;
        page.write("textbox", "Title", "Weekend").await;
        page.click("button", "Save").await;
        let when = "Thu 11 March 2027 to Fri 12 March 2027, all day";
        page.see("button", &s.button("Weekend", when)).await;
        let both = [("Weekend", "03-11 00:00"), ("Practice", "03-11 18:00")];
        assert_eq!(s.march().await, these(&both));

        page.click("button", &s.button("Weekend", when)).await;
        page.click("button", "Delete").await;
        page.see("dialog", "Delete event").await;
        page.check("deleting an event").await;
        page.click("button", "Delete for good").await;
        page.gone("button", &s.button("Weekend", when)).await;
        page.gone("heading", "Weekend").await;
        assert_eq!(s.march().await, these(&[("Practice", "03-11 18:00")]));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn repeats_are_made_changed_and_deleted_in_the_page() {
    live(async |s| {
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Dark).await;
        page.see("checkbox", s.name()).await;
        on(&page, "2027-03-02").await;
        page.click("button", "New event").await;
        let calendar = in_account(s, s.name());
        page.set("combobox", "Calendar", &calendar).await;
        page.write("textbox", "Title", "Run").await;
        page.set("InputTime", "Start time", "07:00").await;
        page.set("InputTime", "End time", "08:00").await;
        for (every, unit) in [("day", "days"), ("month", "months"), ("year", "years")] {
            page.set("combobox", "Repeats", &format!("Every {every}"))
                .await;
            page.see("spinbutton", &format!("Every how many {unit}"))
                .await;
            if every == "month" {
                page.set("combobox", "On", "The first Tuesday").await;
                page.check("a monthly event").await;
            }
        }
        page.set("combobox", "Repeats", "Every week").await;
        page.write("spinbutton", "Every how many weeks", "1").await;
        page.click("checkbox", "Friday").await;
        page.set("combobox", "Stops", "On a day").await;
        page.set("Date", "The last day it can repeat", "2027-03-31")
            .await;
        page.set("combobox", "Stops", "After some times").await;
        page.write("spinbutton", "How many times", "6").await;
        page.check("a repeating event").await;
        page.click("button", "Save").await;
        let run = |when: &str| s.button("Run", &format!("{when}, 07:00 to 08:00"));
        page.see("button", &run("Fri 19 March 2027")).await;
        assert_eq!(s.march().await.len(), 6);

        page.click("button", &run("Fri 5 March 2027")).await;
        page.read("Every week on Tuesday and Friday, 6 times").await;
        page.click("button", "Edit").await;
        page.write("textbox", "Title", "Swim").await;
        page.click("button", "Save").await;
        page.see("dialog", "Change repeating event").await;
        page.check("which to change").await;
        page.click("button", "This event").await;
        page.see(
            "button",
            &s.button("Swim", "Fri 5 March 2027, 07:00 to 08:00"),
        )
        .await;
        page.click("button", &run("Tue 16 March 2027")).await;
        page.click("button", "Delete").await;
        page.see("dialog", "Delete repeating event").await;
        page.check("which to delete").await;
        page.click("button", "This and later").await;
        page.gone("button", &run("Fri 19 March 2027")).await;
        let left = [
            ("Run", "03-02 07:00"),
            ("Swim", "03-05 07:00"),
            ("Run", "03-09 07:00"),
            ("Run", "03-12 07:00"),
        ];
        assert_eq!(s.march().await, these(&left));
        page.click("button", &run("Tue 2 March 2027")).await;
        page.click("button", "Delete").await;
        page.click("button", "All events").await;
        page.gone("button", &run("Tue 2 March 2027")).await;
        page.gone(
            "button",
            &s.button("Swim", "Fri 5 March 2027, 07:00 to 08:00"),
        )
        .await;
        assert_eq!(s.march().await, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn the_views_show_what_is_there() {
    live(async |s| {
        let word = new_word();
        for hour in 8..13 {
            let at = |hour: u32| time(&format!("2027-03-17 {hour:02}:00"));
            s.add(event(&format!("{word} {hour}"), at(hour), at(hour + 1)))
                .await;
        }
        let (first, last) = (
            Moment::Day(day("2027-03-16")),
            Moment::Day(day("2027-03-19")),
        );
        s.add(event("Trip", first, last)).await;
        let short = event("Short", time("2027-03-17 08:30"), time("2027-03-17 08:35"));
        s.add(short).await;
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.see("checkbox", s.name()).await;
        on(&page, "2027-03-17").await;
        let trip = s.button("Trip", "Tue 16 March 2027 to Thu 18 March 2027, all day");
        page.see("button", &trip).await;
        page.check("a full month").await;
        page.click("button", "Week").await;
        let short = s.button("Short", "Wed 17 March 2027, 08:30 to 08:35");
        page.see("button", &short).await;
        page.see("button", &trip).await;
        page.check("a full week").await;
        page.click("button", "Day").await;
        page.see("button", &short).await;
        page.check("a full day").await;
        // In Tokyo it is the afternoon.
        page.click("button", "Settings").await;
        page.set("combobox", "Time zone", "Asia/Tokyo").await;
        page.click("button", "Calendar").await;
        let there = s.button("Short", "Wed 17 March 2027, 16:30 to 16:35");
        page.click("button", &there).await;
        page.read("08:30 in Europe/Oslo").await;
        page.click("button", "Close event").await;

        page.click("checkbox", s.name()).await;
        page.gone("button", &there).await;
        let shown = async || {
            s.calendar_now(&s.calendar.id)
                .await
                .expect("is there")
                .shown
        };
        soon("it is hidden", async || !shown().await).await;
        page.click("checkbox", s.name()).await;
        page.see("button", &there).await;
        soon("it is shown again", shown).await;

        page.write("searchbox", "Search events", &format!("{word} 9"))
            .await;
        page.see("heading", &format!("Search: {word} 9")).await;
        page.read(&format!("{word} 9")).await;
        page.check("what a search found").await;
        page.write("searchbox", "Search events", &new_word()).await;
        page.read("No event has these words.").await;

        // What changes elsewhere appears, at the latest after a refresh.
        page.click("button", "Calendar").await;
        s.add(event(
            "Late",
            time("2027-03-17 21:00"),
            time("2027-03-17 22:00"),
        ))
        .await;
        page.click("button", "Next day").await;
        page.click("button", "Settings").await;
        page.click("button", "Refresh").await;
        page.click("button", "Calendar").await;
        page.see(
            "button",
            &s.button("Late", "Thu 18 March 2027, 05:00 to 06:00"),
        )
        .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_event_goes_to_another_calendar_in_the_page() {
    live(async |s| {
        s.add(event(
            "Dinner",
            time("2027-03-05 19:00"),
            time("2027-03-05 21:00"),
        ))
        .await;
        s.with_another(async |other| {
            let site = s.site().await;
            let page = Page::open(site.link(), Scheme::Dark).await;
            page.see("checkbox", &other.name).await;
            on(&page, "2027-03-05").await;
            let there = async || s.between(&other.id, "2027-03-01", "2027-03-31").await;
            let dinner = s.button("Dinner", "Fri 5 March 2027, 19:00 to 21:00");
            let to = in_account(s, &other.name);
            page.click("button", &dinner).await;
            page.click("button", "Copy or move").await;
            page.see("dialog", "Copy or move").await;
            page.set("combobox", "To", &to).await;
            page.check("copying an event").await;
            page.click("button", "Copy").await;
            page.read(&format!("The event is copied to {}.", other.name))
                .await;
            assert_eq!(there().await, these(&[("Dinner", "03-05 19:00")]));
            assert_eq!(s.march().await.len(), 1);
            page.click("button", "Copy or move").await;
            page.set("combobox", "To", &to).await;
            page.click("button", "Move").await;
            page.read(&format!("The event is moved to {}.", other.name))
                .await;
            page.gone("button", &dinner).await;
            assert_eq!(s.march().await, []);
            assert_eq!(there().await.len(), 2);
        })
        .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn an_event_with_people_is_only_read() {
    live(async |s| {
        // From a file, because this app invites nobody. An import tells nobody.
        let mut invited = event(
            "Meeting",
            time("2027-03-09 10:00"),
            time("2027-03-09 11:00"),
        );
        let person = |email: &str| Person {
            email: email.to_owned(),
            name: None,
            optional: false,
            answer: Answer::None,
            token: None,
        };
        invited.organizer = Some(person("host@example.org"));
        invited.people = vec![person("guest@example.org")];
        let file = calendar_data::write_file("x", "", common::ZONE, &[invited]);
        let imported = s.service.import(&s.calendar.id, &file, common::ZONE).await;
        assert_eq!(imported.expect("imports").without_people, 1);
        let shown = s.shown("Meeting").await;
        assert!(!shown.entry.event.has_people());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn calendars_are_managed_in_the_page() {
    live(async |s| {
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.see("checkbox", s.name()).await;
        page.click("button", "Settings").await;
        s.unfold(&page, s.name()).await;
        page.see("combobox", &format!("Event length in {}", s.name()))
            .await;
        page.check("the settings of calendars").await;

        // `live_delete.rs` makes and deletes calendars.
        page.click("button", &s.more("New calendar")).await;
        page.click("button", "Make calendar").await;
        page.read("Enter a name.").await;
        page.click("button", "Cancel").await;
        page.click("button", &s.more("Subscribe from a link")).await;
        page.write("textbox", "Link", "calendar").await;
        page.write("textbox", "Name", "x").await;
        page.click("button", "Subscribe").await;
        page.read("Enter a link that starts with https://.").await;
        page.click("button", "Cancel").await;
        page.click("button", &s.more("Public holidays")).await;
        page.see("combobox", "Country").await;
        page.check("choosing a country").await;
        page.click("button", "Cancel").await;

        page.click("button", &format!("Edit {}", s.name())).await;
        page.see("dialog", "Edit calendar").await;
        page.check("editing a calendar").await;
        let second = format!("Connectivity test {}", new_word());
        page.write("textbox", "Name", &second).await;
        page.write("textbox", "Description", "Changed by a test")
            .await;
        page.set("combobox", "Color", "Fern").await;
        page.click("button", "Save calendar").await;
        page.see("checkbox", &second).await;
        let now = s.calendar_now(&s.calendar.id).await.expect("is there");
        assert_eq!(
            (now.name, now.about.as_str()),
            (second.clone(), "Changed by a test")
        );

        s.with_other_usual(async || {
            page.set(
                "combobox",
                &format!("Event length in {second}"),
                "45 minutes",
            )
            .await;
            page.set("combobox", &format!("Alert in {second}"), "1 hour before")
                .await;
            let whole = format!("Alert of whole days in {second}");
            page.set("combobox", &whole, "1 day before at 09:00").await;
            soon("the usual is changed", async || {
                let usual = s.service.usual(&s.calendar.id).await.expect("reads");
                usual.minutes == 45
                    && usual.alerts == [Alert::notification(60)]
                    && usual.day_alerts == [Alert::notification(24 * 60 - 540)]
            })
            .await;
        })
        .await;

        // The account's own choice comes back.
        let before = s.calendars().await.into_iter().find(|one| one.is_default);
        let before = before.expect("is there");
        page.click("switch", &format!("For new events in {second}"))
            .await;
        page.read("New events go there now.").await;
        let now = s.calendar_now(&s.calendar.id).await.expect("is there");
        let back = s.service.set_default(&before.id).await;
        back.expect("the default is as it was");
        assert!(now.is_default);

        page.click("button", "Refresh").await;
        page.click("button", &format!("Delete {second}")).await;
        page.see("dialog", "Delete calendar").await;
        page.check("deleting a calendar").await;
        page.click("button", "Cancel").await;
        assert!(s.calendar_now(&s.calendar.id).await.is_some());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn files_go_in_and_out_in_the_page() {
    live(async |s| {
        let good = event(
            "From a file",
            time("2027-03-04 10:00"),
            time("2027-03-04 11:00"),
        );
        let file = calendar_data::write_file("x", "", common::ZONE, &[good]);
        let file = s.write("events.ics", &file);
        let wrong = s.write("wrong.ics", "no calendar");
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Dark).await;
        page.click("button", "Settings").await;
        s.unfold(&page, s.name()).await;
        page.click("button", &format!("Import into {}", s.name()))
            .await;
        page.see("dialog", "Import calendar file").await;
        page.check("importing").await;
        page.click("button", "Import").await;
        page.read("Choose a file first.").await;
        page.choose("import-file", &wrong).await;
        page.click("button", "Import").await;
        page.read("isn't a calendar file").await;
        page.choose("import-file", &file).await;
        page.click("button", "Import").await;
        page.read("Imported 1 event.").await;
        page.click("button", "Done").await;
        assert_eq!(s.march().await, these(&[("From a file", "03-04 10:00")]));
        page.click("button", &format!("Export {}", s.name())).await;
        page.read("Saved as ").await;
    })
    .await;
}

/// Nothing is deleted here: only a person types the password.
#[tokio::test]
#[ignore = "calls Proton, on the test account, some minutes after the password"]
async fn deleting_a_calendar_asks_for_the_password() {
    live(async |s| {
        let needs = s.service.needs_password(&s.calendar.id).await;
        assert!(needs.expect("tells"), "run this later after the sign-in");
        let site = s.site().await;
        let page = Page::open(site.link(), Scheme::Light).await;
        page.click("button", "Settings").await;
        s.unfold(&page, s.name()).await;
        page.click("button", &format!("Delete {}", s.name())).await;
        page.see("textbox", "Password").await;
        page.click_while_off("button", "Delete for good").await;
        page.check("the question with the password").await;
        page.click("button", "Cancel").await;
        page.gone("dialog", "Delete calendar").await;
        // An assistant never gets it, and is told what the user can do.
        let tools = s.tools();
        let asked = json!({ "calendar": s.name() });
        let refused = ask(&tools, "delete_calendar", asked).await;
        let refused = refused.expect_err("needs the user");
        assert!(refused.contains("Never ask for it"), "{refused}");
        assert!(ids(s).await.contains(&s.calendar.id.0));
    })
    .await;
}
