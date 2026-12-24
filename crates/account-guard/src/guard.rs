//! The state machine behind the protection of one account.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{Answer, Reason, Sign};

/// How many events an account's history keeps.
pub const HISTORY_KEPT: usize = 100;

/// The longest wait a single answer can ask for. A proxy asking for a year
/// would otherwise lock the account until then.
const LONGEST_WAIT: Duration = Duration::from_hours(24);

/// How soon to ask again when something in flight has to finish first.
const ASK_AGAIN: Duration = Duration::from_millis(250);

/// The limits our apps set for themselves (`docs/apis/rate-limits.md`). They
/// are our own choices, kept in this one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Ordinary calls at once.
    pub calls_at_once: u32,
    /// Ordinary calls per second.
    pub calls_per_second: u32,
    /// File blocks at once.
    pub transfers_at_once: u32,
    /// The first wait when the service does not say how long. It doubles.
    pub first_wait: Duration,
    /// Waits in a row that stop the account.
    pub waits_before_stop: u32,
    /// Unknown refusals in a row that stop the account.
    pub unknown_before_stop: u32,
    /// Server errors in a row before calls rest for [`Limits::server_rest`].
    pub server_errors_before_rest: u32,
    /// That rest.
    pub server_rest: Duration,
}

impl Limits {
    /// The starting values for Proton.
    pub const PROTON: Self = Self {
        calls_at_once: 4,
        calls_per_second: 4,
        transfers_at_once: 6,
        first_wait: Duration::from_secs(10),
        waits_before_stop: 3,
        unknown_before_stop: 3,
        server_errors_before_rest: 10,
        server_rest: Duration::from_mins(1),
    };
}

/// What a call is, for the limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallKind {
    /// An ordinary call.
    Call,
    /// A file block to or from storage.
    Transfer,
    /// The one small read that checks a paused account after the user resumed
    /// it. Only the Accounts app sends it.
    Check,
}

/// Whether the account may be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum State {
    /// Calls go through.
    #[default]
    Active,
    /// The user must sign in again.
    SignIn,
    /// Stopped until the user resumes it.
    Paused {
        /// Why.
        reason: Reason,
        /// Unix time in seconds.
        since: u64,
    },
}

/// Something worth telling the user, kept in the history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Unix time in seconds.
    pub time: u64,
    /// What happened.
    pub kind: EventKind,
    /// Why, if there is a reason.
    #[serde(default)]
    pub reason: Option<Reason>,
    /// The kind of call that got the answer.
    #[serde(default)]
    pub call: Option<String>,
    /// HTTP status of the answer.
    #[serde(default)]
    pub status: Option<u16>,
    /// The service's code.
    #[serde(default)]
    pub code: Option<i64>,
}

/// The kinds of [`Event`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// Calls wait for a while and go on by themselves.
    Waiting,
    /// The account stopped.
    Paused,
    /// The user must sign in again.
    SignIn,
    /// The user resumed the account and the check went through.
    Resumed,
    /// The user signed in again.
    SignedIn,
}

/// Why a call may not be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The account is paused.
    Paused(Reason),
    /// The user must sign in again.
    SignIn,
    /// The service asked for a long wait: this many seconds are left.
    Waiting(u64),
    /// The app may not use this account, or the account is gone.
    NotAllowed,
    /// The Accounts app does not answer.
    Unreachable,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paused(reason) => {
                write!(f, "The account is paused. {}", reason.text("The service"))
            }
            Self::SignIn => write!(f, "Sign in again in Accounts."),
            Self::Waiting(seconds) => {
                write!(f, "The service asked for a break of {seconds} seconds.")
            }
            Self::NotAllowed => write!(f, "This app may not use the account."),
            Self::Unreachable => write!(f, "The Accounts app does not answer."),
        }
    }
}

impl std::error::Error for Refusal {}

/// The answer to "may I send this now?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Yes. Give the ticket back with [`Guard::finish`].
    Go(Ticket),
    /// Ask again after this long, or when another call finishes.
    Later {
        /// How long.
        after: Duration,
        /// Whether the service asked for it, rather than our own limits.
        asked: bool,
    },
    /// No.
    No(Refusal),
}

/// Leave for one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct Ticket {
    kind: CallKind,
    /// Which wait the call began after, so that answers to calls already on
    /// their way count as one wait.
    round: u64,
    /// The one call tried after a wait.
    trial: bool,
}

/// What survives a restart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// Whether the account may be used.
    #[serde(default, flatten)]
    pub state: State,
    /// Unix milliseconds until which calls wait.
    #[serde(default)]
    pub wait_until: u64,
    /// Waits in a row so far.
    #[serde(default)]
    pub waits: u32,
    /// What happened, oldest first.
    #[serde(default)]
    pub history: VecDeque<Event>,
}

/// The protection of one account. Times are Unix milliseconds.
#[derive(Clone, Debug)]
pub struct Guard {
    limits: Limits,
    saved: Saved,
    /// Counts the waits, for [`Ticket::round`].
    round: u64,
    trial_running: bool,
    /// The user resumed the account, and only a check may be sent.
    checking: bool,
    calls: u32,
    transfers: u32,
    unknown: u32,
    server_errors: u32,
    /// Leave to send calls, in thousandths of a call, and when it was counted.
    budget: u64,
    counted_at: u64,
}

impl Guard {
    /// A guard that goes on from what was saved.
    #[must_use]
    pub fn new(limits: Limits, saved: Saved) -> Self {
        Self {
            budget: u64::from(limits.calls_per_second) * 1000,
            limits,
            saved,
            round: 0,
            trial_running: false,
            checking: false,
            calls: 0,
            transfers: 0,
            unknown: 0,
            server_errors: 0,
            counted_at: 0,
        }
    }

    /// What must be kept over a restart. Save it whenever [`Guard::finish`] or
    /// another change returns an event.
    #[must_use]
    pub fn saved(&self) -> &Saved {
        &self.saved
    }

    /// Whether the account may be used.
    #[must_use]
    pub fn state(&self) -> State {
        self.saved.state
    }

    /// Seconds left of the wait the service asked for, if any.
    #[must_use]
    pub fn waiting(&self, now: u64) -> Option<u64> {
        let left = self.saved.wait_until.saturating_sub(now);
        (left > 0).then(|| left.div_ceil(1000))
    }

    /// Whether a call may be sent now.
    pub fn ask(&mut self, kind: CallKind, now: u64) -> Decision {
        if kind == CallKind::Check {
            return if self.checking && !self.trial_running {
                self.go(kind, true)
            } else {
                Decision::No(self.refusal())
            };
        }
        if self.checking || self.saved.state != State::Active {
            return Decision::No(self.refusal());
        }
        let left = self.saved.wait_until.saturating_sub(now);
        if left > 0 {
            return Decision::Later {
                after: Duration::from_millis(left),
                asked: true,
            };
        }
        // After a wait, one call is tried alone.
        let trial = self.saved.waits > 0;
        if trial && self.trial_running {
            return Decision::Later {
                after: ASK_AGAIN,
                asked: false,
            };
        }
        let full = match kind {
            CallKind::Transfer => self.transfers >= self.limits.transfers_at_once,
            _ => self.calls >= self.limits.calls_at_once,
        };
        if full {
            return Decision::Later {
                after: ASK_AGAIN,
                asked: false,
            };
        }
        if kind == CallKind::Call
            && let Some(after) = self.spend(now)
        {
            return Decision::Later {
                after,
                asked: false,
            };
        }
        self.go(kind, trial)
    }

    fn go(&mut self, kind: CallKind, trial: bool) -> Decision {
        match kind {
            CallKind::Transfer => self.transfers += 1,
            CallKind::Call | CallKind::Check => self.calls += 1,
        }
        self.trial_running |= trial;
        Decision::Go(Ticket {
            kind,
            round: self.round,
            trial,
        })
    }

    /// Takes one call from the budget per second, or says how long until there
    /// is one.
    fn spend(&mut self, now: u64) -> Option<Duration> {
        let rate = u64::from(self.limits.calls_per_second);
        let most = rate * 1000;
        let earned = now.saturating_sub(self.counted_at).saturating_mul(rate);
        self.budget = self.budget.saturating_add(earned).min(most);
        self.counted_at = now;
        if self.budget < 1000 {
            return Some(Duration::from_millis(
                (1000 - self.budget).div_ceil(rate).max(1),
            ));
        }
        self.budget -= 1000;
        None
    }

    fn refusal(&self) -> Refusal {
        match self.saved.state {
            State::SignIn => Refusal::SignIn,
            State::Paused { reason, .. } => Refusal::Paused(reason),
            State::Active => Refusal::NotAllowed,
        }
    }

    /// Learns from the answer to a call. `extra` is a random addition to waits.
    /// Returns the event if the account's state changed.
    pub fn finish(
        &mut self,
        ticket: Ticket,
        call: &str,
        answer: &Answer,
        extra: Duration,
        now: u64,
    ) -> Option<Event> {
        match ticket.kind {
            CallKind::Transfer => self.transfers = self.transfers.saturating_sub(1),
            CallKind::Call | CallKind::Check => self.calls = self.calls.saturating_sub(1),
        }
        if ticket.trial {
            self.trial_running = false;
        }
        if ticket.kind == CallKind::Check {
            return self.finish_check(call, answer, now);
        }
        let note = Note { call, answer, now };
        match answer.sign {
            Sign::Fine => {
                self.unknown = 0;
                self.server_errors = 0;
                self.trial_went_through(ticket);
                None
            }
            Sign::Ordinary => {
                self.trial_went_through(ticket);
                None
            }
            Sign::NoAnswer => None,
            Sign::ServerError => {
                self.server_errors += 1;
                if self.server_errors < self.limits.server_errors_before_rest {
                    return None;
                }
                self.server_errors = 0;
                self.wait_at_least(now, self.limits.server_rest + extra);
                Some(self.note(EventKind::Waiting, Reason::ServerErrors, &note))
            }
            Sign::Wait(seconds) => self.wait(ticket, seconds, extra, &note),
            Sign::Unknown => {
                self.unknown += 1;
                (self.unknown >= self.limits.unknown_before_stop)
                    .then(|| self.stop(Reason::UnknownRefusals, &note))
                    .flatten()
            }
            Sign::SignInAgain => {
                if self.saved.state != State::Active {
                    return None;
                }
                self.saved.state = State::SignIn;
                Some(self.note(EventKind::SignIn, Reason::SignedOut, &note))
            }
            Sign::Stop(reason) | Sign::StopService(reason) => self.stop(reason, &note),
        }
    }

    fn trial_went_through(&mut self, ticket: Ticket) {
        if ticket.trial && ticket.round == self.round {
            self.saved.waits = 0;
        }
    }

    fn wait(
        &mut self,
        ticket: Ticket,
        seconds: Option<u64>,
        extra: Duration,
        note: &Note<'_>,
    ) -> Option<Event> {
        let first_of_round = ticket.round == self.round;
        if first_of_round {
            self.round += 1;
            self.saved.waits += 1;
        }
        let wait = seconds.filter(|s| *s > 0).map_or_else(
            || {
                let doublings = self.saved.waits.saturating_sub(1).min(10);
                self.limits.first_wait * 2u32.pow(doublings)
            },
            Duration::from_secs,
        );
        self.wait_at_least(note.now, wait.min(LONGEST_WAIT) + extra);
        if self.saved.waits >= self.limits.waits_before_stop {
            return self.stop(Reason::KeptAskingToWait, note);
        }
        first_of_round.then(|| self.note(EventKind::Waiting, Reason::TooManyCalls, note))
    }

    fn wait_at_least(&mut self, now: u64, wait: Duration) {
        let until = now + u64::try_from(wait.as_millis()).unwrap_or(u64::MAX / 2);
        self.saved.wait_until = self.saved.wait_until.max(until);
    }

    fn stop(&mut self, reason: Reason, note: &Note<'_>) -> Option<Event> {
        if matches!(self.saved.state, State::Paused { .. }) {
            return None;
        }
        self.saved.state = State::Paused {
            reason,
            since: note.now / 1000,
        };
        Some(self.note(EventKind::Paused, reason, note))
    }

    /// Stops the account without an answer to one of its own calls: the user
    /// asked, or another account at the service was blocked.
    pub fn pause(&mut self, reason: Reason, now: u64) -> Option<Event> {
        self.checking = false;
        let answer = Answer::new(Sign::NoAnswer);
        self.stop(
            reason,
            &Note {
                call: "",
                answer: &answer,
                now,
            },
        )
    }

    /// The user wants to use a paused account again. Only a
    /// [`CallKind::Check`] goes through until it has succeeded. Returns whether
    /// the account was paused.
    pub fn begin_resume(&mut self) -> bool {
        self.checking = matches!(self.saved.state, State::Paused { .. });
        self.checking
    }

    fn finish_check(&mut self, call: &str, answer: &Answer, now: u64) -> Option<Event> {
        if !std::mem::take(&mut self.checking) {
            return None;
        }
        let note = Note { call, answer, now };
        match answer.sign {
            Sign::Fine => {
                self.saved.state = State::Active;
                self.start_afresh();
                Some(self.record(EventKind::Resumed, None, &note))
            }
            Sign::SignInAgain => {
                self.saved.state = State::SignIn;
                Some(self.note(EventKind::SignIn, Reason::SignedOut, &note))
            }
            // Offline says nothing about the account: it stays as it was.
            Sign::NoAnswer => None,
            _ => {
                let reason = match answer.sign {
                    Sign::Stop(reason) | Sign::StopService(reason) => reason,
                    Sign::Wait(_) => Reason::TooManyCalls,
                    Sign::ServerError => Reason::ServerErrors,
                    _ => Reason::UnknownRefusals,
                };
                self.saved.state = State::Paused {
                    reason,
                    since: now / 1000,
                };
                Some(self.note(EventKind::Paused, reason, &note))
            }
        }
    }

    /// The user signed in again. A paused account stays paused: signing in does
    /// not show that the block is over.
    pub fn signed_in(&mut self, now: u64) -> Option<Event> {
        if self.saved.state != State::SignIn {
            return None;
        }
        self.saved.state = State::Active;
        self.start_afresh();
        let answer = Answer::new(Sign::NoAnswer);
        Some(self.record(
            EventKind::SignedIn,
            None,
            &Note {
                call: "",
                answer: &answer,
                now,
            },
        ))
    }

    fn start_afresh(&mut self) {
        self.saved.waits = 0;
        self.saved.wait_until = 0;
        self.round += 1;
        self.unknown = 0;
        self.server_errors = 0;
    }

    fn note(&mut self, kind: EventKind, reason: Reason, note: &Note<'_>) -> Event {
        self.record(kind, Some(reason), note)
    }

    fn record(&mut self, kind: EventKind, reason: Option<Reason>, note: &Note<'_>) -> Event {
        let event = Event {
            time: note.now / 1000,
            kind,
            reason,
            call: (!note.call.is_empty()).then(|| note.call.to_owned()),
            status: note.answer.status,
            code: note.answer.code,
        };
        self.saved.history.push_back(event.clone());
        while self.saved.history.len() > HISTORY_KEPT {
            self.saved.history.pop_front();
        }
        event
    }
}

/// The answer an event is about.
struct Note<'a> {
    call: &'a str,
    answer: &'a Answer,
    now: u64,
}
