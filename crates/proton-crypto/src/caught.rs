//! rPGP on input from outside (Proton, another account, a damaged file) should
//! fail with an error, but some damage makes it panic instead: pgp 0.21 panics
//! on a version 2 encrypted packet that names an unknown AEAD algorithm
//! (`aead_setup_rfc9580` subtracts below zero). Every entry point that reads
//! such input goes through here, so that's a refusal like any other, not a
//! crashed thread.

use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::CryptoError;

/// What the error says when rPGP panicked.
const PANICKED: &str = "it's malformed (the OpenPGP library failed on it)";

/// Runs `f`; a panic in it is a [`CryptoError::Decrypt`] of `what`.
pub(crate) fn caught<T>(
    what: &'static str,
    f: impl FnOnce() -> Result<T, CryptoError>,
) -> Result<T, CryptoError> {
    caught_or(f, || Err(CryptoError::decrypt(what, PANICKED)))
}

/// Runs `f`; a panic in it gives `otherwise()`.
pub(crate) fn caught_or<T>(f: impl FnOnce() -> T, otherwise: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| otherwise())
}

/// The reason a panic is reported with, for checks that answer without an
/// error.
pub(crate) fn panicked() -> String {
    PANICKED.to_owned()
}
