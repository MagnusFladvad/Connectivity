//! An in-process fake of the Proton API, for our tests.
//!
//! It implements every call in `docs/apis/proton.md` against an in-memory account and
//! drive, and checks what clients send: required fields and their types (from
//! Proton's `OpenAPI` schema), the `x-pm-appversion` format, session headers,
//! block verification tokens, `OriginalHash` on renames and moves, and
//! name collisions. It speaks raw JSON, independent of `proton-api`'s types, so a
//! wrong field name in the client fails here as it would against Proton.
//!
//! Cryptography is opaque to it, like to the real server: keys, names and
//! signatures are stored and returned as given.

// Test-support code: clones into struct fields and owned arguments keep the
// handlers short; their cost doesn't matter here.
#![allow(clippy::assigning_clones, clippy::needless_pass_by_value)]

mod fake;
mod faults;
mod multipart;
mod request;
mod routes_account;
mod routes_drive;
mod routes_sharing;
mod routes_upload;
mod state;

pub use fake::FakeProton;
pub use faults::Fault;
pub use request::Recorded;
pub use state::{Account, LinkSeed, ReceivedSeed, RootSeed};
