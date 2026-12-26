//! Whether the sessions that Accounts gives to Calendar and Mail may read what
//! those apps need. Reads only, and prints the names of the fields,
//! never what is in them.

use std::collections::BTreeSet;

use accounts_client::App;
use proton_api::{ApiClient, ApiError};
use proton_testkit::TestAccount;
use serde_json::Value;

/// The names of the fields, one level into objects and lists.
fn names(answer: &Value) -> String {
    let Value::Object(fields) = answer else {
        return "(no fields)".to_owned();
    };
    let described = fields.iter().map(|(name, value)| {
        let inside: BTreeSet<&str> = match value {
            Value::Object(inner) => inner.keys().map(String::as_str).collect(),
            Value::Array(items) => items
                .iter()
                .filter_map(Value::as_object)
                .flat_map(|item| item.keys().map(String::as_str))
                .collect(),
            _ => return name.clone(),
        };
        // An object with IDs as names would show them.
        if inside.iter().any(|name| name.len() > 40) {
            return format!("{name} {{…}}");
        }
        let inside: Vec<&str> = inside.into_iter().collect();
        format!("{name} {{{}}}", inside.join(", "))
    });
    described.collect::<Vec<_>>().join(", ")
}

/// Reads one address, and says how it went. `label` stands for the address,
/// which may hold an ID.
async fn read(api: &ApiClient, label: &str, path: &str) -> Result<Value, String> {
    match api.read_raw(path).await {
        Ok(answer) => {
            println!("ANSWER {label}: ok, {}", names(&answer));
            Ok(answer)
        }
        Err(ApiError::Api {
            status,
            code,
            message,
            ..
        }) => Err(format!(
            "{label}: refused with status {status}, code {code}: {message}"
        )),
        Err(ApiError::Http { status }) => Err(format!("{label}: status {status}")),
        // The other errors may say more than belongs in a log.
        Err(_) => Err(format!("{label}: no usable answer")),
    }
}

/// The calendar's reads. Stops at the second refusal, because the account is
/// stopped at the third in a row.
async fn calendar(api: &ApiClient) -> Result<(), String> {
    let listed = read(api, "calendar/v1", "calendar/v1?OrderBy=0&ReturnFlags=1").await?;
    read(
        api,
        "calendar/v1/user-settings",
        "calendar/v1/user-settings",
    )
    .await?;
    read(api, "calendar/v1/directory", "calendar/v1/directory?Type=2").await?;
    let Some(id) = listed["Calendars"][0]["ID"].as_str() else {
        println!("NOT TESTED one calendar: the account has none");
        return Ok(());
    };
    let mut refused = Vec::new();
    for (label, path) in [
        ("bootstrap", format!("calendar/v2/{id}/bootstrap")),
        (
            "events",
            format!(
                "calendar/v1/{id}/events?Start=1767225600&End=1769904000&Timezone=UTC\
                 &Type=0&Page=0&PageSize=100&MetaDataOnly=0"
            ),
        ),
        (
            "every event",
            format!("calendar/v1/{id}/events?Page=0&PageSize=100"),
        ),
        (
            "modelevents/latest",
            format!("calendar/v1/{id}/modelevents/latest"),
        ),
    ] {
        if let Err(why) = read(api, label, &path).await {
            println!("ANSWER {why}");
            refused.push(why);
        }
        if refused.len() > 1 {
            break;
        }
    }
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused.join("; "))
    }
}

/// The mail's reads. Stops at the first refusal.
async fn mail(api: &ApiClient) -> Result<(), String> {
    for (label, path) in [
        ("mail/v4/settings", "mail/v4/settings"),
        ("mail/v4/messages/count", "mail/v4/messages/count"),
        (
            "mail/v4/messages",
            "mail/v4/messages?Page=0&PageSize=1&Limit=1&LabelID=5&Sort=Time&Desc=1",
        ),
        (
            "contacts/v4/contacts/emails",
            "contacts/v4/contacts/emails?Page=0&PageSize=1",
        ),
        ("core/v4/labels", "core/v4/labels?Type=1"),
        ("core/v4/events/latest", "core/v4/events/latest"),
    ] {
        read(api, label, path).await?;
    }
    Ok(())
}

/// The session that Accounts gives to this app.
async fn session(app: App) -> std::sync::Arc<ApiClient> {
    TestAccount::find(app).await.proton().await.0
}

#[tokio::test]
#[ignore = "calls the real Proton, see docs/testing.md"]
async fn calendar_may_read_calendars() {
    let answer = calendar(&*session(App::Calendar).await).await;
    assert_eq!(answer, Ok(()));
}

#[tokio::test]
#[ignore = "calls the real Proton, see docs/testing.md"]
async fn mail_may_read_mails() {
    let answer = mail(&*session(App::Mail).await).await;
    assert_eq!(answer, Ok(()));
}
