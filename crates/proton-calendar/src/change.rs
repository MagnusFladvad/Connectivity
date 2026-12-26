//! Adding, changing, moving and deleting events.
//!
//! What to send for each kind of change follows Proton's web app,
//! `applications/calendar/src/app/containers/calendar/eventActions`
//! (`getSaveRecurringEventActions.ts`, `getDeleteRecurringEventActions.ts`)
//! and `getSyncMultipleEventsPayload.ts`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE as BASE64_URL;
use calendar_data::{
    Ends, Event, Moment, Occurrence, Scope, Tz, change_all, change_later, change_one, end_before,
    occurrences, same,
};
use chrono::{Datelike, NaiveDate, Utc};
use proton_api::{ApiError, CalendarEvent, CalendarEventId, CalendarId, EventSync, MovedEvent};

use crate::opened::{Known, Opened};
use crate::{CalendarError, Calendars, parts};

/// The most of everything Proton's web app allows.
const TITLE: usize = 255;
const NOTE: usize = 3000;
const YEARS: std::ops::RangeInclusive<i32> = 1970..=2037;
const REPEATS: u32 = 49;
const ALERTS: usize = 10;
const UID: usize = 191;

/// A new event's name, as Proton's web app makes them
/// (`generateProtonCalendarUID`).
fn new_uid() -> String {
    let random: [u8; 21] = rand::random();
    format!("{}@proton.me", BASE64_URL.encode(random))
}

/// The name of an event that takes over later repeats: the old one and where
/// it starts (`createFutureRecurrence.ts`, `getFutureRecurrenceUID`).
fn later_uid(uid: &str, start: Moment) -> String {
    let (name, place) = uid.rsplit_once('@').unwrap_or((uid, ""));
    // One that is there from an earlier change is replaced.
    let name = match name.rsplit_once("_R") {
        Some((before, old))
            if old.len() >= 8 && old.chars().all(|c| c.is_ascii_digit() || c == 'T') =>
        {
            before
        }
        _ => name,
    };
    let start = match start {
        Moment::Day(day) => day.format("%Y%m%d").to_string(),
        Moment::Time(time, _) => time.format("%Y%m%dT%H%M%S").to_string(),
    };
    let place = if place.is_empty() {
        String::new()
    } else {
        format!("@{place}")
    };
    let name: String = name
        .chars()
        .take(UID.saturating_sub(start.len() + place.len() + 2))
        .collect();
    format!("{name}_R{start}{place}")
}

/// Refuses what Proton would refuse, in words the user understands.
pub(crate) fn check(event: &Event) -> Result<(), CalendarError> {
    event.check()?;
    let limit = |what: &str| Err(CalendarError::Limit(what.to_owned()));
    if event.title.chars().count() > TITLE {
        return limit("Proton takes at most 255 characters in a title");
    }
    if event.place.chars().count() > TITLE {
        return limit("Proton takes at most 255 characters in a place");
    }
    if event.note.chars().count() > NOTE {
        return limit("Proton takes at most 3000 characters in a note");
    }
    if event.uid.len() > UID {
        return limit("the event's name in the file is too long for Proton");
    }
    let years = [event.start, event.end].map(|moment| moment.clock().year());
    if years.iter().any(|year| !YEARS.contains(year)) {
        return limit("Proton takes only dates from 1970 to 2037");
    }
    if let Some(repeat) = &event.repeat
        && let Ends::After(times) = repeat.ends
        && !(1..=REPEATS).contains(&times)
    {
        return limit("Proton repeats an event at most 49 times, or until a date");
    }
    if event.alerts.as_ref().map_or(0, Vec::len) > ALERTS {
        return limit("Proton takes at most 10 alerts for an event");
    }
    Ok(())
}

/// The changes to a calendar that belong together.
#[derive(Default)]
pub(crate) struct Plan {
    pub changes: Vec<EventSync>,
    deleted: Vec<CalendarEventId>,
}

impl Plan {
    fn delete(&mut self, id: &CalendarEventId, moves: bool) {
        self.changes.push(EventSync::Delete {
            id: id.clone(),
            deletion_reason: u8::from(moves),
        });
        self.deleted.push(id.clone());
    }
}

/// An event with those that are there instead of single repeats.
struct Family {
    parent: Option<Known>,
    singles: Vec<Known>,
}

impl Calendars {
    /// Adds an event with a new name. The name `event` has is not used.
    pub async fn create(
        &self,
        id: &CalendarId,
        mut event: Event,
    ) -> Result<CalendarEventId, CalendarError> {
        event.uid = new_uid();
        event.replaces = None;
        event.except.clear();
        event.sequence = Some(0);
        event.organizer = None;
        event.people.clear();
        check(&event)?;
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        let mut plan = Plan::default();
        plan.changes.push(self.creation(&opened, &event)?);
        let made = self.send(&mut opened, plan).await?;
        let made = made.into_iter().next().flatten();
        made.ok_or_else(|| ApiError::Decode("the new event is missing".to_owned()).into())
    }

    /// Changes an event, or some of its repeats, to `changed`. `shown` is the
    /// start of the repeat that the user changed, as they saw it.
    ///
    /// Fails with [`CalendarError::Changed`] if the event isn't what was read
    /// last, so that no change from elsewhere is lost.
    pub async fn change(
        &self,
        id: &CalendarId,
        event: &CalendarEventId,
        shown: Moment,
        changed: Event,
        scope: Scope,
    ) -> Result<CalendarEventId, CalendarError> {
        check(&changed)?;
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        let (known, family) = self.fresh(&mut opened, event).await?;
        let mut plan = Plan::default();
        let Some(parent) = family.parent.as_ref().filter(|_| repeats(&known)) else {
            // It doesn't repeat.
            let mut whole = changed;
            carry(&mut whole, &known.read.event);
            plan.changes.push(self.update(&opened, &known, &whole)?);
            self.send(&mut opened, plan).await?;
            return Ok(known.raw.id);
        };
        let original = &parent.read.event;
        // One that was changed alone before is there instead of this repeat.
        let start = known.read.event.replaces.unwrap_or(shown);
        let one = repeat_at(original, start).ok_or(CalendarError::NoEvent)?;
        let scope = match scope {
            Scope::Later if one.number == 1 => Scope::All,
            scope => scope,
        };
        // A single one keeps its own start as the one before the change.
        let mut changed = changed;
        if known.read.event.replaces.is_some() && scope != Scope::This {
            changed.repeat.clone_from(&original.repeat);
        }
        let mut result = known.raw.id.clone();
        let mut made_new = false;
        match scope {
            Scope::This if known.read.event.replaces.is_some() => {
                let mut whole = changed;
                carry(&mut whole, &known.read.event);
                plan.changes.push(self.update(&opened, &known, &whole)?);
            }
            Scope::This => {
                let single = change_one(original, &one, changed);
                check(&single)?;
                plan.changes.push(self.creation(&opened, &single)?);
                made_new = true;
                if original.sequence.is_none() {
                    let mut counted = original.clone();
                    counted.sequence = Some(0);
                    plan.changes.push(self.update(&opened, parent, &counted)?);
                }
            }
            Scope::Later => {
                let uid = later_uid(&original.uid, one.start);
                let later = change_later(original, &one, changed, uid);
                check(&later)?;
                let before = end_before(original, &one).ok_or(CalendarError::NoEvent)?;
                // First what is new, so that nothing is lost if it is refused.
                plan.changes.push(self.creation(&opened, &later)?);
                made_new = true;
                plan.changes.push(self.update(&opened, parent, &before)?);
                delete_from(&mut plan, &family.singles, Some(one.start));
            }
            Scope::All => {
                let (all, keeps) = change_all(original, &one, changed);
                check(&all)?;
                plan.changes.push(self.update(&opened, parent, &all)?);
                if !keeps {
                    delete_from(&mut plan, &family.singles, None);
                }
                result = parent.raw.id.clone();
            }
        }
        let made = self.send(&mut opened, plan).await?;
        if made_new && let Some(new) = made.into_iter().next().flatten() {
            result = new;
        }
        Ok(result)
    }

    /// Deletes an event, or some of its repeats. `shown` is the start of the
    /// repeat that the user chose, as they saw it.
    pub async fn delete(
        &self,
        id: &CalendarId,
        event: &CalendarEventId,
        shown: Moment,
        scope: Scope,
    ) -> Result<(), CalendarError> {
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        let (known, family) = self.fresh(&mut opened, event).await?;
        let mut plan = Plan::default();
        let Some(parent) = family.parent.as_ref().filter(|_| repeats(&known)) else {
            plan.delete(&known.raw.id, false);
            self.send(&mut opened, plan).await?;
            return Ok(());
        };
        let original = &parent.read.event;
        let start = known.read.event.replaces.unwrap_or(shown);
        let one = repeat_at(original, start).ok_or(CalendarError::NoEvent)?;
        let scope = match scope {
            Scope::Later if one.number == 1 => Scope::All,
            Scope::This if is_last_left(original, &one) => Scope::All,
            scope => scope,
        };
        match scope {
            Scope::This => {
                let mut without = original.clone();
                without.except.push(one.start);
                without.stamp = Utc::now();
                plan.changes.push(self.update(&opened, parent, &without)?);
                if known.read.event.replaces.is_some() {
                    plan.delete(&known.raw.id, false);
                }
            }
            Scope::Later => {
                let before = end_before(original, &one).ok_or(CalendarError::NoEvent)?;
                plan.changes.push(self.update(&opened, parent, &before)?);
                delete_from(&mut plan, &family.singles, Some(one.start));
            }
            Scope::All => {
                delete_from(&mut plan, &family.singles, None);
                plan.delete(&parent.raw.id, false);
            }
        }
        self.send(&mut opened, plan).await?;
        Ok(())
    }

    /// Moves an event with all its repeats to another calendar of the account.
    pub async fn move_to(
        &self,
        from: &CalendarId,
        event: &CalendarEventId,
        to: &CalendarId,
    ) -> Result<CalendarEventId, CalendarError> {
        if from == to {
            return Ok(event.clone());
        }
        let (source, target) = (self.opened(from).await?, self.opened(to).await?);
        // Always in the same order, so that two moves can't wait for each other.
        let (mut source, mut target) = if from < to {
            let source = source.lock().await;
            (source, target.lock().await)
        } else {
            let target = target.lock().await;
            (source.lock().await, target)
        };
        let (known, family) = self.fresh(&mut source, event).await?;
        let mut arrive = Plan::default();
        if let Some(one) = &family.parent {
            let keys = source.event_keys(&one.raw, &self.account)?;
            let signer = self.signer(&target)?;
            let mut stamped = one.read.event.clone();
            stamped.stamp = Utc::now();
            let mut content = parts::write(&stamped, Some(&keys), target.key(), true, signer)?;
            content.is_organizer = Some(1);
            content.is_breaking_change = Some(0);
            content.moved_from = Some(MovedEvent {
                source_calendar_id: from.clone(),
                uid: one.raw.uid.clone(),
                shared_event_id: one.raw.shared_event_id.clone(),
            });
            arrive.changes.push(EventSync::Create {
                overwrite: None,
                event: Box::new(content),
            });
        }
        // Proton refuses to move a repeat that was changed alone: "Cannot
        // change calendar for single edit". Its web app drops such changes.
        // Here they are made again in the new calendar.
        let mut again = Plan::default();
        for one in &family.singles {
            let mut stamped = one.read.event.clone();
            stamped.stamp = Utc::now();
            again.changes.push(self.creation(&target, &stamped)?);
        }
        let mut leave = Plan::default();
        delete_from(&mut leave, &family.singles, None);
        if let Some(parent) = &family.parent {
            leave.delete(&parent.raw.id, true);
        }

        let mut made = Vec::new();
        if !arrive.changes.is_empty() {
            made = self.send(&mut target, arrive).await?;
        }
        if !again.changes.is_empty() {
            let there = !made.is_empty();
            match self.send(&mut target, again).await {
                Ok(singles) => made.extend(singles),
                Err(error) if there => return Err(CalendarError::MovedPartly(Box::new(error))),
                Err(error) => return Err(error),
            }
        }
        let left = self.send(&mut source, leave).await;
        left.map_err(|error| CalendarError::StillThere(Box::new(error)))?;
        let place = family
            .parent
            .iter()
            .chain(&family.singles)
            .position(|one| one.raw.id == known.raw.id);
        let made = place.and_then(|place| made.into_iter().nth(place).flatten());
        made.ok_or_else(|| ApiError::Decode("the moved event is missing".to_owned()).into())
    }

    /// Reads an event again with its family, and checks that the user may
    /// change it and saw it as it is.
    async fn fresh(
        &self,
        opened: &mut Opened,
        id: &CalendarEventId,
    ) -> Result<(Known, Family), CalendarError> {
        if !opened.writable {
            return Err(CalendarError::ReadOnly);
        }
        let before = opened
            .events
            .get(id)
            .cloned()
            .ok_or(CalendarError::NoEvent)?;
        let ids = self.family(opened, &before.raw.uid).await?;
        let known = opened
            .events
            .get(id)
            .cloned()
            .ok_or(CalendarError::NoEvent)?;
        if known.raw.modify_time != before.raw.modify_time {
            return Err(CalendarError::Changed);
        }
        let mut family = Family {
            parent: None,
            singles: Vec::new(),
        };
        for id in ids {
            let one = opened.events[&id].clone();
            if one.read.event.has_people() {
                return Err(CalendarError::HasPeople);
            }
            if let Some(reason) = one.read.unreadable {
                return Err(CalendarError::Unreadable(reason));
            }
            if one.read.event.replaces.is_some() {
                family.singles.push(one);
            } else {
                family.parent = Some(one);
            }
        }
        Ok((known, family))
    }

    /// The key that signs changes to a calendar.
    fn signer(&self, opened: &Opened) -> Result<&proton_crypto::PrivateKey, CalendarError> {
        let address = self.account.address(&opened.address_id);
        Ok(address.ok_or(CalendarError::Inactive)?.primary())
    }

    pub(crate) fn creation(
        &self,
        opened: &Opened,
        event: &Event,
    ) -> Result<EventSync, CalendarError> {
        if !opened.writable {
            return Err(CalendarError::ReadOnly);
        }
        let content = parts::write(event, None, opened.key(), true, self.signer(opened)?)?;
        Ok(EventSync::Create {
            overwrite: Some(0),
            event: Box::new(content),
        })
    }

    fn update(
        &self,
        opened: &Opened,
        known: &Known,
        event: &Event,
    ) -> Result<EventSync, CalendarError> {
        let keys = opened.event_keys(&known.raw, &self.account)?;
        let signer = self.signer(opened)?;
        let mut content = parts::write(event, Some(&keys), opened.key(), false, signer)?;
        content.is_organizer = Some(1);
        content.is_breaking_change = Some(0);
        Ok(EventSync::Update {
            id: known.raw.id.clone(),
            event: Box::new(content),
        })
    }

    /// Sends changes, and notes what became of them. Gives the event of each.
    pub(crate) async fn send(
        &self,
        opened: &mut Opened,
        plan: Plan,
    ) -> Result<Vec<Option<CalendarEventId>>, CalendarError> {
        let all = plan.changes.len();
        let results = self
            .api
            .sync_calendar_events(&opened.id, &opened.member_id, false, &plan.changes)
            .await?;
        let mut done = 0;
        let mut failed = None;
        let mut ids = Vec::new();
        let mut events: Vec<CalendarEvent> = Vec::new();
        for (change, result) in plan.changes.iter().zip(results) {
            match result {
                Ok(event) => {
                    done += 1;
                    if let EventSync::Delete { id, .. } = change {
                        opened.events.remove(id);
                    }
                    ids.push(event.as_ref().map(|event| event.id.clone()));
                    events.extend(event);
                }
                Err(error) => {
                    ids.push(None);
                    failed.get_or_insert(error);
                }
            }
        }
        for event in events {
            if !plan.deleted.contains(&event.id) {
                opened.keep(event, &self.account, &self.signers);
            }
        }
        match failed {
            None => Ok(ids),
            Some(error) if done == 0 => Err(CalendarError::from_event(error)),
            Some(error) => {
                // What is there now is not what was planned: read it again.
                opened.forget();
                Err(CalendarError::Partly {
                    done,
                    all,
                    reason: Box::new(error),
                })
            }
        }
    }
}

/// Whether an event is one of several repeats.
fn repeats(known: &Known) -> bool {
    known.read.event.repeat.is_some() || known.read.event.replaces.is_some()
}

/// What the user doesn't change about an event, and its count of changes.
fn carry(changed: &mut Event, before: &Event) {
    changed.uid.clone_from(&before.uid);
    changed.replaces = before.replaces;
    changed.except.clear();
    if changed.replaces.is_some() {
        changed.repeat = None;
    }
    changed.sequence = Some(before.sequence.map_or(0, |sequence| sequence + 1));
    changed.stamp = Utc::now();
}

/// Deletes the events that are there instead of repeats, all or only those
/// from a start on.
fn delete_from(plan: &mut Plan, singles: &[Known], from: Option<Moment>) {
    for single in singles {
        let start = single
            .read
            .event
            .replaces
            .map(|start| start.instant(Tz::UTC));
        if from.is_none_or(|from| start >= Some(from.instant(Tz::UTC))) {
            plan.delete(&single.raw.id, false);
        }
    }
}

/// The repeat of an event that starts then, also if it was left out since.
fn repeat_at(event: &Event, start: Moment) -> Option<Occurrence> {
    let mut whole = event.clone();
    whole.except.clear();
    let day = start.seen_in(Tz::UTC).date();
    let (first, last) = (day.pred_opt()?, day.succ_opt()?);
    let found = occurrences(&whole, first, last, Tz::UTC);
    found.into_iter().find(|one| same(one.start, start))
}

/// Whether no other repeat is left than this one.
fn is_last_left(event: &Event, one: &Occurrence) -> bool {
    let ends = event.repeat.as_ref().map(|repeat| repeat.ends);
    if matches!(ends, None | Some(Ends::Never)) {
        return false;
    }
    let first = event.start.clock().date();
    let last = NaiveDate::from_ymd_opt(*YEARS.end() + 1, 12, 31).unwrap_or(first);
    let left = occurrences(event, first.pred_opt().unwrap_or(first), last, Tz::UTC);
    left.iter().all(|other| same(other.start, one.start))
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDateTime;

    use super::*;

    fn time(text: &str) -> Moment {
        let clock = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time");
        Moment::Time(clock, Tz::Europe__Oslo)
    }

    fn event(rule: Option<&str>) -> Event {
        let (start, end) = (time("2027-01-14 18:00"), time("2027-01-14 20:00"));
        let mut event = Event::new(new_uid(), start, end);
        event.repeat = rule.map(|rule| rule.parse().expect("a rule"));
        event
    }

    #[test]
    fn names_are_like_the_web_app_makes_them() {
        assert_eq!(new_uid().len(), 28 + "@proton.me".len());
        assert_ne!(new_uid(), new_uid());
        let start = time("2027-01-28 18:00");
        let later = later_uid("abc@proton.me", start);
        assert_eq!(later, "abc_R20270128T180000@proton.me");
        assert_eq!(
            later_uid(&later, time("2027-02-04 18:00")),
            "abc_R20270204T180000@proton.me"
        );
        let day = Moment::Day(start.clock().date());
        assert_eq!(later_uid("abc", day), "abc_R20270128");
        assert!(later_uid(&"é".repeat(300), start).chars().count() <= UID);
    }

    #[test]
    fn what_proton_refuses_is_refused_before_it_is_sent() {
        assert!(check(&event(Some("FREQ=DAILY;COUNT=49"))).is_ok());
        let mut long = event(None);
        long.title = "x".repeat(256);
        let mut late = event(None);
        late.start = time("2038-01-14 18:00");
        late.end = time("2038-01-14 20:00");
        let mut noisy = event(None);
        noisy.alerts = Some(vec![calendar_data::Alert::notification(5); 11]);
        let often = event(Some("FREQ=DAILY;COUNT=50"));
        for bad in [long, late, noisy, often] {
            assert!(matches!(check(&bad), Err(CalendarError::Limit(_))));
        }
    }

    #[test]
    fn the_last_repeat_left_is_known() {
        let mut twice = event(Some("FREQ=WEEKLY;COUNT=2"));
        let second = repeat_at(&twice, time("2027-01-21 18:00")).expect("it repeats");
        assert_eq!(second.number, 2);
        assert!(!is_last_left(&twice, &second));
        twice.except.push(time("2027-01-14 18:00"));
        assert!(is_last_left(&twice, &second));
        assert!(repeat_at(&twice, time("2027-01-28 18:00")).is_none());
        let endless = event(Some("FREQ=WEEKLY"));
        let first = repeat_at(&endless, endless.start).expect("it is there");
        assert!(!is_last_left(&endless, &first));
    }
}
