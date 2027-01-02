//! What every app says as JSON, for its assistant: the rest is each app's own.

use accounts_client::AccountInfo;
use serde_json::{Value, json};

use crate::hub::Together;

/// An account.
#[must_use]
pub fn account(account: &AccountInfo) -> Value {
    json!({
        "id": account.id,
        "name": account.name,
        "address": account.email,
        "service": account.service.name(),
        "usable": account.state == account_guard::State::Active,
        "in_combined_views": account.in_combined,
    })
}

/// The accounts that couldn't answer, by name, and why.
#[must_use]
pub fn failed<T, P: std::fmt::Display>(answer: &Together<T, P>) -> Value {
    let failed = answer.failed.iter();
    failed
        .map(|(name, problem)| json!({ "name": name, "problem": problem.to_string() }))
        .collect()
}
