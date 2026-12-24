//! Test helpers: a fake Proton whose account and drive use real keys, built the
//! way Proton creates them, so tests exercise the real crypto end to end.

mod fake_account;

pub use fake_account::{
    ADDRESS_ID, EMAIL, PASSWORD, SALT, add_computer, approve_sign_in, client, signed_in, start,
};
