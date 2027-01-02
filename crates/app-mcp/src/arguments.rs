//! What every app's tools do with their arguments and their answers.

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// The schema of an argument that is text.
#[must_use]
pub fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

/// An argument, if it was given.
///
/// # Errors
///
/// If it isn't what it should be. The message names it.
pub fn optional<T: DeserializeOwned>(arguments: &Value, name: &str) -> Result<Option<T>, String> {
    serde_json::from_value(arguments[name].clone()).map_err(|error| format!("{name}: {error}"))
}

/// An argument that must be given.
///
/// # Errors
///
/// If it isn't there, or isn't what it should be.
pub fn required<T: DeserializeOwned>(arguments: &Value, name: &str) -> Result<T, String> {
    optional(arguments, name)?.ok_or_else(|| format!("{name}: is missing"))
}

/// A full path on this computer: an assistant's folder says nothing about the
/// user's.
///
/// # Errors
///
/// If it isn't there, or is relative.
pub fn full_path(arguments: &Value, name: &str) -> Result<PathBuf, String> {
    let path: PathBuf = required(arguments, name)?;
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("{name}: must be a full path"))
    }
}

/// Cuts the list under `list` to its first `most`, and says so in `note`: a
/// long answer fills an assistant's memory.
#[must_use]
pub fn shortened(mut answer: Value, list: &str, most: usize) -> Value {
    if let Some(items) = answer.get_mut(list).and_then(Value::as_array_mut)
        && items.len() > most
    {
        let all = items.len();
        items.truncate(most);
        answer["note"] = json!(format!("These are the first {most} of {all} {list}."));
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_read_and_refused_by_name() {
        let given = json!({ "n": 2, "path": "a/b" });
        assert_eq!(optional::<u8>(&given, "n"), Ok(Some(2)));
        assert_eq!(optional::<u8>(&given, "other"), Ok(None));
        assert_eq!(
            required::<u8>(&given, "other").expect_err("refused"),
            "other: is missing"
        );
        assert!(
            required::<String>(&given, "n")
                .expect_err("refused")
                .starts_with("n: ")
        );
        assert_eq!(
            full_path(&given, "path").expect_err("refused"),
            "path: must be a full path"
        );
    }

    #[test]
    fn only_long_lists_are_cut() {
        let answer = json!({ "items": [1, 2, 3] });
        assert_eq!(shortened(answer.clone(), "items", 3), answer);
        let cut = shortened(answer, "items", 2);
        assert_eq!(cut["items"], json!([1, 2]));
        assert_eq!(cut["note"], "These are the first 2 of 3 items.");
    }
}
