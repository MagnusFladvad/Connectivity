//! Whether our own sign-in, which names itself as a Drive app, may also read
//! the calendar and the mail. Reads only, and prints the names of the fields,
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
        Err(ApiError::Api { status, code, .. }) => Err(format!(
            "{label}: refused with status {status}, code {code}"
        )),
        Err(ApiError::Http { status }) => Err(format!("{label}: status {status}")),
        // The other errors may say more than belongs in a log.
        Err(_) => Err(format!("{label}: no usable answer")),
    }
}

/// The calendar's reads. Stops at the first refusal.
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
    for (label, path) in [
        ("bootstrap", format!("calendar/v2/{id}/bootstrap")),
        (
            "events",
            format!(
                "calendar/v1/{id}/events?Start=1767225600&End=1830297600&Timezone=UTC\
                 &Type=0&Page=0&PageSize=1&MetaDataOnly=0"
            ),
        ),
        (
            "modelevents/latest",
            format!("calendar/v1/{id}/modelevents/latest"),
        ),
    ] {
        read(api, label, &path).await?;
    }
    Ok(())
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

/// At most two calls are refused, one in each group, so that the account isn't
/// stopped: that takes three in a row.
#[tokio::test]
#[ignore = "calls the real Proton, see docs/testing.md"]
async fn our_sign_in_reads_calendar_and_mail() {
    // An installed Accounts app may not know the newer apps yet.
    let account = TestAccount::find(App::Drive).await;
    let (api, _) = account.proton().await;
    let (calendar, mail) = (calendar(&api).await, mail(&api).await);
    for refused in [&calendar, &mail]
        .into_iter()
        .filter_map(|r| r.as_ref().err())
    {
        println!("ANSWER {refused}");
    }
    assert!(calendar.is_ok() && mail.is_ok(), "something was refused");
}
