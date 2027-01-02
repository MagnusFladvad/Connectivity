//! iCloud's storage, Drive and Calendar.

use crate::caller::{login, Caller};
use chrono::{Duration, Utc};
use reqwest::Url;
use serde_json::json;
use std::io::Read;

const SETUP: &str = "https://setup.icloud.com/setup/ws/1";
const PAGE: &str = "https://www.icloud.com";

pub fn signed_out() {
    let mut c = Caller::new(Vec::new(), "icloud.com", PAGE);
    let ask = c.post(&format!("{SETUP}/validate"), String::new());
    c.json("signed out", ask);
}

pub fn read() {
    let cookies = match login("icloud.com") {
        Ok(cookies) => cookies,
        Err(error) => return println!("Brave: {error}"),
    };
    println!("Brave: {} iCloud cookies", cookies.len());
    if !cookies.iter().any(|c| c.name == "X-APPLE-WEBAUTH-TOKEN") {
        return println!("No sign-in found, so nothing was called.");
    }
    let mut c = Caller::new(cookies, "icloud.com", PAGE);
    let ask = c.post(&format!("{SETUP}/validate"), String::new());
    let Some(me) = c.json("session", ask) else {
        return;
    };
    let dsid = me["dsInfo"]["dsid"].as_str().unwrap_or_default();
    let dsid = [("dsid", dsid)];
    let at = |service: &str| me["webservices"][service]["url"].as_str();

    // Twelve weeks: enough to hold an event, and not the whole calendar.
    if let Some(url) = at("calendar") {
        let day = |offset| {
            (Utc::now() + Duration::days(offset))
                .format("%Y-%m-%d")
                .to_string()
        };
        let (from, to) = (day(-42), day(42));
        let ask = c
            .get(&format!("{url}/ca/events/"))
            .query(&dsid)
            .query(&[("lang", "en-us"), ("usertz", "UTC")])
            .query(&[("startDate", from), ("endDate", to)]);
        c.json("events of twelve weeks", ask);
    }

    let (Some(drive), Some(files)) = (at("drivews"), at("docws")) else {
        return println!("No address for Drive.");
    };
    let root = json!([{"drivewsid": "FOLDER::com.apple.CloudDocs::root", "partialData": false}]);
    let ask = c
        .post(
            &format!("{drive}/retrieveItemDetailsInFolders"),
            root.to_string(),
        )
        .query(&dsid);
    let top = c.json("Drive's top folder", ask);
    let items = top.as_ref().and_then(|t| t[0]["items"].as_array());
    let file = items
        .into_iter()
        .flatten()
        .find(|i| i["type"] == "FILE" && i["size"].as_u64() > Some(0));
    let Some(id) = file.and_then(|f| f["docwsid"].as_str()) else {
        return println!("a file's address: no file in the top folder");
    };
    let ask = c
        .get(&format!("{files}/ws/com.apple.CloudDocs/download/by_id"))
        .query(&dsid)
        .query(&[("document_id", id)]);
    let Some(answer) = c.json("a file's address", ask) else {
        return;
    };
    let Some(url) = answer["data_token"]["url"].as_str() else {
        return println!("  no address in the answer");
    };
    // The content lies on another host, which needs no cookies.
    let host = Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned));
    let host = host.unwrap_or_default();
    if !host.ends_with(".icloud-content.com") {
        return println!("  the content lies somewhere unexpected, so it was not fetched");
    }
    let client = reqwest::blocking::Client::new();
    match client.get(url).header("range", "bytes=0-0").send() {
        Ok(mut answer) => {
            let got = answer.read(&mut [0; 1]).unwrap_or_default();
            println!(
                "first byte of the file: {}, {got} byte read",
                answer.status()
            );
        }
        Err(error) => println!(
            "first byte of the file: no answer ({})",
            error.without_url()
        ),
    }
}
