//! What the app itself asks of a service, against the real Proton on the test
//! account (`docs/testing.md`). What Proton does with each call is tested in
//! `crates/proton-calendar`.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

mod common;

use calendar_data::Scope;
use common::{ZONE, day, does, event, live, new_word, these, time};
use connectivity_calendar::{Moment, Problem};
use serde_json::json;

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_service_answers_what_the_app_asks() {
    live(async |s| {
        assert!(s.service.colors().iter().any(|(name, _)| *name == "Fern"));
        let addresses = s.service.addresses();
        assert!(addresses.contains(&s.account.email));
        assert!(addresses.contains(&s.calendar.address));

        let usual = s.service.usual(&s.calendar.id).await.expect("reads");
        let lately = s.service.usual_lately(&s.calendar.id).await;
        assert_eq!(lately.expect("knows"), usual);

        // What this app wrote itself is read again without a refresh.
        let word = new_word();
        s.add(event(
            &word,
            time("2027-03-05 19:00"),
            time("2027-03-05 21:00"),
        ))
        .await;
        let all = s.service.everything(&s.calendar.id).await;
        let all = all.expect("reads everything");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].event.title, word);
        s.service.refresh().await.expect("asks for changes");
        let found = s.hub.search(&word, day("2027-01-01"), ZONE).await;
        let found = found.expect("searches");
        assert_eq!((found.found.len(), found.failed.len()), (1, 0));

        s.with_another(async |other| {
            let moved = s.service.move_to(&s.calendar.id, &all[0].id, &other.id);
            let id = moved.await.expect("moves");
            assert_eq!(s.march().await, []);
            let there = s.service.event(&other.id, &id).await.expect("is there");
            assert_eq!(there.event.uid, all[0].event.uid);
            let start = there.event.start;
            let deleted = s.service.delete(&other.id, &id, start, Scope::All).await;
            deleted.expect("deletes");
            let gone = s.service.event(&other.id, &id).await;
            assert_eq!(gone.expect_err("is gone"), Problem::EventGone);
        })
        .await;
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_change_that_someone_else_overtook_is_refused() {
    live(async |s| {
        s.add(event(
            "Trip",
            Moment::Day(day("2027-03-05")),
            Moment::Day(day("2027-03-06")),
        ))
        .await;
        let seen = s.shown("Trip").await;
        // Another program, which knows nothing of this one.
        let id = seen.entry.id.clone();
        let written = format!("{}/{}", s.id(), id.0);
        let other = s.other_tools().await;
        let change = json!({ "event": written, "title": "Longer trip" });
        does(&other, "change_event", change).await;
        let mut changed = seen.entry.event.clone();
        changed.title = "Shorter trip".to_owned();
        let start = seen.entry.event.start;
        let outcome = s
            .service
            .change(&s.calendar.id, &id, start, changed, Scope::All)
            .await;
        assert_eq!(outcome.expect_err("is refused"), Problem::Changed);
        assert_eq!(s.march().await, these(&[("Longer trip", "03-05 00:00")]));
    })
    .await;
}
