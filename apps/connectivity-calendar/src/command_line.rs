//! The command line.

use std::io::{IsTerminal, Write};
use std::net::SocketAddr;
use std::path::PathBuf;

use accounts_client::Typed;
use app_ui::web::{Options, Web};
use axum::Router;
use calendar_data::Tz;
use chrono::{Duration, NaiveDate};
use clap::{Args, Parser, Subcommand, ValueEnum};
use connectivity_calendar::input::{Fields, read_alerts};
use connectivity_calendar::mcp::CalendarTools;
use connectivity_calendar::{
    Answer, Backend, CalendarChange, Hub, Scope, Shown, Together, described, words, written,
    written_calendar,
};
use serde_json::{Value, json};

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// Your calendars in every account.
///
/// A calendar is written by its name, with an account in front if several have
/// one (Work:Personal). An event is written as the id:… from a listing, which
/// also says which repeat is meant.
#[derive(Parser)]
#[command(name = "connectivity-calendar", version)]
pub struct Arguments {
    /// Answer with JSON, for scripts
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

impl Arguments {
    /// Whether to open the window: without a command.
    pub fn is_window(&self) -> bool {
        self.command.is_none()
    }
}

/// Which repeats of an event are meant.
#[derive(Clone, Copy, ValueEnum)]
enum ScopeName {
    /// Only this one
    This,
    /// This one and later ones
    Later,
    /// All
    All,
}

impl From<ScopeName> for Scope {
    fn from(name: ScopeName) -> Self {
        match name {
            ScopeName::This => Self::This,
            ScopeName::Later => Self::Later,
            ScopeName::All => Self::All,
        }
    }
}

/// An answer to an invitation.
#[derive(Clone, Copy, ValueEnum)]
enum AnswerName {
    Yes,
    Maybe,
    No,
}

impl From<AnswerName> for Answer {
    fn from(name: AnswerName) -> Self {
        match name {
            AnswerName::Yes => Self::Yes,
            AnswerName::Maybe => Self::Maybe,
            AnswerName::No => Self::No,
        }
    }
}

#[derive(Args)]
struct UsualArguments {
    calendar: String,
    /// How long new events are, in minutes
    #[arg(long)]
    minutes: Option<u32>,
    /// An alert for events with a time, as 15m, or none
    #[arg(long = "alert")]
    alerts: Option<Vec<String>>,
    /// An alert for whole days, as 1d@09:00, or none
    #[arg(long = "whole-day-alert")]
    day_alerts: Option<Vec<String>>,
}

#[derive(Subcommand)]
enum Command {
    /// Show the accounts
    Accounts,
    /// List the calendars
    Calendars,
    /// List what takes place, from today or another day
    Agenda {
        /// The first day, as 2027-01-14
        first: Option<NaiveDate>,
        /// How many days
        #[arg(long, default_value_t = 7, value_parser = clap::value_parser!(u16).range(1..=400))]
        days: u16,
        /// Only this account's
        #[arg(long)]
        account: Option<String>,
    },
    /// Show everything about an event
    Show { event: String },
    /// Search events in all accounts
    Search {
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// List invitations that wait for an answer
    Invitations,
    /// Add an event
    New {
        /// The calendar it goes in
        #[arg(long)]
        calendar: Option<String>,
        #[command(flatten)]
        fields: Fields,
    },
    /// Change an event
    Change {
        event: String,
        /// Which repeats, if it repeats
        #[arg(long)]
        scope: Option<ScopeName>,
        #[command(flatten)]
        fields: Fields,
    },
    /// Answer an invitation. Who invited gets an email
    Answer { event: String, answer: AnswerName },
    /// Copy an event to a calendar, also of another account
    Cp { event: String, calendar: String },
    /// Move an event to a calendar, also of another account
    Mv { event: String, calendar: String },
    /// Delete an event for good
    Rm {
        event: String,
        /// Which repeats, if it repeats
        #[arg(long)]
        scope: Option<ScopeName>,
        /// Don't ask
        #[arg(long)]
        yes: bool,
    },
    /// Make a calendar
    NewCalendar {
        name: String,
        /// The account it goes in
        #[arg(long)]
        account: Option<String>,
        /// What it is for
        #[arg(long, default_value = "")]
        about: String,
        /// Its color, as Fern
        #[arg(long)]
        color: Option<String>,
    },
    /// Follow a calendar on the web by its link
    Follow {
        link: String,
        name: String,
        /// The account it goes in
        #[arg(long)]
        account: Option<String>,
        /// Its color, as Fern
        #[arg(long)]
        color: Option<String>,
    },
    /// List the countries whose public holidays can be added
    Holidays {
        #[arg(long)]
        account: Option<String>,
    },
    /// Add a calendar of public holidays
    AddHolidays {
        country: String,
        /// The language, if the country has several
        language: Option<String>,
        /// The account it goes in
        #[arg(long)]
        account: Option<String>,
        /// Its color, as Fern
        #[arg(long)]
        color: Option<String>,
    },
    /// Change a calendar's name, color or description, or show or hide it
    ChangeCalendar {
        calendar: String,
        #[arg(long)]
        name: Option<String>,
        /// What it is for
        #[arg(long)]
        about: Option<String>,
        /// Its color, as Fern
        #[arg(long)]
        color: Option<String>,
        /// Whether to show it
        #[arg(long)]
        shown: Option<bool>,
    },
    /// Delete a calendar with all its events, or stop following one
    RmCalendar {
        calendar: String,
        /// Don't ask
        #[arg(long)]
        yes: bool,
    },
    /// Send new events of the calendar's account there
    Default { calendar: String },
    /// Show or change how long new events are, and their alerts
    Usual(UsualArguments),
    /// Add the events of a calendar file (.ics)
    Import {
        file: PathBuf,
        /// The calendar they go in
        #[arg(long)]
        calendar: Option<String>,
    },
    /// Save a calendar as a file (.ics)
    Export {
        calendar: String,
        /// The folder on this computer
        #[arg(long, default_value = ".")]
        to: PathBuf,
    },
    /// Serve an AI assistant with MCP on stdin and stdout
    Mcp,
    /// Show Calendar in a browser, for a server or another device
    Web {
        /// Where to listen
        #[arg(long, default_value = "127.0.0.1:8843")]
        address: SocketAddr,
        /// The address browsers use, if something in front adds HTTPS
        #[arg(long)]
        public: Option<String>,
    },
    /// Write the files a package needs
    #[command(hide = true)]
    PackageFiles {
        /// The package's root
        folder: PathBuf,
    },
}

/// Shows answers, for people or for scripts.
struct Out {
    json: bool,
    zone: Tz,
}

impl Out {
    /// `value` for scripts; `words` prints for people.
    fn show(&self, value: &Value, words: impl FnOnce()) {
        if self.json {
            println!("{value:#}");
        } else {
            words();
        }
    }

    fn done(&self, words: &str) {
        self.show(&json!({ "done": true }), || println!("{words}"));
    }

    /// Events of all accounts. An account that failed is not silent, but the
    /// others count.
    fn events(&self, answer: &Together<Shown>) {
        self.show(&described::events(answer, self.zone), || {
            for shown in &answer.found {
                self.event(shown);
            }
        });
        failed(answer);
    }

    /// An event on two lines.
    fn event(&self, shown: &Shown) {
        let event = &shown.entry.event;
        let calendar = format!("{}: {}", shown.account.name, shown.calendar.name);
        println!(
            "{}  {}  [{}]",
            words::when(event, self.zone),
            plain(words::title(event)),
            plain(&calendar)
        );
        println!("    {}", written(shown));
    }

    /// Everything about an event.
    fn whole(&self, shown: &Shown) {
        self.show(&described::whole_event(shown, self.zone), || {
            self.event(shown);
            let event = &shown.entry.event;
            let line = |name: &str, value: &str| {
                if !value.trim().is_empty() {
                    println!("    {name}: {}", plain(value));
                }
            };
            line(
                "Time zone",
                &words::other_zone(event, self.zone).unwrap_or_default(),
            );
            let repeats = event.repeat.as_ref();
            let repeats = repeats.map(|repeat| words::repeats(repeat, event.start));
            line("Repeats", &repeats.unwrap_or_default());
            line("Where", &event.place);
            let organizer = event.organizer.as_ref();
            let organizer = organizer.map(|person| person.email.as_str());
            line("Invited by", organizer.unwrap_or_default());
            for person in &event.people {
                line("With", &words::person(person));
            }
            line("Video call", &event.call().unwrap_or_default());
            let alerts = event.alerts.as_ref();
            let alerts = alerts.map(|alerts| words::alerts(alerts, event.all_day()));
            line("Alerts", alerts.as_deref().unwrap_or("As usual"));
            line(
                "Can't be read",
                shown.entry.unreadable.as_deref().unwrap_or_default(),
            );
            line("Careful", shown.entry.doubt.as_deref().unwrap_or_default());
            for text in event.note.lines() {
                println!("    | {}", plain(text));
            }
        });
    }
}

fn failed<T>(answer: &Together<T>) {
    for (name, problem) in &answer.failed {
        eprintln!("{}: {problem}", plain(name));
    }
}

/// Others may have written the text, so it can't bring commands for the
/// terminal.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

/// Asks on the terminal. Without one the answer is no.
fn agrees(question: &str) -> bool {
    if !std::io::stdin().is_terminal() {
        eprintln!("{question} Say so with --yes.");
        return false;
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok() && matches!(answer.trim(), "y" | "Y" | "yes")
}

/// Asks for the password. It is read from the terminal, never from a pipe or an
/// argument, so that it isn't written into scripts.
fn ask_password(address: &str) -> std::io::Result<Typed> {
    rpassword::prompt_password(format!("Password of {address} (hidden, not saved): ")).map(Typed)
}

/// Runs a command.
pub async fn run(arguments: Arguments) -> Outcome {
    let Some(command) = arguments.command else {
        return Ok(());
    };
    match command {
        Command::Mcp => return Ok(app_mcp::serve(&CalendarTools::default()).await?),
        Command::Web { address, public } => return web(address, public).await,
        Command::PackageFiles { folder } => {
            return Ok(connectivity_calendar::ENTRY.write(&folder)?);
        }
        _ => {}
    }
    let hub = Hub::connect().await?;
    let out = Out {
        json: arguments.json,
        zone: hub.settings().zone(),
    };
    match command {
        command @ (Command::New { .. }
        | Command::Change { .. }
        | Command::Answer { .. }
        | Command::Cp { .. }
        | Command::Mv { .. }
        | Command::Rm { .. }) => change(&hub, &out, command).await,
        command @ (Command::Accounts
        | Command::Calendars
        | Command::Agenda { .. }
        | Command::Show { .. }
        | Command::Search { .. }
        | Command::Invitations
        | Command::Holidays { .. }) => show(&hub, &out, command).await,
        command @ (Command::Default { .. }
        | Command::Usual(_)
        | Command::Import { .. }
        | Command::Export { .. }) => within(&hub, &out, command).await,
        command => calendars(&hub, &out, command).await,
    }
}

async fn web(address: SocketAddr, public: Option<String>) -> Outcome {
    let options = Options {
        address,
        public,
        key_file: connectivity_calendar::files::data_folder().join("web-key"),
    };
    let program = connectivity_calendar::ui::program(Backend::default());
    let web = Web::bind(program, &options, Router::new()).await?;
    println!(
        "Open this link. Whoever has it can use your calendars:\n\n{}",
        web.link()
    );
    Ok(web.run().await?)
}

async fn show(hub: &Hub, out: &Out, command: Command) -> Outcome {
    let today = chrono::Utc::now().with_timezone(&out.zone).date_naive();
    match command {
        Command::Accounts => {
            let listed = hub.accounts().await?;
            let values: Vec<Value> = listed.iter().map(described::account).collect();
            out.show(&Value::Array(values), || {
                for account in &listed {
                    println!("{}  {}", account.name, account.email);
                }
            });
        }
        Command::Calendars => {
            let answer = hub.calendars(None).await?;
            out.show(&described::calendars(&answer), || {
                for (account, calendar) in &answer.found {
                    let default = if calendar.is_default {
                        "  (default)"
                    } else {
                        ""
                    };
                    let hidden = if calendar.shown { "" } else { "  (hidden)" };
                    let name = plain(&format!("{}: {}", account.name, calendar.name));
                    println!("{name}{default}{hidden}  {}", plain(&words::kind(calendar)));
                    println!("    {}", written_calendar(&account.id, &calendar.id));
                }
            });
            failed(&answer);
        }
        Command::Agenda {
            first,
            days,
            account,
        } => {
            let first = first.unwrap_or(today);
            let last = first + Duration::days(i64::from(days) - 1);
            let account = match account {
                Some(account) => Some(hub.find_account(&account).await?.id),
                None => None,
            };
            let found = hub.events(first, last, out.zone, account.as_ref()).await?;
            out.events(&found);
        }
        Command::Show { event } => out.whole(&hub.place(&event).await?.shown()),
        Command::Search { words } => {
            out.events(&hub.search(&words.join(" "), today, out.zone).await?);
        }
        Command::Invitations => out.events(&hub.invitations(today, out.zone).await?),
        Command::Holidays { account } => {
            let account = hub.account_or_default(account.as_deref()).await?;
            let listed = hub.service(&account.id).await?.holidays().await?;
            let values = listed
                .iter()
                .map(|one| json!({ "country": one.country, "language": one.language }));
            out.show(&values.collect(), || {
                for one in &listed {
                    println!("{}  {}", one.country, one.language);
                }
            });
        }
        _ => {}
    }
    Ok(())
}

async fn change(hub: &Hub, out: &Out, command: Command) -> Outcome {
    match command {
        Command::New { calendar, fields } => {
            out.whole(&hub.add_event(calendar.as_deref(), &fields).await?);
        }
        Command::Change {
            event,
            scope,
            fields,
        } => {
            let scope = scope.map(Scope::from);
            out.whole(&hub.change_event(&event, &fields, scope).await?);
        }
        Command::Answer { event, answer } => {
            out.whole(&hub.answer_event(&event, answer.into()).await?);
        }
        Command::Cp { event, calendar } => {
            let place = hub.place(&event).await?;
            let (account, calendar) = hub.find_calendar(Some(&calendar)).await?;
            let sent = hub.copy(&place, &account.id, &calendar.id).await?;
            if sent.without_people {
                eprintln!("The people of the event are not in the copy.");
            }
            out.done("Copied");
        }
        Command::Mv { event, calendar } => {
            let place = hub.place(&event).await?;
            let (account, calendar) = hub.find_calendar(Some(&calendar)).await?;
            hub.move_to(&place, &account.id, &calendar.id).await?;
            out.done("Moved");
        }
        Command::Rm { event, scope, yes } => {
            let question = "Delete the event for good, and tell its people if it has any?";
            if yes || agrees(question) {
                hub.delete_event(&event, scope.map(Scope::from)).await?;
                out.done("Deleted");
            } else {
                return Err("Nothing was deleted.".into());
            }
        }
        _ => {}
    }
    Ok(())
}

async fn calendars(hub: &Hub, out: &Out, command: Command) -> Outcome {
    match command {
        Command::NewCalendar {
            name,
            account,
            about,
            color,
        } => {
            let (account, color) = (account.as_deref(), color.as_deref());
            let made = hub
                .add_calendar(account, &name, &about, color, None)
                .await?;
            out.show(&json!({ "id": made }), || println!("{made}"));
        }
        Command::Follow {
            link,
            name,
            account,
            color,
        } => {
            let (account, color) = (account.as_deref(), color.as_deref());
            let made = hub.add_calendar(account, &name, "", color, Some(&link));
            let made = made.await?;
            out.show(&json!({ "id": made }), || println!("{made}"));
        }
        Command::AddHolidays {
            country,
            language,
            account,
            color,
        } => {
            let (language, color) = (language.as_deref(), color.as_deref());
            hub.add_holidays(account.as_deref(), &country, language, color)
                .await?;
            out.done("Added");
        }
        Command::ChangeCalendar {
            calendar,
            name,
            about,
            color,
            shown,
        } => {
            let change = CalendarChange {
                name,
                about,
                color,
                shown,
            };
            hub.edit_calendar(&calendar, change).await?;
            out.done("Changed");
        }
        Command::RmCalendar { calendar, yes } => {
            let (account, calendar) = hub.find_calendar(Some(&calendar)).await?;
            let name = plain(&format!("{}: {}", account.name, calendar.name));
            if yes || agrees(&format!("Delete {name} with all its events for good?")) {
                let service = hub.service(&account.id).await?;
                let password = if service.needs_password(&calendar.id).await? {
                    Some(ask_password(&account.email)?)
                } else {
                    None
                };
                service.delete_calendar(&calendar.id, password).await?;
                out.done("Deleted");
            } else {
                return Err("Nothing was deleted.".into());
            }
        }
        _ => {}
    }
    Ok(())
}

/// What is about a calendar that is there.
async fn within(hub: &Hub, out: &Out, command: Command) -> Outcome {
    match command {
        Command::Default { calendar } => {
            let (account, calendar) = hub.find_calendar(Some(&calendar)).await?;
            let service = hub.service(&account.id).await?;
            service.set_default(&calendar.id).await?;
            out.done("Changed");
        }
        Command::Usual(asked) => {
            let (account, calendar) = hub.find_calendar(Some(&asked.calendar)).await?;
            let service = hub.service(&account.id).await?;
            let read = |alerts: Option<Vec<String>>| {
                let read = alerts.map(|alerts| read_alerts(&alerts));
                read.transpose()
                    .map(|read| read.map(Option::unwrap_or_default))
            };
            let change = connectivity_calendar::UsualChange {
                minutes: asked.minutes,
                alerts: read(asked.alerts)?,
                day_alerts: read(asked.day_alerts)?,
            };
            if change != connectivity_calendar::UsualChange::default() {
                service.set_usual(&calendar.id, &change).await?;
            }
            let usual = service.usual(&calendar.id).await?;
            out.show(&described::usual(&usual), || {
                println!("New events are {} minutes long", usual.minutes);
                println!("Alerts: {}", words::alerts(&usual.alerts, false));
                println!(
                    "Alerts of whole days: {}",
                    words::alerts(&usual.day_alerts, true)
                );
            });
        }
        Command::Import { file, calendar } => {
            let imported = hub.import_file(calendar.as_deref(), &file).await?;
            out.show(&described::imported(&imported), || {
                println!("{}", words::imported(&imported));
                for (title, why) in &imported.left_out {
                    println!("    {}: {}", plain(title), plain(why));
                }
            });
        }
        Command::Export { calendar, to } => {
            let (path, unreadable) = hub.export_file(&calendar, &to).await?;
            let value = json!({ "saved_as": path, "unreadable": unreadable });
            out.show(&value, || {
                println!(
                    "{}",
                    words::exported(&path.display().to_string(), unreadable)
                );
            });
        }
        _ => {}
    }
    Ok(())
}
