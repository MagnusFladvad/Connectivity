//! Importing and exporting calendar files.

use std::time::Duration;

use calendar_data::{Event, Tz, read_file, write_file};
use proton_api::{CalendarId, EventSync, IMPORT_BATCH};

use crate::{CalendarError, Calendars, change};

/// Proton's web app waits this long between two calls while importing, as
/// Proton takes 40 in 10 seconds.
const PAUSE: Duration = Duration::from_millis(300);
/// The most events in a file, as in Proton's web app.
const MOST: usize = 15_000;

/// How an import went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// How many events were added.
    pub added: usize,
    /// How many of them had people, who were left out: nobody is told about
    /// an imported event.
    pub without_people: usize,
    /// The events that weren't, by title, and why.
    pub left_out: Vec<(String, String)>,
}

impl Calendars {
    /// Adds the events of a calendar file to a calendar. Importing the same
    /// file again changes the events it made. A time without a zone is in
    /// `zone`.
    pub async fn import(
        &self,
        id: &CalendarId,
        file: &str,
        zone: Tz,
    ) -> Result<Imported, CalendarError> {
        let file = read_file(file, zone)?;
        if file.events.len() > MOST {
            let what = "Proton takes at most 15,000 events from a file";
            return Err(CalendarError::Limit(what.to_owned()));
        }
        let mut result = Imported::default();
        for skipped in file.skipped {
            let reason = skipped.reason.to_string();
            result.left_out.push((skipped.title, reason));
        }
        let mut events: Vec<Event> = Vec::new();
        for mut event in file.events {
            if event.has_people() {
                result.without_people += 1;
                event.organizer = None;
                event.people.clear();
            }
            // Only Proton's own colors can be kept.
            event.color = event.color.filter(|color| {
                let mut known = crate::COLORS.iter();
                known.any(|(_, known)| known.eq_ignore_ascii_case(color))
            });
            match change::check(&event) {
                Ok(()) => events.push(event),
                Err(error) => result.left_out.push((event.title, error.to_string())),
            }
        }
        // What is there instead of a repeat comes after the event it is of.
        events.sort_by_key(|event| event.replaces.is_some());

        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        for (number, batch) in events.chunks(IMPORT_BATCH).enumerate() {
            if number > 0 {
                tokio::time::sleep(PAUSE).await;
            }
            let mut changes = Vec::new();
            for event in batch {
                let mut change = self.creation(&opened, event)?;
                if let EventSync::Create { overwrite, .. } = &mut change {
                    *overwrite = Some(1);
                }
                changes.push(change);
            }
            let sent = self
                .api
                .sync_calendar_events(&opened.id, &opened.member_id, true, &changes)
                .await;
            let answers = match sent {
                Ok(answers) => answers,
                Err(error) => {
                    // Some may be there: look again before showing any.
                    opened.forget();
                    return Err(error.into());
                }
            };
            for (event, answer) in batch.iter().zip(answers) {
                match answer {
                    Ok(_) => result.added += 1,
                    Err(error) => {
                        let title = event.title.clone();
                        result.left_out.push((title, error.to_string()));
                    }
                }
            }
        }
        opened.forget();
        Ok(result)
    }

    /// A calendar as a file, and how many of its events can't be read and are
    /// not in it.
    pub async fn export(
        &self,
        id: &CalendarId,
        zone: Tz,
    ) -> Result<(String, usize), CalendarError> {
        let calendars = self.calendars().await?;
        let calendar = calendars.iter().find(|calendar| calendar.id == *id);
        let calendar = calendar.ok_or(CalendarError::NoCalendar)?;
        let found = self.everything(id).await?;
        let opened = self.opened(id).await?;
        let opened = opened.lock().await;
        let all = found.len();
        let events: Vec<Event> = found
            .into_iter()
            .filter(|found| found.unreadable.is_none())
            .map(|found| {
                let mut event = found.event;
                // Another app doesn't know what is usual here.
                let usual = opened.usual_alerts(event.all_day());
                event.alerts.get_or_insert(usual);
                event
            })
            .collect();
        let text = write_file(&calendar.name, &calendar.about, zone, &events);
        Ok((text, all - events.len()))
    }
}
