//! OneDrive of a personal account.

use crate::caller::{login, target, Caller};

const PAGE: &str = "https://onedrive.live.com";

pub fn read() {
    let cookies = match login("live.com") {
        Ok(cookies) => cookies,
        Err(error) => return println!("Brave: {error}"),
    };
    println!("Brave: {} cookies for live.com", cookies.len());
    if cookies.is_empty() {
        return println!("No sign-in found, so nothing was called.");
    }
    let mut c = Caller::new(cookies, "live.com", PAGE);

    // The start page leads to the account's own address, which holds its ID.
    let mut next = format!("{PAGE}/");
    let mut id = None;
    for step in 1..=5 {
        let request = c.get(&next);
        let Some(answer) = c.send(&format!("start page, step {step}"), request) else {
            return;
        };
        let to = target(&answer);
        id = to.as_ref().and_then(|to| account(to.as_str()));
        match to {
            _ if id.is_some() => break,
            // Only OneDrive itself. A sign-in page means that there is no login.
            Some(to) if to.host_str() == Some("onedrive.live.com") => next = to.into(),
            Some(_) => return println!("No login for OneDrive."),
            None => {
                id = answer.text().ok().and_then(|page| account(&page));
                break;
            }
        }
    }
    let Some(id) = id else {
        return println!("The account's address was not found.");
    };
    let base = format!("{PAGE}/personal/{id}/_api/v2.1/drive");
    let ask = c.get(&base);
    if c.json("drive", ask).is_none() {
        return;
    }
    let ask = c
        .get(&format!("{base}/root/children"))
        .query(&[("$select", "id,size,file,folder"), ("$top", "50")]);
    let items = c.json("top folder", ask);
    let ask = c
        .get(&format!("{base}/root/delta"))
        .query(&[("token", "latest")]);
    c.json("changes from now on", ask);

    let files = items.as_ref().and_then(|i| i["value"].as_array());
    let file = files
        .into_iter()
        .flatten()
        .find(|i| i["file"].is_object() && i["size"].as_u64() > Some(0));
    let Some(file) = file.and_then(|f| f["id"].as_str()) else {
        return println!("first byte of a file: no file in the top folder");
    };
    let ask = c
        .get(&format!("{base}/items/{file}/content"))
        .header("range", "bytes=0-0");
    if let Some(answer) = c.send("first byte of a file", ask) {
        println!("  {} bytes", answer.content_length().unwrap_or_default());
    }
}

/// The ID in `/personal/{id}/`.
fn account(text: &str) -> Option<String> {
    text.split("/personal/").skip(1).find_map(|rest| {
        let id: String = rest
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        (id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit())).then_some(id)
    })
}
