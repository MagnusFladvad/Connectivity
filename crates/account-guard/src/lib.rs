//! Block protection and rate limits for one account, whatever the service.
//!
//! A [`Guard`] decides whether a call may be sent now, later or not at all, and
//! learns from every answer. It implements `docs/apis/account-protection.md`
//! (when an account waits, asks for a sign-in or stops) and the starting values
//! of `docs/apis/rate-limits.md` ([`Limits`]).
//!
//! The guard does no input or output and never reads the clock: callers pass the
//! time in, so every rule can be tested without waiting. A [`Keeper`] adds the
//! clock and lets calls wait. The Connectivity app holds one
//! guard per account and every app asks it before each call. Service clients
//! only know the [`Gate`] trait, and turn their service's answers into a
//! [`Sign`].

mod gate;
mod guard;
mod keeper;
mod sign;

pub use gate::{Gate, OpenGate, Pass};
pub use guard::{
    CallKind, Decision, Event, EventKind, Guard, HISTORY_KEPT, Limits, Refusal, Saved, State,
    Ticket,
};
pub use keeper::{Keeper, KeptGate, Leave, Listener};
pub use sign::{Answer, Reason, Sign, call_label};
