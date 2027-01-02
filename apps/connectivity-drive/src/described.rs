//! What Drive knows as JSON, for scripts and assistants alike.

use accounts_client::AccountInfo;
use app_ui::words;
use chrono::{DateTime, SecondsFormat};
use serde_json::{Value, json};

use crate::{
    Access, Each, Hub, Invitation, Item, Kind, Person, PublicLink, Role, SavedLink, Sharing,
    Together, Version, written,
};

fn time(unix: i64) -> Option<String> {
    let time = DateTime::from_timestamp(unix, 0)?;
    Some(time.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// A role's word.
#[must_use]
pub fn role(role: Role) -> &'static str {
    match role {
        Role::View => "view",
        Role::Edit => "edit",
        Role::Manage => "manage",
    }
}

/// When each version was made. Those of the same minute are told apart by the
/// second, and if need be by a number.
#[must_use]
pub fn version_times(versions: &[Version]) -> Vec<String> {
    let of = |name: fn(&Version) -> String| -> Vec<String> { versions.iter().map(name).collect() };
    let minutes = of(|version| words::time(version.uploaded));
    let seconds = of(|version| words::time_with_seconds(version.uploaded));
    let is_twice =
        |all: &[String], one: &String| all.iter().filter(|other| *other == one).count() > 1;
    (0..versions.len())
        .map(|at| {
            if !is_twice(&minutes, &minutes[at]) {
                minutes[at].clone()
            } else if !is_twice(&seconds, &seconds[at]) {
                seconds[at].clone()
            } else {
                format!("{} ({})", seconds[at], versions.len() - at)
            }
        })
        .collect()
}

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

/// An item.
#[must_use]
pub fn item(account: &AccountInfo, item: &Item) -> Value {
    json!({
        "id": written(&account.id, &item.id),
        "account": account.name,
        "name": item.name,
        "kind": match item.kind {
            Kind::Folder => "folder",
            Kind::File => "file",
            Kind::Document => "document",
            Kind::Spreadsheet => "spreadsheet",
        },
        "size": item.size,
        "changed": time(item.changed),
        "touched": time(item.touched),
        "created": time(item.created),
        "deleted": item.deleted.and_then(time),
        "shared": item.shared,
        "media_type": item.media_type,
        "sha1": item.checksum,
        "author_verified": item.verified,
    })
}

/// Items of one account.
#[must_use]
pub fn items(of: &AccountInfo, listed: &[Item]) -> Value {
    let listed: Vec<Value> = listed.iter().map(|one| item(of, one)).collect();
    json!({ "items": listed })
}

/// Items of several accounts, and the accounts that failed.
#[must_use]
pub fn together(answer: &Together<(AccountInfo, Item)>) -> Value {
    let listed: Vec<Value> = answer.found.iter().map(|(of, one)| item(of, one)).collect();
    json!({ "items": listed, "failed_accounts": failed(answer) })
}

fn failed<T>(answer: &Together<T>) -> Vec<Value> {
    let failed = answer.failed.iter();
    failed
        .map(|(of, problem)| json!({ "account": of, "problem": problem.to_string() }))
        .collect()
}

/// What happened to each item.
#[must_use]
pub fn each(of: &AccountInfo, results: &Each) -> Value {
    let results: Vec<Value> = results
        .iter()
        .map(|(id, result)| {
            json!({
                "id": written(&of.id, id),
                "done": result.is_ok(),
                "problem": result.as_ref().err().map(ToString::to_string),
            })
        })
        .collect();
    json!({ "results": results })
}

/// A file's version.
#[must_use]
pub fn version(version: &Version) -> Value {
    json!({
        "version": version.id,
        "current": version.current,
        "uploaded": time(version.uploaded),
        "size": version.size,
    })
}

/// How far someone's access has come, in a few words.
#[must_use]
pub fn access(access: Access) -> &'static str {
    match access {
        Access::Has => "has access",
        Access::Invited => "invited",
        Access::NeedsAccount => "invited, has no account yet",
        Access::CanBeLetIn => "made an account, can be let in",
    }
}

fn person(person: &Person) -> Value {
    json!({
        "email": person.email,
        "role": role(person.role),
        "state": access(person.access),
    })
}

/// A public link.
#[must_use]
pub fn link(link: &PublicLink) -> Value {
    json!({
        "url": link.url,
        "role": role(link.role),
        "password": link.password,
        "ends": link.ends.and_then(time),
        "opened": link.opened,
    })
}

/// Who can open an item.
#[must_use]
pub fn sharing(sharing: &Sharing) -> Value {
    let people: Vec<Value> = sharing.people.iter().map(person).collect();
    json!({ "people": people, "link": sharing.link.as_ref().map(link) })
}

/// Invitations to several accounts.
#[must_use]
pub fn invitations(answer: &Together<(AccountInfo, Invitation)>) -> Value {
    let listed: Vec<Value> = answer
        .found
        .iter()
        .map(|(of, one)| {
            json!({
                "account": of.name,
                "invitation": one.id,
                "name": one.name,
                "kind": if one.is_folder { "folder" } else { "file" },
                "from": one.from,
                "sender_verified": one.verified,
                "role": role(one.role),
                "sent": time(one.sent),
            })
        })
        .collect();
    json!({ "invitations": listed, "failed_accounts": failed(answer) })
}

/// A link of someone else.
#[must_use]
pub fn saved_link(link: &SavedLink) -> Value {
    json!({
        "saved_link": link.id,
        "name": link.name,
        "kind": if link.is_folder { "folder" } else { "file" },
        "url": link.url,
        "password": link.password,
    })
}

/// How full each account is.
pub async fn storage(hub: &Hub) -> Result<Vec<(AccountInfo, Value)>, crate::Problem> {
    let mut all = Vec::new();
    for account in hub.accounts().await? {
        let asked = async { hub.files(&account.id).await?.storage().await };
        let answer = match asked.await {
            Ok(storage) => json!({
                "account": account.name,
                "drive_bytes": storage.files,
                "used_bytes": storage.used,
                "all_bytes": storage.total,
            }),
            Err(problem) => json!({ "account": account.name, "problem": problem.to_string() }),
        };
        all.push((account, answer));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_versions_have_the_same_time() {
        let versions =
            [1_760_000_102, 1_760_000_101, 1_760_000_101, 1_760_000_000].map(|uploaded| Version {
                id: String::new(),
                current: false,
                uploaded,
                size: None,
            });
        let minute = words::time(1_760_000_102);
        let second = words::time_with_seconds(1_760_000_101);
        let times = version_times(&versions);
        assert_eq!(times[0], words::time_with_seconds(1_760_000_102));
        assert_eq!(times[1], format!("{second} (3)"));
        assert_eq!(times[2], format!("{second} (2)"));
        assert_eq!(times[3], words::time(1_760_000_000));
        assert_ne!(times[3], minute);
    }
}
