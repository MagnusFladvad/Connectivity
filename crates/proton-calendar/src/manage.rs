//! The calendars themselves: listing, making, changing and deleting them.

use std::time::Duration;

use calendar_data::Alert;
use proton_api::{
    CalendarId, CalendarKind, HolidaysCalendar, JoinCalendar, MemberChange, NewCalendar,
    NewCalendarKeys, SettingsChange, SplitMessage,
};
use proton_crypto::{enter_calendar, generate_calendar_key};

use crate::{COLORS, CalendarError, Calendars, parts};

/// How often, and how many times at most, to look whether Proton has read the
/// link of a new followed calendar.
const LOOK: Duration = Duration::from_secs(2);
const LOOKS: u32 = 10;
/// Proton's status of a link that it is reading.
const SYNCHRONIZING: u32 = 7;

/// What kind of calendar it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The user's own.
    Own,
    /// Someone else shares it.
    Shared,
    /// Followed from a link.
    Subscribed,
    /// Public holidays.
    Holidays,
}

/// A calendar in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarInfo {
    /// Its ID.
    pub id: CalendarId,
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// Its color, such as `#8080FF`.
    pub color: String,
    /// Whether it is shown.
    pub shown: bool,
    /// What kind it is.
    pub kind: Kind,
    /// Whose it is, for a shared one.
    pub owner: Option<String>,
    /// The address of the account that has it.
    pub address: String,
    /// Whether events can be changed.
    pub writable: bool,
    /// Whether it can be opened.
    pub active: bool,
}

/// What is usual for a calendar's events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Defaults {
    /// How long a new event is, in minutes.
    pub minutes: u32,
    /// Alerts for events with a time.
    pub alerts: Vec<Alert>,
    /// Alerts for events of whole days.
    pub day_alerts: Vec<Alert>,
}

/// A change of what is usual. What is `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefaultsChange {
    /// How long a new event is, in minutes.
    pub minutes: Option<u32>,
    /// Alerts for events with a time.
    pub alerts: Option<Vec<Alert>>,
    /// Alerts for events of whole days.
    pub day_alerts: Option<Vec<Alert>>,
}

/// What can be changed about a calendar. What is `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarDetails {
    /// Its name.
    pub name: Option<String>,
    /// What it is for.
    pub about: Option<String>,
    /// Its color.
    pub color: Option<String>,
    /// Whether it is shown.
    pub shown: Option<bool>,
}

/// A calendar to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCalendarDetails {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// Its color.
    pub color: String,
    /// The account's address that has it. `None` for the first.
    pub address: Option<String>,
    /// A link to a calendar file to follow.
    pub link: Option<String>,
}

/// A calendar of public holidays that can be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holidays {
    /// Its ID.
    pub id: CalendarId,
    /// The country, in its own words.
    pub country: String,
    /// The language, in its own words.
    pub language: String,
}

fn check_name(name: &str) -> Result<(), CalendarError> {
    let limit = |what: &str| Err(CalendarError::Limit(what.to_owned()));
    match name.trim().chars().count() {
        0 => limit("the calendar needs a name"),
        1..=100 => Ok(()),
        _ => limit("Proton takes at most 100 characters in a calendar's name"),
    }
}

fn check_about(about: &str) -> Result<(), CalendarError> {
    if about.chars().count() > 255 {
        let what = "Proton takes at most 255 characters about a calendar";
        return Err(CalendarError::Limit(what.to_owned()));
    }
    Ok(())
}

fn check_color(color: &str) -> Result<(), CalendarError> {
    if COLORS
        .iter()
        .any(|(_, known)| known.eq_ignore_ascii_case(color))
    {
        return Ok(());
    }
    let what = format!("Proton has no color {color}");
    Err(CalendarError::Limit(what))
}

impl Calendars {
    /// The account's calendars, in its order.
    pub async fn calendars(&self) -> Result<Vec<CalendarInfo>, CalendarError> {
        let listed = self.listed().await?;
        let mut infos: Vec<(i64, CalendarInfo)> = listed
            .iter()
            .filter_map(|calendar| {
                let member = calendar.members.first()?;
                let kind = match calendar.kind {
                    CalendarKind::Subscribed => Kind::Subscribed,
                    CalendarKind::Holidays => Kind::Holidays,
                    _ if member.is_owner() => Kind::Own,
                    _ => Kind::Shared,
                };
                let owner = calendar.owner.as_ref().map(|owner| owner.email.clone());
                let info = CalendarInfo {
                    id: calendar.id.clone(),
                    name: member.name.clone(),
                    about: member.description.clone(),
                    color: member.color.clone(),
                    shown: member.display == 1,
                    kind,
                    owner: owner.filter(|_| kind == Kind::Shared),
                    address: member.email.clone(),
                    writable: member.may_write()
                        && calendar.kind == CalendarKind::Personal
                        && member.is_active(),
                    active: member.is_active(),
                };
                Some((member.priority, info))
            })
            .collect();
        infos.sort_by_key(|(priority, _)| *priority);
        Ok(infos.into_iter().map(|(_, info)| info).collect())
    }

    /// Where new events go.
    pub async fn default_calendar(&self) -> Result<Option<CalendarId>, CalendarError> {
        let settings = self.api.calendar_user_settings().await?;
        let calendars = self.calendars().await?;
        let usable = |id: &CalendarId| calendars.iter().any(|one| one.id == *id && one.writable);
        // Proton keeps one that was deleted, and then uses the first.
        let first = calendars
            .iter()
            .find(|one| one.writable && one.kind == Kind::Own);
        let chosen = settings.default_calendar_id.filter(usable);
        Ok(chosen.or_else(|| first.map(|one| one.id.clone())))
    }

    /// Says where new events go.
    pub async fn set_default(&self, id: &CalendarId) -> Result<(), CalendarError> {
        self.api.set_default_calendar(id).await?;
        Ok(())
    }

    /// What is usual for a calendar's events, as it is now.
    pub async fn defaults(&self, id: &CalendarId) -> Result<Defaults, CalendarError> {
        self.defaults_within(id, Duration::ZERO).await
    }

    /// The same, as it was at most this long ago.
    pub async fn defaults_within(
        &self,
        id: &CalendarId,
        age: Duration,
    ) -> Result<Defaults, CalendarError> {
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        opened.settings_within(&self.api, age).await?;
        Ok(Defaults {
            minutes: opened.settings.default_event_duration,
            alerts: opened.usual_alerts(false),
            day_alerts: opened.usual_alerts(true),
        })
    }

    /// Changes what is usual for a calendar's events.
    pub async fn set_defaults(
        &self,
        id: &CalendarId,
        change: &DefaultsChange,
    ) -> Result<(), CalendarError> {
        /// The most Proton's web app allows.
        const ALERTS: usize = 5;
        let given = [&change.alerts, &change.day_alerts];
        if given.into_iter().flatten().any(|one| one.len() > ALERTS) {
            let what = "Proton takes at most 5 usual alerts for a calendar";
            return Err(CalendarError::Limit(what.to_owned()));
        }
        let written = |alerts: &Option<Vec<Alert>>, all_day| {
            let alerts = alerts.as_ref()?.iter();
            let written = alerts.map(|alert| parts::write_alert(*alert, all_day));
            Some(written.collect())
        };
        let change = SettingsChange {
            default_event_duration: change.minutes,
            default_part_day_notifications: written(&change.alerts, false),
            default_full_day_notifications: written(&change.day_alerts, true),
        };
        self.api.change_calendar_settings(id, &change).await?;
        let opened = self.opened(id).await?;
        let settings = &mut opened.lock().await.settings;
        if let Some(minutes) = change.default_event_duration {
            settings.default_event_duration = minutes;
        }
        if let Some(alerts) = change.default_part_day_notifications {
            settings.default_part_day_notifications = alerts;
        }
        if let Some(alerts) = change.default_full_day_notifications {
            settings.default_full_day_notifications = alerts;
        }
        Ok(())
    }

    /// The addresses of the account that can have calendars.
    #[must_use]
    pub fn addresses(&self) -> Vec<String> {
        let addresses = self.account.addresses.iter();
        addresses.map(|address| address.email.clone()).collect()
    }

    /// Makes a calendar, or follows a link.
    pub async fn create_calendar(
        &self,
        new: &NewCalendarDetails,
    ) -> Result<CalendarId, CalendarError> {
        check_name(&new.name)?;
        check_about(&new.about)?;
        check_color(&new.color)?;
        let addresses = &self.account.addresses;
        let address = match &new.address {
            None => addresses.first(),
            Some(wanted) => addresses
                .iter()
                .find(|address| address.email.eq_ignore_ascii_case(wanted)),
        };
        let address = address.ok_or_else(|| {
            let what = "the account has no such address with a key";
            CalendarError::Limit(what.to_owned())
        })?;
        // Before anything is made, so that no calendar is left without a key.
        let key = generate_calendar_key(address.primary())?;
        let id = self
            .api
            .create_calendar(&NewCalendar {
                name: new.name.trim().to_owned(),
                description: new.about.trim().to_owned(),
                color: new.color.to_uppercase(),
                display: 1,
                address_id: address.id.clone(),
                url: new.link.clone(),
            })
            .await?;
        let keys = NewCalendarKeys {
            address_id: address.id.clone(),
            signature: key.armored_signature,
            private_key: key.armored_key,
            passphrase: SplitMessage {
                data_packet: key.data_packet,
                key_packet: key.key_packet,
            },
        };
        let set_up = self.api.set_up_calendar(&id, &keys).await;
        self.relist().await;
        if let Err(error) = set_up {
            // Without a key it is of no use, and can't be repaired from here.
            if let Err(left) = self.api.delete_calendar(&id).await {
                tracing::warn!(error = %left, "a calendar without a key is left");
            }
            return Err(error.into());
        }
        if new.link.is_some()
            && let Err(error) = self.name_followed(&id, &new.name).await
        {
            // The calendar is there all the same.
            tracing::warn!(%error, "a followed calendar may not have its name");
        }
        Ok(id)
    }

    /// Gives a new followed calendar its name. Proton names it after its link,
    /// whatever it is told, and may name it after what the file says once it has
    /// read that, some seconds later. So this waits for that, but not for long.
    async fn name_followed(&self, id: &CalendarId, name: &str) -> Result<(), CalendarError> {
        let details = CalendarDetails {
            name: Some(name.to_owned()),
            ..CalendarDetails::default()
        };
        self.change_calendar(id, &details).await?;
        for _ in 0..LOOKS {
            let link = self.api.calendar_subscription(id).await;
            let is_read = link.is_ok_and(|link| {
                link.last_update_time != 0 || !matches!(link.status, 0 | SYNCHRONIZING)
            });
            // Looked at after the link, so that no new name is missed.
            tokio::time::sleep(LOOK).await;
            self.relist().await;
            let calendars = self.calendars().await?;
            let now = calendars.iter().find(|one| one.id == *id);
            if now.ok_or(CalendarError::NoCalendar)?.name != name.trim() {
                return self.change_calendar(id, &details).await;
            }
            if is_read {
                break;
            }
        }
        Ok(())
    }

    /// Changes how the account sees a calendar. For a calendar of its own
    /// that is the calendar's name for everyone.
    pub async fn change_calendar(
        &self,
        id: &CalendarId,
        details: &CalendarDetails,
    ) -> Result<(), CalendarError> {
        if let Some(name) = &details.name {
            check_name(name)?;
        }
        if let Some(about) = &details.about {
            check_about(about)?;
        }
        if let Some(color) = &details.color {
            check_color(color)?;
        }
        let listed = self.listed().await?;
        let calendar = listed.iter().find(|calendar| calendar.id == *id);
        let member = calendar.and_then(|calendar| calendar.members.first());
        let member = member.ok_or(CalendarError::NoCalendar)?;
        let change = MemberChange {
            name: details.name.as_ref().map(|name| name.trim().to_owned()),
            description: details.about.as_ref().map(|about| about.trim().to_owned()),
            color: details.color.as_ref().map(|color| color.to_uppercase()),
            display: details.shown.map(u8::from),
        };
        self.api
            .change_calendar_member(id, &member.id, &change)
            .await?;
        self.relist().await;
        Ok(())
    }

    /// Deletes a calendar with all its events, or takes away one that is only
    /// followed. Someone else's calendar is not touched.
    pub async fn delete_calendar(&self, id: &CalendarId) -> Result<(), CalendarError> {
        let calendars = self.calendars().await?;
        let calendar = calendars.iter().find(|calendar| calendar.id == *id);
        match calendar.ok_or(CalendarError::NoCalendar)?.kind {
            Kind::Holidays => self.api.leave_holidays_calendar(id).await?,
            Kind::Own | Kind::Subscribed => self.api.delete_calendar(id).await?,
            Kind::Shared => return Err(CalendarError::ReadOnly),
        }
        self.close(id);
        self.relist().await;
        Ok(())
    }

    /// Whether Proton wants the password before it deletes this calendar. It
    /// does a few minutes after a sign-in, but not for public holidays.
    pub async fn needs_password(&self, id: &CalendarId) -> Result<bool, CalendarError> {
        let calendars = self.calendars().await?;
        let calendar = calendars.iter().find(|calendar| calendar.id == *id);
        if calendar.ok_or(CalendarError::NoCalendar)?.kind == Kind::Holidays {
            return Ok(false);
        }
        let may = self.api.scopes().await?;
        Ok(!may.iter().any(|scope| scope == "locked"))
    }

    /// The same as [`Self::delete_calendar`], after proving the password of
    /// the address that signed in. The password is not kept, the session may
    /// do no more afterwards than before, and nothing is tried again.
    pub async fn delete_calendar_with_password(
        &self,
        id: &CalendarId,
        address: &str,
        password: &str,
    ) -> Result<(), CalendarError> {
        proton_auth::confirm_password(&self.api, address, password).await?;
        let deleted = self.delete_calendar(id).await;
        if let Err(error) = self.api.give_back_locked().await {
            // Proton takes it back by itself a little later.
            tracing::warn!(%error, "could not give back what the password allowed");
        }
        deleted
    }

    /// The calendars of public holidays that Proton has.
    pub async fn holidays(&self) -> Result<Vec<Holidays>, CalendarError> {
        let known = self.api.holidays_calendars().await?;
        let mut holidays: Vec<Holidays> = known
            .into_iter()
            .map(|one| Holidays {
                id: one.calendar_id,
                country: one.country,
                language: one.language,
            })
            .collect();
        holidays.sort_by(|a, b| (&a.country, &a.language).cmp(&(&b.country, &b.language)));
        Ok(holidays)
    }

    /// Adds a calendar of public holidays.
    pub async fn add_holidays(&self, id: &CalendarId, color: &str) -> Result<(), CalendarError> {
        check_color(color)?;
        let known = self.api.holidays_calendars().await?;
        let calendar: Option<HolidaysCalendar> =
            known.into_iter().find(|one| one.calendar_id == *id);
        let calendar = calendar.ok_or(CalendarError::NoCalendar)?;
        let address = self.account.addresses.first();
        let address = address.ok_or(CalendarError::Inactive)?;
        let entry = enter_calendar(
            &calendar.passphrase,
            &calendar.session_key.key,
            address.primary(),
        )?;
        let body = JoinCalendar {
            passphrase_key_packet: entry.key_packet,
            signature: entry.armored_signature,
            color: color.to_uppercase(),
            default_full_day_notifications: Vec::new(),
        };
        self.api
            .join_holidays_calendar(id, &address.id, &body)
            .await?;
        self.relist().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_colors_are_checked_before_they_are_sent() {
        assert!(check_name("Home").is_ok());
        assert!(check_name("  ").is_err());
        assert!(check_name(&"x".repeat(101)).is_err());
        assert!(check_about(&"x".repeat(256)).is_err());
        assert!(check_color("#8080ff").is_ok());
        assert!(check_color("red").is_err());
    }
}
