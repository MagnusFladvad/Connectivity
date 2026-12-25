//! Proton's clock, for dating keys and signatures.
//!
//! Proton refuses a key that is dated after its own time, even by a second,
//! because such a key isn't valid yet. A computer's clock is easily a little
//! ahead, so new keys and signatures get the time of Proton's latest answer,
//! which is always past. Proton's web client does the same (`serverTime.ts` in
//! `@protontech/crypto`).

use std::sync::atomic::{AtomicU64, Ordering};

use chrono::DateTime;
use proton_rpgp::{CheckUnixTime, Encryptor, KeyGenerator, Profile, Signer, UnixTime};

/// The latest time Proton told (Unix seconds); 0 before its first answer.
static LATEST: AtomicU64 = AtomicU64::new(0);

/// Takes the time from the `Date` of an answer from Proton. An earlier time
/// than the latest changes nothing, so that dates never go back: a signature
/// can't be older than its key. Anything that isn't a date is ignored.
pub fn proton_said(date: &str) {
    if let Ok(date) = DateTime::parse_from_rfc2822(date)
        && let Ok(seconds) = u64::try_from(date.timestamp())
    {
        LATEST.fetch_max(seconds, Ordering::Relaxed);
    }
}

/// The time to date things with: Proton's, or this computer's before Proton's
/// first answer.
fn now() -> UnixTime {
    match LATEST.load(Ordering::Relaxed) {
        0 => UnixTime::now_unchecked(),
        seconds => UnixTime::new(seconds),
    }
}

/// An encryptor on Proton's time.
pub(crate) fn encryptor<'a>(profile: Profile) -> Encryptor<'a> {
    Encryptor::new(profile).at_date(CheckUnixTime::enable(now()))
}

/// A signer on Proton's time.
pub(crate) fn signer<'a>(profile: Profile) -> Signer<'a> {
    Signer::new(profile).at_date(CheckUnixTime::enable(now()))
}

/// A key generator on Proton's time.
pub(crate) fn key_generator(profile: Profile) -> KeyGenerator {
    KeyGenerator::new(profile).at_date(now())
}
