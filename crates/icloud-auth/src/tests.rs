use account_guard::{OpenGate, Pass};
use async_trait::async_trait;

use super::*;

/// Made up, in the shape that the docs describe.
const ANSWER: &[u8] = br#"{"dsInfo":{"dsid":"1234567","primaryEmail":"made@up.invalid",
    "fullName":"Made Up","isWebAccessAllowed":true},
    "webservices":{"drivews":{"url":"https://p0-drivews.icloud.com:443","status":"active"},
    "other":{"status":"inactive"}}}"#;

#[test]
fn reads_an_account_and_its_storage() {
    let account = parse_account(ANSWER).expect("an account");
    assert_eq!(account.id, "1234567");
    assert_eq!(account.address.as_deref(), Some("made@up.invalid"));
    assert_eq!(account.name.as_deref(), Some("Made Up"));
    assert_eq!(account.services.len(), 1);
    assert!(!account.web_access_off);

    let bare = parse_account(br#"{"dsInfo":{"dsid":7}}"#).expect("an account");
    assert!(bare.id == "7" && bare.address.is_none() && bare.services.is_empty());
    let off = br#"{"dsInfo":{"dsid":"7","isWebAccessAllowed":false}}"#;
    assert!(parse_account(off).expect("an account").web_access_off);
    assert!(parse_account(b"{}").is_err());

    let storage = br#"{"storageUsageInfo":{"usedStorageInBytes":5,"totalStorageInBytes":10}}"#;
    assert_eq!(
        parse_storage(storage).expect("storage"),
        Storage {
            used: Some(5),
            total: Some(10)
        }
    );
    assert_eq!(parse_storage(b"{}").expect("storage"), Storage::default());
}

#[test]
fn reads_the_signs() {
    let sign = |status, body: &str| classify(status, body.as_bytes(), Some(7)).sign;
    assert_eq!(sign(200, "{}"), Sign::Fine);
    assert_eq!(sign(200, "-20209"), Sign::Fine);
    assert_eq!(sign(421, r#"{"reasonCode":1008}"#), Sign::SignInAgain);
    assert_eq!(
        classify(421, br#"{"reasonCode":1008}"#, None).code,
        Some(1008)
    );
    assert_eq!(sign(429, ""), Sign::Wait(Some(7)));
    assert_eq!(sign(503, ""), Sign::Wait(Some(7)));
    assert_eq!(sign(500, ""), Sign::ServerError);
    assert_eq!(sign(403, ""), Sign::Unknown);
    assert_eq!(
        sign(403, r#"{"code":-20209}"#),
        Sign::Stop(Reason::Restricted)
    );
}

#[test]
fn debug_and_errors_show_no_secrets() {
    let parsed = parse_account(ANSWER).expect("an account");
    let cookie = Cookie::new(SIGNED_IN, "made-up-secret".to_owned(), ".icloud.com");
    let account = Account {
        id: parsed.id,
        address: parsed.address,
        name: parsed.name,
        services: parsed.services,
        renewed: vec![cookie.clone()],
        cookies: vec![cookie.clone()],
    };
    let printed = format!(
        "{cookie:?} {:?} {:?}",
        Check::SignedIn(Box::new(account)),
        cookie_header(std::slice::from_ref(&cookie)).expect("a header")
    );
    for secret in ["made-up-secret", "1234567", "made@up", "Made Up", "p0-"] {
        assert!(!printed.contains(secret), "{secret} is printed");
    }
}

#[test]
fn a_renewed_cookie_replaces_the_old_one() {
    let cookie = |value: &str| Cookie::new("a", value.to_owned(), ".icloud.com");
    let mut cookies = vec![cookie("old")];
    let mut renewed = Vec::new();
    let set = |value, gone| Set {
        cookie: cookie(value),
        gone,
    };
    merge(&mut cookies, &mut renewed, vec![set("new", false)]);
    assert_eq!((cookies.len(), renewed.len()), (1, 1));
    assert_eq!(cookies[0].value(), "new");
    merge(&mut cookies, &mut renewed, vec![set("", true)]);
    assert!(cookies.is_empty() && renewed.is_empty());
}

/// Refuses every call, so that nothing is sent.
struct Closed;

#[async_trait]
impl Gate for Closed {
    async fn enter(&self, _kind: CallKind, _call: &str) -> Result<Box<dyn Pass>, Refusal> {
        Err(Refusal::SignIn)
    }
}

#[tokio::test]
async fn calls_nothing_without_a_login_or_leave() {
    let client = Client::new(Arc::new(Closed)).expect("a client");
    assert!(matches!(client.check(&[]).await, Ok(Check::LoginEnded)));
    let cookie = Cookie::new(SIGNED_IN, "x".to_owned(), ".icloud.com");
    assert!(matches!(
        client.check(&[cookie]).await,
        Err(Error::Refused(Refusal::SignIn))
    ));
}

/// Prints statuses and counts only.
#[tokio::test]
#[ignore = "reads this computer's browsers and calls iCloud"]
async fn live() {
    let found = browser_login::find(wanted()).await;
    println!(
        "{} logins, {} unreadable",
        found.logins.len(),
        found.unreadable.len()
    );
    let Some(login) = found.logins.first() else {
        return;
    };
    let client = Client::new(Arc::new(OpenGate)).expect("a client");
    match client.check(&login.cookies).await {
        Ok(Check::SignedIn(mut account)) => {
            println!(
                "signed in: {} services, {} cookies renewed, address {}, name {}",
                account.services.len(),
                account.renewed.len(),
                account.address.is_some(),
                account.name.is_some()
            );
            match client.storage(&mut account).await {
                Ok(storage) => println!(
                    "storage: used {}, total {}",
                    storage.used.is_some(),
                    storage.total.is_some()
                ),
                Err(error) => println!("storage: {error}"),
            }
        }
        Ok(Check::WebAccessOff(_)) => println!("web access off"),
        Ok(Check::LoginEnded) => println!("login ended"),
        Err(error) => println!("{error}"),
    }
}
