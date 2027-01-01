//! Made-up accounts, calendars and events for the unit tests, and for looking
//! at the layout.

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Profile, Service, Typed, Way};
use calendar_data::{Alert, Answer, Event, Moment, Person, Role, Scope, Tz};
use chrono::{Duration, NaiveDate, NaiveDateTime};

use crate::{
    Calendar, CalendarChange, CalendarId, CalendarService, Entry, EventId, Holidays, Imported,
    Kind, NewCalendar, Problem, Shown, Usual, UsualChange,
};

pub(crate) fn day(text: &str) -> NaiveDate {
    text.parse().expect("a day")
}

/// A time in Oslo.
pub(crate) fn time(text: &str) -> Moment {
    let clock = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time");
    Moment::Time(clock, Tz::Europe__Oslo)
}

/// An account with this name, and an ID made of it.
pub(crate) fn account(name: &str) -> AccountInfo {
    AccountInfo {
        id: AccountId(format!("id-{name}")),
        service: Service::Proton,
        name: name.to_owned(),
        email: format!("{name}@example.org"),
        profile: Profile::default(),
        signed_in_at: 0,
        state: State::Active,
        waiting_until: None,
        in_combined: true,
        ways: Way::ALL.to_vec(),
        apps: Vec::new(),
        default_for: [],
        notify: true,
    }
}

pub(crate) fn calendar(name: &str) -> Calendar {
    Calendar {
        id: CalendarId(format!("cal-{name}==")),
        name: name.to_owned(),
        about: String::new(),
        color: "#8080FF".to_owned(),
        shown: true,
        kind: Kind::Own,
        owner: None,
        address: "one@example.org".to_owned(),
        writable: true,
        usable: true,
        is_default: false,
    }
}

/// An event with this title, and IDs made of it.
pub(crate) fn shown(title: &str, start: Moment, end: Moment) -> Shown {
    let calendar = calendar("Personal");
    let mut event = Event::new(format!("{title}@example.org"), start, end);
    event.title = title.to_owned();
    Shown {
        account: account("one"),
        entry: Entry {
            calendar: calendar.id.clone(),
            id: EventId(format!("event-{title}==")),
            event,
            unreadable: None,
            doubt: None,
            role: Role::Alone,
        },
        calendar,
    }
}

/// An account's calendars as the pages show them, all made up, to look at the
/// layout. It says nothing about how a service answers: only the real one can
/// (`docs/testing.md`). Nothing can be changed in it.
#[derive(Default)]
pub(crate) struct Samples {
    /// An account that has no calendar yet.
    pub is_new: bool,
}

/// The day the samples are around, a Thursday.
pub(crate) const SAMPLE_DAY: &str = "2027-01-14";

const ONE_WORD: &str = "Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamten";
/// The titles of the invitations.
pub(crate) const INVITED: &str = "Choir";
const LONG_INVITED: &str = "Planning of the summer party of the neighbourhood association";
const LONG: &str = "Annual general meeting of the neighbourhood association, second attempt";

impl Samples {
    fn calendars() -> Vec<Calendar> {
        let mut all = vec![
            calendar("Personal"),
            calendar("Meetings of the neighbourhood association and its working groups"),
            calendar("Public holidays"),
        ];
        all[0].is_default = true;
        all[1].color = "#1DA583".to_owned();
        all[2].color = "#C44800".to_owned();
        all[2].kind = Kind::Holidays;
        all[2].writable = false;
        all
    }

    fn entries(of: &CalendarId) -> Vec<Entry> {
        let all = Self::calendars();
        let at = |start: &str, end: &str| (time(start), time(end));
        let whole = |first: &str, after: &str| (Moment::Day(day(first)), Moment::Day(day(after)));
        // Only what is still to come waits for an answer.
        let soon = |days: i64| {
            let day = chrono::Utc::now().date_naive() + Duration::days(days);
            (time(&format!("{day} 12:00")), time(&format!("{day} 13:00")))
        };
        let made: Vec<(&str, (Moment, Moment))> = if *of == all[0].id {
            vec![
                (INVITED, soon(2)),
                (LONG_INVITED, soon(3)),
                ("Dinner", at("2027-01-14 18:00", "2027-01-14 20:00")),
                ("Train", at("2027-01-14 18:30", "2027-01-14 19:00")),
                ("Dentist", at("2027-01-05 09:00", "2027-01-05 09:30")),
                ("Trip", whole("2027-01-15", "2027-01-17")),
                (ONE_WORD, at("2027-01-12 07:00", "2027-01-12 08:00")),
            ]
        } else if *of == all[1].id {
            let mut many = vec![(LONG, at("2027-01-14 17:30", "2027-01-14 21:00"))];
            many.extend((0..5).map(|_| (LONG, at("2027-01-13 10:00", "2027-01-13 11:30"))));
            many
        } else {
            vec![("Epiphany", whole("2027-01-06", "2027-01-07"))]
        };
        let entries = made
            .into_iter()
            .enumerate()
            .map(|(number, (title, (start, end)))| {
                let mut entry = shown(title, start, end).entry;
                entry.calendar = of.clone();
                entry.id = EventId(format!("{number}-{}", of.0));
                entry.event.place = "The hall behind the library, Storgata 1, Oslo".to_owned();
                entry.event.note = format!("{LONG}. ").repeat(3);
                let me = Person::new("one@example.org");
                let mut other = Person::new(format!("{ONE_WORD}@example.org").to_lowercase());
                match title {
                    "Dinner" => {
                        other.answer = Answer::Maybe;
                        entry.role = Role::Host;
                        entry.event.organizer = Some(me);
                        entry.event.people = vec![other, Person::new("two@example.org")];
                    }
                    INVITED | LONG_INVITED => {
                        entry.role = Role::Guest(Answer::None);
                        entry.event.organizer = Some(other);
                        entry.event.people = vec![me];
                    }
                    _ => {}
                }
                entry
            });
        entries.collect()
    }
}

const NOT_HERE: Problem = Problem::EventGone;

#[async_trait::async_trait]
impl CalendarService for Samples {
    fn colors(&self) -> &'static [(&'static str, &'static str)] {
        &[("Purple", "#8080FF"), ("Fern", "#3CBB3A")]
    }
    fn addresses(&self) -> Vec<String> {
        vec![
            "one@example.org".to_owned(),
            "somebody.with.a.long.name@example.org".to_owned(),
        ]
    }
    async fn calendars(&self) -> Result<Vec<Calendar>, Problem> {
        Ok(if self.is_new {
            Vec::new()
        } else {
            Self::calendars()
        })
    }
    async fn events(
        &self,
        of: &CalendarId,
        first: NaiveDate,
        last: NaiveDate,
        zone: Tz,
    ) -> Result<Vec<Entry>, Problem> {
        let mut found = Self::entries(of);
        found.retain(|one| {
            let on = |moment: Moment| moment.seen_in(zone).date();
            on(one.event.start) <= last && on(one.event.end) >= first
        });
        Ok(found)
    }
    async fn everything(&self, of: &CalendarId) -> Result<Vec<Entry>, Problem> {
        Ok(Self::entries(of))
    }
    async fn event(&self, of: &CalendarId, id: &EventId) -> Result<Entry, Problem> {
        let mut all = Self::entries(of).into_iter();
        all.find(|one| one.id == *id).ok_or(NOT_HERE)
    }
    async fn refresh(&self) -> Result<bool, Problem> {
        Ok(false)
    }
    async fn create(&self, _: &CalendarId, _: Event) -> Result<EventId, Problem> {
        Err(NOT_HERE)
    }
    async fn change(
        &self,
        _: &CalendarId,
        _: &EventId,
        _: Moment,
        _: Event,
        _: Scope,
    ) -> Result<EventId, Problem> {
        Err(NOT_HERE)
    }
    async fn delete(
        &self,
        _: &CalendarId,
        _: &EventId,
        _: Moment,
        _: Scope,
    ) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn move_to(
        &self,
        _: &CalendarId,
        _: &EventId,
        _: &CalendarId,
    ) -> Result<EventId, Problem> {
        Err(NOT_HERE)
    }
    async fn answer(&self, _: &CalendarId, _: &EventId, _: Answer) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn create_calendar(&self, _: &NewCalendar) -> Result<CalendarId, Problem> {
        Err(NOT_HERE)
    }
    async fn change_calendar(&self, _: &CalendarId, _: &CalendarChange) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn needs_password(&self, _: &CalendarId) -> Result<bool, Problem> {
        Ok(true)
    }
    async fn delete_calendar(&self, _: &CalendarId, _: Option<Typed>) -> Result<(), Problem> {
        Err(Problem::Other("That password is not right.".to_owned()))
    }
    async fn set_default(&self, _: &CalendarId) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn usual(&self, _: &CalendarId) -> Result<Usual, Problem> {
        Ok(Usual {
            minutes: 30,
            alerts: vec![Alert::notification(15)],
            day_alerts: vec![Alert::notification(900)],
        })
    }
    async fn usual_lately(&self, id: &CalendarId) -> Result<Usual, Problem> {
        self.usual(id).await
    }
    async fn set_usual(&self, _: &CalendarId, _: &UsualChange) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn holidays(&self) -> Result<Vec<Holidays>, Problem> {
        Ok(vec![Holidays {
            id: CalendarId("holidays".to_owned()),
            country: "Bosna i Hercegovina, Federacija".to_owned(),
            language: "Hrvatski".to_owned(),
        }])
    }
    async fn add_holidays(&self, _: &CalendarId, _: &str) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn import(&self, _: &CalendarId, _: &str, _: Tz) -> Result<Imported, Problem> {
        Err(NOT_HERE)
    }
    async fn export(&self, _: &CalendarId, _: Tz) -> Result<(String, usize), Problem> {
        Err(NOT_HERE)
    }
}
