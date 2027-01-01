//! Events with other people: who the user is in them, inviting, answering, and
//! the emails that go with it.
//!
//! The order of the steps is that of Proton's web app
//! (`eventActions/inviteActions.ts`, `getSaveSingleEventActions.ts` and
//! `getChangePartstatActions.ts`): people are told first and the event is
//! saved then, so that a mail that can't be sent changes nothing.

use calendar_data::{Answer, Event, Letter, Person, Property, Role, Told, is_at_other_times};
use chrono::Utc;
use proton_api::{CalendarEvent, CalendarEventId, CalendarId};
use proton_auth::{AccountKeys, AddressKeys};
use proton_crypto::{PublicKey, SessionKey, open_key, seal_event_key};
use proton_mail::{Draft, FileForDraft, MailError};
use sha1::{Digest, Sha1};

use crate::opened::{Known, Opened};
use crate::{CalendarError, Calendars};

/// The most people that Proton lets an event have (`MAX_ATTENDEES`).
const PEOPLE: usize = 100;

/// An address the way Proton compares its own ones: without dots, hyphens,
/// underscores, or what comes after a plus (`canonicalizeInternalEmail`).
fn plain(email: &str) -> String {
    let (name, place) = email.rsplit_once('@').unwrap_or((email, ""));
    let name = name.split('+').next().unwrap_or_default();
    let name: String = name.chars().filter(|c| !"._-".contains(*c)).collect();
    format!("{name}@{place}").to_lowercase()
}

/// The account's address that this one leads to.
fn own_address<'a>(account: &'a AccountKeys, email: &str) -> Option<&'a AddressKeys> {
    let wanted = plain(email);
    let mut own = account.addresses.iter();
    own.find(|address| plain(&address.email) == wanted)
}

/// The user among the people who are invited, with their address. If several of
/// their addresses are, the one they answered with.
fn own_place<'a, 'e>(
    account: &'a AccountKeys,
    event: &'e Event,
) -> Option<(&'e Person, &'a AddressKeys)> {
    let own = |person: &'e Person| Some((person, own_address(account, &person.email)?));
    let mut places = event.people.iter().filter_map(own);
    let first = places.next()?;
    if first.0.answer != Answer::None {
        return Some(first);
    }
    let answered = places.find(|(person, _)| person.answer != Answer::None);
    Some(answered.unwrap_or(first))
}

pub(crate) fn role(account: &AccountKeys, event: &Event) -> Role {
    let Some(organizer) = &event.organizer else {
        return if event.people.is_empty() {
            Role::Alone
        } else {
            Role::Onlooker
        };
    };
    if own_address(account, &organizer.email).is_some() {
        return Role::Host;
    }
    own_place(account, event).map_or(Role::Onlooker, |(person, _)| Role::Guest(person.answer))
}

/// How the encrypted list and the open list of answers name someone
/// (`generateAttendeeToken`). `canonical` is their address as Proton compares
/// it. It is a name, and protects nothing.
fn token(canonical: &str, uid: &str) -> String {
    hex::encode(Sha1::digest(format!("{uid}{canonical}")))
}

/// What Proton calls an answer.
pub(crate) fn status(answer: Answer) -> u8 {
    match answer {
        Answer::None => 0,
        Answer::Maybe => 1,
        Answer::No => 2,
        Answer::Yes => 3,
    }
}

/// Who is told what about a change, once it is clear that they can be.
#[derive(Default)]
pub(crate) struct News {
    pub told: Told,
    /// The keys of those with a Proton account who get the event into their
    /// calendar.
    pub keys: Vec<(String, PublicKey)>,
}

impl News {
    /// The addresses of those who aren't part of the event any more.
    pub fn removed(&self) -> Vec<String> {
        let removed = self.told.withdrawn.iter();
        removed.map(|one| one.email.clone()).collect()
    }
}

/// Lines in an invitation that only Proton Calendar reads. They let someone
/// with a Proton account open the event itself.
fn shared_lines(raw: &CalendarEvent, key: &SessionKey) -> [Property; 2] {
    [
        Property::text("X-PM-SHARED-EVENT-ID", &raw.shared_event_id),
        Property::text("X-PM-SESSION-KEY", &open_key(key)),
    ]
}

impl Calendars {
    /// Gives an event's people what Proton needs to know them by, and the
    /// organizer. `before` is the event as it was. What people answered stays,
    /// unless it takes place at other times now.
    pub(crate) async fn settle_people(
        &self,
        opened: &Opened,
        event: &mut Event,
        before: Option<&Event>,
    ) -> Result<(), CalendarError> {
        let host = before.and_then(|before| before.organizer.clone());
        if event.people.is_empty() {
            event.organizer = host;
            return Ok(());
        }
        if event.people.len() > PEOPLE {
            let limit = "Proton takes at most 100 people in an event";
            return Err(CalendarError::Limit(limit.to_owned()));
        }
        let address = self.account.address(&opened.address_id);
        let address = address.ok_or(CalendarError::Inactive)?;
        event.organizer = Some(host.unwrap_or_else(|| Person::new(&address.email)));
        let again = before.is_some_and(|before| is_at_other_times(before, event));
        let known: &[Person] = before.map_or(&[], |before| &before.people);
        let mut people: Vec<Person> = Vec::new();
        for mut person in std::mem::take(&mut event.people) {
            let email = person.email.trim().to_owned();
            person.email = email;
            if own_address(&self.account, &person.email).is_some() {
                let limit = "you can't invite your own address";
                return Err(CalendarError::Limit(limit.to_owned()));
            }
            if people.iter().any(|other| other.is(&person.email)) {
                continue;
            }
            let there = known.iter().find(|other| other.is(&person.email));
            person.token = there.and_then(|other| other.token.clone());
            person.answer = there
                .filter(|_| !again)
                .map_or(Answer::None, |other| other.answer);
            people.push(person);
        }
        let new = people.iter().filter(|person| person.token.is_none());
        let new: Vec<&str> = new.map(|person| &*person.email).collect();
        let mut canonical = self.api.canonical_emails(&new).await?.into_iter();
        for person in people.iter_mut().filter(|person| person.token.is_none()) {
            let canonical = canonical.next().unwrap_or_else(|| person.email.clone());
            person.token = Some(token(&canonical, &event.uid));
        }
        // Two ways to write one address.
        let mut seen = std::collections::BTreeSet::new();
        people.retain(|person| seen.insert(person.token.clone()));
        event.people = people;
        Ok(())
    }

    /// Finds out who is told what, and that a mail can reach each of them.
    /// `everyone_new` when everybody gets the event as a new one.
    pub(crate) async fn news(
        &self,
        before: Option<&Event>,
        after: Option<&Event>,
        everyone_new: bool,
    ) -> Result<News, CalendarError> {
        let mut told = Told::of(before, after);
        let mut keys = Vec::new();
        for (people, new) in [(&told.invited, true), (&told.updated, everyone_new)] {
            for person in people {
                let key = self.mail.proton_key(&person.email).await?;
                keys.extend(key.filter(|_| new).map(|key| (person.email.clone(), key)));
            }
        }
        // Someone whom no mail reaches can still be taken out.
        let mut withdrawn = Vec::new();
        for person in told.withdrawn {
            match self.mail.proton_key(&person.email).await {
                Ok(_) => withdrawn.push(person),
                Err(MailError::BadAddress(_) | MailError::TrustedKey(..)) => {}
                Err(error) => return Err(error.into()),
            }
        }
        told.withdrawn = withdrawn;
        Ok(News { told, keys })
    }

    /// Sends the emails about a change of an event. `raw` and `key` are those
    /// of the event that Proton has for it.
    pub(crate) async fn tell(
        &self,
        opened: &Opened,
        news: &News,
        before: Option<&Event>,
        after: Option<&Event>,
        (raw, key): (&CalendarEvent, &SessionKey),
    ) -> Result<(), CalendarError> {
        let extra = shared_lines(raw, key);
        let Told {
            invited,
            updated,
            withdrawn,
        } = &news.told;
        if let Some(after) = after {
            if !invited.is_empty() {
                let letter = Letter::invitation(after, &extra);
                self.post(opened, invited, letter).await?;
            }
            if let Some(before) = before.filter(|_| !updated.is_empty()) {
                let letter = Letter::update(before, after, &extra);
                self.post(opened, updated, letter).await?;
            }
        }
        if let Some(before) = before.filter(|_| !withdrawn.is_empty()) {
            let mut cancelled = before.clone();
            if after.is_none() {
                cancelled.sequence = Some(before.sequence.unwrap_or(0) + 1);
            }
            let letter = Letter::cancellation(&cancelled, withdrawn, &extra[..1]);
            self.post(opened, withdrawn, letter).await?;
        }
        Ok(())
    }

    async fn post(
        &self,
        opened: &Opened,
        to: &[Person],
        letter: Letter,
    ) -> Result<(), CalendarError> {
        let address = self.account.address(&opened.address_id);
        self.post_from(address.ok_or(CalendarError::Inactive)?, to, letter)
            .await
    }

    async fn post_from(
        &self,
        address: &AddressKeys,
        to: &[Person],
        letter: Letter,
    ) -> Result<(), CalendarError> {
        let to = to.iter().map(|person| proton_api::Person {
            name: person.name.clone().unwrap_or_else(|| person.email.clone()),
            address: person.email.clone(),
            is_proton: false,
        });
        let draft = Draft {
            from: address.id.clone(),
            to: to.collect(),
            subject: letter.subject,
            text: letter.text,
            ..Draft::default()
        };
        let file = FileForDraft {
            name: "invite.ics".to_owned(),
            mime_type: letter.mime_type,
            content_id: None,
            content: letter.file.into(),
        };
        Ok(self.mail.send_directly(&draft, file).await?)
    }

    /// Answers an invitation, and tells who invited. For an event that
    /// repeats, it is the answer to all of it.
    pub async fn answer(
        &self,
        id: &CalendarId,
        event: &CalendarEventId,
        answer: Answer,
    ) -> Result<(), CalendarError> {
        let opened = self.opened(id).await?;
        let mut opened = opened.lock().await;
        let raw = self.api.calendar_event(id, event).await;
        let raw = raw.map_err(CalendarError::from_event)?;
        opened
            .keep_all(&self.api, &self.account, &self.signers, vec![raw])
            .await?;
        let known = opened.events[event].clone();
        self.answer_known(&mut opened, &known, answer).await
    }

    pub(crate) async fn answer_known(
        &self,
        opened: &mut Opened,
        known: &Known,
        answer: Answer,
    ) -> Result<(), CalendarError> {
        let event = &known.read.event;
        let Role::Guest(before) = known.read.role else {
            return Err(CalendarError::NotInvited);
        };
        if let Some(reason) = &known.read.unreadable {
            return Err(CalendarError::Unreadable(reason.clone()));
        }
        let place = own_place(&self.account, event).zip(event.organizer.as_ref());
        let ((me, address), host) = place.ok_or(CalendarError::NotInvited)?;
        let mut answers = known.raw.attendees_info.attendees.iter();
        let mine = answers.find(|one| Some(&one.token) == me.token.as_ref());
        let mine = mine.ok_or(CalendarError::NotInvited)?.id.clone();

        let mut raw = known.raw.clone();
        if raw.address_key_packet.is_some() {
            // It came by itself, and only the address opens it so far.
            let keys = opened.event_keys(&raw, &self.account)?;
            let packet = seal_event_key(&keys.shared, opened.key())?;
            raw = self.api.adopt_invitation(&raw, &packet).await?;
        }
        let by_itself = raw.is_proton_proton_invite;
        let reply = Property::new("X-PM-PROTON-REPLY", "true").with("TYPE", "boolean");
        let extra = by_itself.then_some(reply);
        let letter = Letter::answer(event, &me.email, answer, extra.as_slice());
        let host = std::slice::from_ref(host);
        // Between Proton's own calendars the answer itself arrives. Elsewhere
        // only the mail does, so nothing is noted unless it was sent.
        if !by_itself {
            self.post_from(address, host, letter.clone()).await?;
        }
        let (status, now) = (status(answer), Utc::now().timestamp());
        let answered = self
            .api
            .answer_calendar_invitation(&raw, &mine, status, now)
            .await;
        raw = answered.map_err(CalendarError::from_event)?;
        // Only what the user may go to reminds them.
        let comes = |answer| matches!(answer, Answer::Yes | Answer::Maybe);
        if comes(answer) != comes(before) {
            let alerts: Option<&[_]> = if comes(answer) { None } else { Some(&[]) };
            let color = raw.color.clone();
            raw = self
                .api
                .change_own_part(&raw, alerts, color.as_deref())
                .await?;
        }
        opened
            .keep_all(&self.api, &self.account, &self.signers, vec![raw])
            .await?;
        if by_itself {
            self.post_from(address, host, letter).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use calendar_data::{Moment, Tz};
    use proton_api::AddressId;

    use super::*;

    fn account() -> AccountKeys {
        let address = |email: &str| AddressKeys {
            id: AddressId::new(email),
            email: email.to_owned(),
            keys: Vec::new(),
        };
        AccountKeys {
            user_keys: Vec::new(),
            addresses: vec![address("some.one@proton.me"), address("me@example.org")],
        }
    }

    fn event(host: Option<&str>, people: &[&str]) -> Event {
        let day = chrono::NaiveDate::from_ymd_opt(2027, 1, 14).expect("a day");
        let time = Moment::Time(day.and_hms_opt(18, 0, 0).expect("a time"), Tz::UTC);
        let mut event = Event::new("a@proton.me".to_owned(), time, time);
        event.organizer = host.map(Person::new);
        event.people = people.iter().map(|one| Person::new(*one)).collect();
        event
    }

    #[test]
    fn the_user_is_found_among_the_people() {
        let account = account();
        let role = |event: &Event| role(&account, event);
        assert_eq!(role(&event(None, &[])), Role::Alone);
        assert_eq!(
            role(&event(Some("someone@proton.me"), &["x@example.org"])),
            Role::Host
        );
        let mut invited = event(
            Some("x@example.org"),
            &["Some-One+club@proton.me", "me@example.org"],
        );
        assert_eq!(role(&invited), Role::Guest(Answer::None));
        invited.people[1].answer = Answer::Maybe;
        assert_eq!(role(&invited), Role::Guest(Answer::Maybe));
        assert_eq!(
            role(&event(Some("x@example.org"), &["y@example.org"])),
            Role::Onlooker
        );
    }

    #[test]
    fn people_are_named_as_the_web_app_does() {
        // SHA-1 of "abc", split between the two.
        assert_eq!(token("c", "ab"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }
}
