//! Calendars and their events. Keys, encrypted parts and signatures come
//! prepared from `proton-crypto`.
//!
//! Follows Proton's web app, `packages/shared/lib/api/calendars.ts` and
//! `packages/shared/lib/interfaces/calendar`.

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};

use crate::error::{ErrorBody, code};
use crate::{AddressId, ApiClient, ApiError, CalendarEventId, CalendarId, encode_uri_component};

/// Most events in one answer.
pub const EVENTS_PAGE: usize = 100;
/// Most days in one [`EventsWindow`]. Proton refuses more with code 2000.
pub const WINDOW_DAYS: i64 = 93;
/// Most events in one import call (Proton's web app).
pub const IMPORT_BATCH: usize = 10;

/// The list may be missing or `null`.
fn or_default<'de, T, D>(deserializer: D) -> Result<T, D::Error>
where
    T: Deserialize<'de> + Default,
    D: Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

/// What kind of calendar it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarKind {
    /// The user's, or one that someone shares.
    Personal,
    /// Followed from a link.
    Subscribed,
    /// Public holidays, kept by Proton.
    Holidays,
    /// One this client doesn't know; it is only shown.
    Other(u8),
}

impl<'de> Deserialize<'de> for CalendarKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match u8::deserialize(deserializer)? {
            0 => Self::Personal,
            1 => Self::Subscribed,
            2 => Self::Holidays,
            other => Self::Other(other),
        })
    }
}

/// Whose calendar it is.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarOwner {
    /// Their address.
    pub email: String,
}

/// Someone who has a calendar, with how they see it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarMember {
    /// Its ID.
    #[serde(rename = "ID")]
    pub id: String,
    /// The address that has the calendar.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
    /// That address.
    pub email: String,
    /// What they call the calendar.
    pub name: String,
    /// What they say about it.
    #[serde(default, deserialize_with = "or_default")]
    pub description: String,
    /// Its color, such as `#8080FF`.
    pub color: String,
    /// Whether they show it (1) or not (0).
    pub display: u8,
    /// Its place in the list.
    #[serde(default)]
    pub priority: i64,
    /// What they may do, as bits: see [`Self::may_write`].
    pub permissions: u32,
    /// The state of the calendar's keys, as bits: see [`Self::is_active`].
    #[serde(default)]
    pub flags: u32,
}

impl CalendarMember {
    /// Whether they may change events.
    #[must_use]
    pub fn may_write(&self) -> bool {
        const WRITE: u32 = 16;
        self.permissions & WRITE != 0
    }

    /// Whether they own the calendar.
    #[must_use]
    pub fn is_owner(&self) -> bool {
        const SUPER_OWNER: u32 = 1;
        self.permissions & SUPER_OWNER != 0
    }

    /// Whether the calendar can be used. After a password reset its keys can't
    /// be opened, and an address may be switched off.
    #[must_use]
    pub fn is_active(&self) -> bool {
        const ACTIVE: u32 = 1;
        const DISABLED: u32 = 32 | 64;
        self.flags & ACTIVE != 0 && self.flags & DISABLED == 0
    }
}

/// A calendar in the user's list.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Calendar {
    /// Its ID.
    #[serde(rename = "ID")]
    pub id: CalendarId,
    /// What kind it is.
    #[serde(rename = "Type")]
    pub kind: CalendarKind,
    /// Whose it is.
    pub owner: Option<CalendarOwner>,
    /// How the user has it. A calendar in the list has one of the user's own
    /// members first; others may be missing.
    #[serde(default, deserialize_with = "or_default")]
    pub members: Vec<CalendarMember>,
}

/// One of a calendar's keys.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarKey {
    /// Its ID.
    #[serde(rename = "ID")]
    pub id: String,
    /// Armored, locked with the calendar's passphrase.
    pub private_key: String,
    /// Which passphrase unlocks it.
    #[serde(rename = "PassphraseID")]
    pub passphrase_id: String,
    /// 1: active, 2: primary, as bits.
    pub flags: u32,
}

impl CalendarKey {
    /// Whether new events are encrypted to it.
    #[must_use]
    pub fn is_primary(&self) -> bool {
        self.flags & 2 != 0
    }
}

/// A calendar's passphrase, encrypted to one member.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MemberPassphrase {
    /// Which member.
    #[serde(rename = "MemberID")]
    pub member_id: String,
    /// Armored.
    pub passphrase: String,
    /// Armored signature.
    pub signature: String,
}

/// A calendar's passphrase.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarPassphrase {
    /// Its ID.
    #[serde(rename = "ID")]
    pub id: String,
    /// The passphrase for each member.
    pub member_passphrases: Vec<MemberPassphrase>,
}

/// An alert, as Proton keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EventAlert {
    /// 0: an email, 1: a notification.
    #[serde(rename = "Type")]
    pub kind: u8,
    /// When, such as `-PT15M`.
    pub trigger: String,
}

/// What is usual for events in a calendar.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarSettings {
    /// How long a new event is, in minutes.
    pub default_event_duration: u32,
    /// Alerts for events with a time.
    #[serde(default, deserialize_with = "or_default")]
    pub default_part_day_notifications: Vec<EventAlert>,
    /// Alerts for events of whole days.
    #[serde(default, deserialize_with = "or_default")]
    pub default_full_day_notifications: Vec<EventAlert>,
    /// Whether others see the user as busy during its events (1).
    #[serde(default)]
    pub makes_user_busy: u8,
}

/// Everything to open a calendar with.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarBootstrap {
    /// Its keys.
    pub keys: Vec<CalendarKey>,
    /// Its passphrase.
    pub passphrase: CalendarPassphrase,
    /// The user's members.
    pub members: Vec<CalendarMember>,
    /// What is usual for its events.
    pub calendar_settings: CalendarSettings,
}

/// A part of an event.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EventPart {
    /// 0: plain, 1: encrypted, 2: signed, 3: encrypted and signed.
    #[serde(rename = "Type")]
    pub kind: u8,
    /// The text, or base64 of the encrypted text.
    pub data: String,
    /// Armored signature.
    pub signature: Option<String>,
    /// The address that signed it.
    pub author: String,
}

impl EventPart {
    /// Whether it is encrypted.
    #[must_use]
    pub fn is_encrypted(&self) -> bool {
        self.kind & 1 != 0
    }

    /// Whether it should be signed.
    #[must_use]
    pub fn is_signed(&self) -> bool {
        self.kind & 2 != 0
    }
}

/// A part of an event, to send.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewEventPart {
    /// As [`EventPart::kind`].
    #[serde(rename = "Type")]
    pub kind: u8,
    /// The text, or base64 of the encrypted text.
    pub data: String,
    /// Armored signature.
    pub signature: String,
}

/// What someone answered to an invitation.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EventAttendee {
    /// Its ID, to answer.
    #[serde(rename = "ID", default)]
    pub id: String,
    /// Names them in the encrypted list.
    pub token: String,
    /// 0: nothing yet, 1: maybe, 2: no, 3: yes.
    pub status: u8,
}

/// The answers to an invitation.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AttendeesInfo {
    /// Of the first people.
    #[serde(default, deserialize_with = "or_default")]
    pub attendees: Vec<EventAttendee>,
    /// 1 if there are more, see [`ApiClient::more_event_attendees`].
    #[serde(default)]
    pub more_attendees: u8,
}

/// An event, as Proton keeps it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarEvent {
    /// Its ID.
    #[serde(rename = "ID")]
    pub id: CalendarEventId,
    /// The same for the event in all the calendars that share it.
    #[serde(rename = "SharedEventID")]
    pub shared_event_id: String,
    /// The calendar it is in.
    #[serde(rename = "CalendarID")]
    pub calendar_id: CalendarId,
    /// Its name in every calendar app. Repeats and their replacements share it.
    #[serde(rename = "UID")]
    pub uid: String,
    /// When it starts (Unix time). For whole days, midnight in UTC.
    pub start_time: i64,
    /// When it is over (Unix time). For whole days, midnight after the last.
    #[serde(default)]
    pub end_time: i64,
    /// Where the clock shows its start.
    #[serde(default)]
    pub start_timezone: String,
    /// 1 if it lasts whole days.
    #[serde(default)]
    pub full_day: u8,
    /// When it was last changed (Unix time).
    #[serde(default)]
    pub modify_time: i64,
    /// Which repeat it is instead of (Unix time).
    #[serde(rename = "RecurrenceID")]
    pub recurrence_id: Option<i64>,
    /// Its own color.
    pub color: Option<String>,
    /// 1 if the user made it.
    #[serde(default)]
    pub is_organizer: u8,
    /// 1 if both who invites and who is invited have it in Proton Calendar.
    #[serde(default, deserialize_with = "crate::mail::yes")]
    pub is_proton_proton_invite: bool,
    /// Whether the user changed only their own copy of this repeat.
    #[serde(default, deserialize_with = "crate::mail::yes")]
    pub is_personal_single_edit: bool,
    /// Opens the encrypted shared parts, with the calendar's key.
    pub shared_key_packet: Option<String>,
    /// Does so with the address's key instead, for an invitation from
    /// another Proton account.
    pub address_key_packet: Option<String>,
    /// That address.
    #[serde(rename = "AddressID")]
    pub address_id: Option<AddressId>,
    /// Opens the encrypted calendar parts.
    pub calendar_key_packet: Option<String>,
    /// The parts that people who are invited share.
    #[serde(default, deserialize_with = "or_default")]
    pub shared_events: Vec<EventPart>,
    /// The parts of this calendar.
    #[serde(default, deserialize_with = "or_default")]
    pub calendar_events: Vec<EventPart>,
    /// The people invited.
    #[serde(default, deserialize_with = "or_default")]
    pub attendees_events: Vec<EventPart>,
    /// What they answered.
    #[serde(default, deserialize_with = "or_default")]
    pub attendees_info: AttendeesInfo,
    /// Its alerts; `null` for the calendar's usual ones.
    pub notifications: Option<Vec<EventAlert>>,
}

/// Which events of a window are asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventsKind {
    /// With a time, starting in the window.
    TimedInside,
    /// With a time, starting before it: still going, or repeating.
    TimedBefore,
    /// Of whole days, starting in the window.
    DaysInside,
    /// Of whole days, starting before it.
    DaysBefore,
}

impl EventsKind {
    /// All of them, in the order Proton's web app asks.
    pub const ALL: [Self; 4] = [
        Self::TimedInside,
        Self::TimedBefore,
        Self::DaysInside,
        Self::DaysBefore,
    ];
}

/// Events from one time to another.
#[derive(Clone, Debug)]
pub struct EventsWindow {
    /// From (Unix time, not before 1970).
    pub start: i64,
    /// To (Unix time).
    pub end: i64,
    /// The time zone that says when whole days begin.
    pub timezone: String,
}

/// A page of events.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EventsPage {
    /// The events.
    pub events: Vec<CalendarEvent>,
    /// 1 if there are more.
    #[serde(default)]
    pub more: u8,
}

/// What happened to an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventChange {
    /// It is gone.
    Deleted,
    /// It is new, or was changed.
    Changed,
}

impl<'de> Deserialize<'de> for EventChange {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match u8::deserialize(deserializer)? {
            0 => Self::Deleted,
            _ => Self::Changed,
        })
    }
}

/// One change of a calendar.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ChangedEvent {
    /// Which event.
    #[serde(rename = "ID")]
    pub id: CalendarEventId,
    /// What happened to it.
    pub action: EventChange,
}

/// What changed in a calendar.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarChanges {
    /// Where to ask from next time.
    #[serde(rename = "CalendarModelEventID")]
    pub cursor: String,
    /// 1 if there are more: ask again at once.
    #[serde(default)]
    pub more: u8,
    /// 1 if too much changed: read the calendar again.
    #[serde(default)]
    pub refresh: u8,
    /// The changes to events.
    #[serde(default, deserialize_with = "or_default")]
    pub calendar_events: Vec<ChangedEvent>,
}

/// What a new event is made of, or an event is changed to.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct EventContent {
    /// 1: what the web app sends for every event.
    pub permissions: u8,
    /// 1 if the user made the event. Only for changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_organizer: Option<u8>,
    /// 0: people who are invited keep their answers. Only for changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_breaking_change: Option<u8>,
    /// Whether the user changed only their own copy of an invitation.
    pub is_personal_single_edit: bool,
    /// Its alerts; `null` for the calendar's usual ones.
    pub notifications: Option<Vec<EventAlert>>,
    /// Its own color.
    pub color: Option<String>,
    /// The title of a video call made with Proton. Always `null` from here.
    pub video_conferencing_data: (),
    /// The session key of the shared parts. Only for new events.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_key_packet: Option<String>,
    /// The shared parts. Only who invites may send them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_event_content: Option<Vec<NewEventPart>>,
    /// One repeat that is cancelled, for people whose calendar is at Proton.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cancelled_occurrence_content: Vec<NewEventPart>,
    /// The session key of the calendar parts. Only for new events.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar_key_packet: Option<String>,
    /// The calendar parts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub calendar_event_content: Vec<NewEventPart>,
    /// The people invited, encrypted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attendees_event_content: Vec<NewEventPart>,
    /// What they answered. `None` in the copy of someone who is invited.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attendees: Option<Vec<AttendeeAnswer>>,
    /// Who is not invited any more, by address.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed_attendee_addresses: Vec<String>,
    /// Who is new and has an account at Proton: the event appears in their
    /// calendar.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added_proton_attendees: Vec<AddedAttendee>,
    /// The event in another calendar that this one takes over.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub moved_from: Option<MovedEvent>,
}

/// What someone answered, to send.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct AttendeeAnswer {
    /// As [`EventAttendee::token`].
    pub token: String,
    /// As [`EventAttendee::status`].
    pub status: u8,
    /// A note to the answer. Not used here.
    pub comment: (),
}

/// Someone with an account at Proton who is invited.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct AddedAttendee {
    /// Their address.
    pub email: String,
    /// The session key of the shared parts, encrypted to them (base64).
    pub address_key_packet: String,
}

/// Where a moved event was.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MovedEvent {
    /// The calendar it was in.
    #[serde(rename = "SourceCalendarID")]
    pub source_calendar_id: CalendarId,
    /// Its name in every calendar app.
    #[serde(rename = "UID")]
    pub uid: String,
    /// [`CalendarEvent::shared_event_id`].
    #[serde(rename = "SharedEventID")]
    pub shared_event_id: String,
}

/// One change to send.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum EventSync {
    /// Add an event.
    #[serde(rename_all = "PascalCase")]
    Create {
        /// 1: replace an event of the same name, as importing does. Not for an
        /// event that moves.
        #[serde(skip_serializing_if = "Option::is_none")]
        overwrite: Option<u8>,
        /// The event.
        event: Box<EventContent>,
    },
    /// Change an event.
    #[serde(rename_all = "PascalCase")]
    Update {
        /// Which.
        #[serde(rename = "ID")]
        id: CalendarEventId,
        /// What it is now.
        event: Box<EventContent>,
    },
    /// Delete an event.
    #[serde(rename_all = "PascalCase")]
    Delete {
        /// Which.
        #[serde(rename = "ID")]
        id: CalendarEventId,
        /// 0, or 1 when it goes on in another calendar.
        deletion_reason: u8,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SyncBody<'a> {
    #[serde(rename = "MemberID")]
    member_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_import: Option<u8>,
    events: &'a [EventSync],
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SyncAnswer {
    responses: Vec<SyncResponse>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SyncResponse {
    index: usize,
    response: SyncResult,
}

#[derive(Deserialize)]
struct SyncResult {
    #[serde(flatten)]
    outcome: ErrorBody,
    #[serde(rename = "Event")]
    event: Option<CalendarEvent>,
}

/// Body of `POST calendar/v1`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewCalendar {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub description: String,
    /// Its color.
    pub color: String,
    /// 1: it is shown.
    pub display: u8,
    /// The address that owns it.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
    /// The link to follow, for a subscribed one.
    #[serde(rename = "URL", skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What Proton knows about the link of a followed calendar.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Subscription {
    /// When Proton last read the link (Unix time), or 0.
    pub last_update_time: i64,
    /// 0 if that went well.
    pub status: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SubscriptionAnswer {
    calendar_subscription: Subscription,
}

/// Body of `POST calendar/v1/{id}/keys`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewCalendarKeys {
    /// The address that owns the calendar.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
    /// Over the passphrase.
    pub signature: String,
    /// Armored, locked.
    pub private_key: String,
    /// The passphrase, encrypted to the address.
    pub passphrase: SplitMessage,
}

/// An encrypted message, in its two halves.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SplitMessage {
    /// The encrypted text.
    pub data_packet: String,
    /// Its session key.
    pub key_packet: String,
}

/// How the user sees a calendar. What is `None` stays as it is.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MemberChange {
    /// Its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Its color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Whether it is shown (1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<u8>,
}

/// What is usual for a calendar's events. What is `None` stays as it is.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SettingsChange {
    /// How long a new event is, in minutes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_event_duration: Option<u32>,
    /// Alerts for events with a time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_part_day_notifications: Option<Vec<EventAlert>>,
    /// Alerts for events of whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_full_day_notifications: Option<Vec<EventAlert>>,
}

/// The user's settings for all calendars, as far as this app uses them.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CalendarUserSettings {
    /// Where new events go.
    #[serde(rename = "DefaultCalendarID")]
    pub default_calendar_id: Option<CalendarId>,
}

/// A calendar of public holidays that can be added.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct HolidaysCalendar {
    /// Its ID.
    #[serde(rename = "CalendarID")]
    pub calendar_id: CalendarId,
    /// The country, in its own words.
    pub country: String,
    /// Such as `no`.
    pub country_code: String,
    /// The language, in its own words.
    pub language: String,
    /// Such as `nb`.
    pub language_code: String,
    /// Opens the calendar. Everyone gets the same.
    pub passphrase: String,
    /// The key the passphrase is encrypted with.
    pub session_key: PublicSessionKey,
}

/// A session key that Proton hands out.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PublicSessionKey {
    /// Base64.
    pub key: String,
    /// Such as `aes256`.
    pub algorithm: String,
}

/// Body of `POST calendar/v1/{id}/invitations/{address}/join`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct JoinCalendar {
    /// The passphrase's session key for the address.
    pub passphrase_key_packet: String,
    /// Over the passphrase.
    pub signature: String,
    /// The calendar's color.
    pub color: String,
    /// Its usual alerts.
    pub default_full_day_notifications: Vec<EventAlert>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CalendarsAnswer {
    calendars: Vec<Calendar>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CalendarAnswer {
    calendar: NewCalendarAnswer,
}

/// A new calendar has no keys yet, and Proton may leave more out.
#[derive(Deserialize)]
struct NewCalendarAnswer {
    #[serde(rename = "ID")]
    id: CalendarId,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EventAnswer {
    event: CalendarEvent,
}

#[derive(Deserialize)]
struct CursorAnswer {
    #[serde(rename = "CalendarModelEventID")]
    cursor: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UserSettingsAnswer {
    calendar_user_settings: CalendarUserSettings,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DirectoryAnswer {
    calendars: Vec<HolidaysCalendar>,
}

impl ApiClient {
    /// `GET calendar/v1`: the user's calendars.
    pub async fn calendars(&self) -> Result<Vec<Calendar>, ApiError> {
        let answer: CalendarsAnswer = self.get("calendar/v1?OrderBy=0&ReturnFlags=1").await?;
        Ok(answer.calendars)
    }

    /// `GET calendar/v2/{id}/bootstrap`: a calendar's keys and settings.
    pub async fn calendar_bootstrap(&self, id: &CalendarId) -> Result<CalendarBootstrap, ApiError> {
        self.get(&format!("calendar/v2/{id}/bootstrap")).await
    }

    /// `POST calendar/v1`: a new calendar. It needs keys before it can be used.
    pub async fn create_calendar(&self, new: &NewCalendar) -> Result<CalendarId, ApiError> {
        let answer: CalendarAnswer = self.post("calendar/v1", new).await?;
        Ok(answer.calendar.id)
    }

    /// `POST calendar/v1/{id}/keys`: gives a new calendar its keys.
    pub async fn set_up_calendar(
        &self,
        id: &CalendarId,
        keys: &NewCalendarKeys,
    ) -> Result<(), ApiError> {
        let path = format!("calendar/v1/{id}/keys");
        self.post::<IgnoredAny>(&path, keys).await.map(drop)
    }

    /// `GET calendar/v1/{id}/subscription`: how reading a followed link went.
    pub async fn calendar_subscription(&self, id: &CalendarId) -> Result<Subscription, ApiError> {
        let path = format!("calendar/v1/{id}/subscription");
        let answer: SubscriptionAnswer = self.get(&path).await?;
        Ok(answer.calendar_subscription)
    }

    /// `PUT calendar/v1/{id}/members/{member}`: how the user sees a calendar.
    pub async fn change_calendar_member(
        &self,
        id: &CalendarId,
        member: &str,
        change: &MemberChange,
    ) -> Result<(), ApiError> {
        let path = format!("calendar/v1/{id}/members/{member}");
        self.put::<IgnoredAny>(&path, change).await.map(drop)
    }

    /// `PUT calendar/v1/{id}/settings`: what is usual for its events.
    pub async fn change_calendar_settings(
        &self,
        id: &CalendarId,
        change: &SettingsChange,
    ) -> Result<(), ApiError> {
        let path = format!("calendar/v1/{id}/settings");
        self.put::<IgnoredAny>(&path, change).await.map(drop)
    }

    /// `DELETE calendar/v1/{id}`: deletes a calendar with its events, or stops
    /// following a subscribed one.
    pub async fn delete_calendar(&self, id: &CalendarId) -> Result<(), ApiError> {
        let path = format!("calendar/v1/{id}");
        self.delete::<IgnoredAny>(&path).await.map(drop)
    }

    /// `DELETE calendar/v1/{id}/managed`: takes a calendar of public holidays away.
    pub async fn leave_holidays_calendar(&self, id: &CalendarId) -> Result<(), ApiError> {
        let path = format!("calendar/v1/{id}/managed");
        self.delete::<IgnoredAny>(&path).await.map(drop)
    }

    /// `GET calendar/v1/user-settings`.
    pub async fn calendar_user_settings(&self) -> Result<CalendarUserSettings, ApiError> {
        let answer: UserSettingsAnswer = self.get("calendar/v1/user-settings").await?;
        Ok(answer.calendar_user_settings)
    }

    /// `PUT calendar/v1/user-settings`: sets where new events go.
    pub async fn set_default_calendar(&self, id: &CalendarId) -> Result<(), ApiError> {
        let body = serde_json::json!({ "DefaultCalendarID": id });
        let path = "calendar/v1/user-settings";
        self.put::<IgnoredAny>(path, &body).await.map(drop)
    }

    /// `GET calendar/v1/{id}/events`: a page of the events in a window.
    pub async fn calendar_events(
        &self,
        id: &CalendarId,
        window: &EventsWindow,
        kind: EventsKind,
        page: usize,
    ) -> Result<EventsPage, ApiError> {
        let EventsWindow { start, end, .. } = window;
        let zone = encode_uri_component(&window.timezone);
        let kind = kind as u8;
        self.get(&format!(
            "calendar/v1/{id}/events?Start={start}&End={end}&Timezone={zone}\
             &Type={kind}&Page={page}&PageSize={EVENTS_PAGE}&MetaDataOnly=0"
        ))
        .await
    }

    /// `GET calendar/v1/{id}/events` without a window: a page of all events.
    pub async fn all_calendar_events(
        &self,
        id: &CalendarId,
        page: usize,
    ) -> Result<Vec<CalendarEvent>, ApiError> {
        let path = format!("calendar/v1/{id}/events?Page={page}&PageSize={EVENTS_PAGE}");
        Ok(self.get::<EventsPage>(&path).await?.events)
    }

    /// `GET calendar/v1/{id}/events/{event}`: one event.
    pub async fn calendar_event(
        &self,
        id: &CalendarId,
        event: &CalendarEventId,
    ) -> Result<CalendarEvent, ApiError> {
        let path = format!("calendar/v1/{id}/events/{event}");
        Ok(self.get::<EventAnswer>(&path).await?.event)
    }

    /// `GET calendar/v1/{id}/events?UID=`: an event that repeats, and what
    /// is there instead of single repeats.
    pub async fn calendar_events_named(
        &self,
        id: &CalendarId,
        uid: &str,
        page: usize,
    ) -> Result<Vec<CalendarEvent>, ApiError> {
        let uid = encode_uri_component(uid);
        let path = format!("calendar/v1/{id}/events?UID={uid}&Page={page}&PageSize={EVENTS_PAGE}");
        Ok(self.get::<EventsPage>(&path).await?.events)
    }

    /// `GET calendar/v1/{id}/modelevents/latest`: where to ask for changes from.
    pub async fn latest_calendar_change(&self, id: &CalendarId) -> Result<String, ApiError> {
        let path = format!("calendar/v1/{id}/modelevents/latest");
        Ok(self.get::<CursorAnswer>(&path).await?.cursor)
    }

    /// `GET calendar/v1/{id}/modelevents/{cursor}`: what changed since.
    pub async fn calendar_changes(
        &self,
        id: &CalendarId,
        cursor: &str,
    ) -> Result<CalendarChanges, ApiError> {
        self.get(&format!("calendar/v1/{id}/modelevents/{cursor}"))
            .await
    }

    /// `PUT calendar/v1/{id}/events/sync`: adds, changes and deletes events, in
    /// order. One answer for each; the event for those that are still there.
    pub async fn sync_calendar_events(
        &self,
        id: &CalendarId,
        member: &str,
        import: bool,
        events: &[EventSync],
    ) -> Result<Vec<Result<Option<CalendarEvent>, ApiError>>, ApiError> {
        let body = SyncBody {
            member_id: member,
            is_import: import.then_some(1),
            events,
        };
        let path = format!("calendar/v1/{id}/events/sync");
        let answer: SyncAnswer = self.put(&path, &body).await?;
        Ok(in_order(answer, events))
    }

    /// `GET calendar/v1/{id}/events/{event}/attendees`: a page of answers.
    /// The first one comes with the event.
    pub async fn more_event_attendees(
        &self,
        id: &CalendarId,
        event: &CalendarEventId,
        page: usize,
    ) -> Result<AttendeesInfo, ApiError> {
        let path = format!("calendar/v1/{id}/events/{event}/attendees?Page={page}");
        self.get(&path).await
    }

    /// `PUT calendar/v1/{id}/events/{event}/attendees/{attendee}`: answers an
    /// invitation. `status` is as [`EventAttendee::status`], and `time` is that
    /// of the answer (Unix time).
    pub async fn answer_calendar_invitation(
        &self,
        event: &CalendarEvent,
        attendee: &str,
        status: u8,
        time: i64,
    ) -> Result<CalendarEvent, ApiError> {
        let (calendar, id) = (&event.calendar_id, &event.id);
        let path = format!("calendar/v1/{calendar}/events/{id}/attendees/{attendee}");
        let body = serde_json::json!({ "Status": status, "UpdateTime": time });
        Ok(self.put::<EventAnswer>(&path, &body).await?.event)
    }

    /// `PUT calendar/v1/{id}/events/{event}/personal`: the user's own alerts
    /// and color for an event of someone else.
    pub async fn change_own_part(
        &self,
        event: &CalendarEvent,
        alerts: Option<&[EventAlert]>,
        color: Option<&str>,
    ) -> Result<CalendarEvent, ApiError> {
        let (calendar, id) = (&event.calendar_id, &event.id);
        let path = format!("calendar/v1/{calendar}/events/{id}/personal");
        let body = serde_json::json!({ "Notifications": alerts, "Color": color });
        Ok(self.put::<EventAnswer>(&path, &body).await?.event)
    }

    /// `PUT calendar/v1/{id}/events/{event}/upgrade`: gives an invitation that
    /// came by itself a key that the calendar opens.
    pub async fn adopt_invitation(
        &self,
        event: &CalendarEvent,
        shared_key_packet: &str,
    ) -> Result<CalendarEvent, ApiError> {
        let (calendar, id) = (&event.calendar_id, &event.id);
        let path = format!("calendar/v1/{calendar}/events/{id}/upgrade");
        let body = serde_json::json!({ "SharedKeyPacket": shared_key_packet });
        Ok(self.put::<EventAnswer>(&path, &body).await?.event)
    }

    /// `GET calendar/v1/directory`: the calendars of public holidays.
    pub async fn holidays_calendars(&self) -> Result<Vec<HolidaysCalendar>, ApiError> {
        const HOLIDAYS: u8 = 2;
        let path = format!("calendar/v1/directory?Type={HOLIDAYS}");
        Ok(self.get::<DirectoryAnswer>(&path).await?.calendars)
    }

    /// `POST calendar/v1/{id}/invitations/{address}/join`: adds a calendar of
    /// public holidays.
    pub async fn join_holidays_calendar(
        &self,
        id: &CalendarId,
        address: &AddressId,
        body: &JoinCalendar,
    ) -> Result<(), ApiError> {
        let path = format!("calendar/v1/{id}/invitations/{address}/join");
        self.post::<IgnoredAny>(&path, body).await.map(drop)
    }
}

/// The answers in the order of the questions. Proton says nothing about an
/// event that it deleted. Any other that it left out counts as failed.
fn in_order(
    answer: SyncAnswer,
    events: &[EventSync],
) -> Vec<Result<Option<CalendarEvent>, ApiError>> {
    let mut results: Vec<_> = events
        .iter()
        .map(|event| match event {
            EventSync::Delete { .. } => Ok(None),
            _ => Err(ApiError::Decode("no answer for this event".to_owned())),
        })
        .collect();
    for SyncResponse { index, response } in answer.responses {
        let ErrorBody {
            code,
            error,
            details,
        } = response.outcome;
        let Some(result) = results.get_mut(index) else {
            continue;
        };
        *result = if code::is_ok(code) {
            Ok(response.event)
        } else {
            Err(ApiError::Api {
                status: 200,
                code,
                message: error,
                details,
            })
        };
    }
    results
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn changes_are_sent_as_the_web_app_sends_them() {
        let content = EventContent {
            permissions: 1,
            shared_key_packet: Some("a2V5".to_owned()),
            shared_event_content: Some(Vec::new()),
            attendees: Some(Vec::new()),
            ..EventContent::default()
        };
        let create = EventSync::Create {
            overwrite: Some(0),
            event: Box::new(content.clone()),
        };
        assert_eq!(
            serde_json::to_value(create).expect("encodes"),
            json!({ "Overwrite": 0, "Event": {
                "Permissions": 1, "IsPersonalSingleEdit": false, "Notifications": null,
                "Color": null, "VideoConferencingData": null, "SharedKeyPacket": "a2V5",
                "SharedEventContent": [], "Attendees": [],
            }})
        );
        let moved = EventSync::Create {
            overwrite: Some(0),
            event: Box::new(EventContent {
                moved_from: Some(MovedEvent {
                    source_calendar_id: CalendarId::new("c"),
                    uid: "u".to_owned(),
                    shared_event_id: "s".to_owned(),
                }),
                ..content
            }),
        };
        let moved = serde_json::to_value(moved).expect("encodes");
        assert_eq!(moved["Event"]["SourceCalendarID"], "c");
        assert_eq!(moved["Event"]["UID"], "u");
        let delete = EventSync::Delete {
            id: CalendarEventId::new("e"),
            deletion_reason: 0,
        };
        assert_eq!(
            serde_json::to_value(delete).expect("encodes"),
            json!({ "ID": "e", "DeletionReason": 0 })
        );
    }

    #[test]
    fn every_change_gets_its_own_answer() {
        let answer = json!({ "Responses": [
            { "Index": 2, "Response": { "Code": 2001, "Error": "Too long" } },
            { "Index": 0, "Response": { "Code": 1000 } },
            { "Index": 9, "Response": { "Code": 1000 } },
        ]});
        let answer = serde_json::from_value(answer).expect("decodes");
        let create = || EventSync::Create {
            overwrite: None,
            event: Box::default(),
        };
        let results = in_order(answer, &[create(), create(), create()]);
        assert!(matches!(results[0], Ok(None)));
        assert!(matches!(results[1], Err(ApiError::Decode(_))));
        assert_eq!(results[2].as_ref().expect_err("refused").code(), Some(2001));
    }

    #[test]
    fn a_deletion_without_an_answer_is_done() {
        let delete = |id| EventSync::Delete {
            id: CalendarEventId::new(id),
            deletion_reason: 0,
        };
        let silent = serde_json::from_value(json!({ "Responses": [] })).expect("decodes");
        assert!(matches!(in_order(silent, &[delete("a")])[..], [Ok(None)]));
        let refused = json!({ "Responses": [
            { "Index": 1, "Response": { "Code": 2061, "Error": "Not there" } },
        ]});
        let refused = serde_json::from_value(refused).expect("decodes");
        let results = in_order(refused, &[delete("a"), delete("b")]);
        assert!(matches!(results[..], [Ok(None), Err(ApiError::Api { .. })]));
    }

    #[test]
    fn lists_may_be_missing_or_null() {
        let event = json!({
            "ID": "e", "SharedEventID": "s", "CalendarID": "c", "UID": "u", "StartTime": 0,
            "SharedEvents": null, "AttendeesInfo": null,
        });
        let event: CalendarEvent = serde_json::from_value(event).expect("decodes");
        assert!(event.shared_events.is_empty() && event.notifications.is_none());
    }
}
