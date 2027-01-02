//! Google Calendar and Drive, with the account at `/u/{number}/` in the browser.

use crate::caller::{login, Caller};
use std::io::Read;

pub fn read(number: &str) {
    if number.parse::<u8>().is_err() {
        return println!("The account is a number, as in the page's address.");
    }
    let cookies = match login("google.com") {
        Ok(cookies) => cookies,
        Err(error) => return println!("Brave: {error}"),
    };
    println!("Brave: {} cookies for google.com", cookies.len());
    if !cookies.iter().any(|c| c.name == "SID") {
        return println!("No sign-in found, so nothing was called.");
    }
    let mut c = Caller::new(cookies, "google.com", "https://calendar.google.com");
    for (what, url) in [
        (
            "Calendar's page",
            format!("https://calendar.google.com/calendar/u/{number}/r"),
        ),
        (
            "Drive's page",
            format!("https://drive.google.com/drive/u/{number}/my-drive"),
        ),
    ] {
        let ask = c.get(&url);
        let Some(answer) = c.send(what, ask) else {
            return;
        };
        if answer.status() != 200 {
            return println!("Not let in, so nothing more was called.");
        }
        let size = answer.text().map_or(0, |page| page.len());
        println!("  {size} bytes");
    }
    // What "Export" in Calendar's settings fetches. Only its first bytes are read.
    let ask = c.get(&format!(
        "https://calendar.google.com/calendar/u/{number}/exporticalzip"
    ));
    if let Some(mut answer) = c.send("all calendars as files", ask) {
        let mut start = [0; 2];
        let zip = answer.read_exact(&mut start).is_ok() && &start == b"PK";
        println!("  a zip file: {zip}");
    }
    // The call behind Drive's list, without the key that belongs to Google's page.
    let ask = c.post(
        "https://drivefrontend-pa.clients6.google.com/v1/items:list",
        "{}".into(),
    );
    if let Some(answer) = c.send("Drive's list, without the page's key", ask) {
        let body: serde_json::Value = answer.json().unwrap_or_default();
        println!("  reason {}", body["error"]["details"][0]["reason"]);
    }
}
