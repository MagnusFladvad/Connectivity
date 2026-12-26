//! What the password gives, tried by a person: the test
//! account's owner types its password at a hidden prompt. It is not kept,
//! printed or sent (Proton gets a proof of it), and a session made here is ended.
//!
//! The limits: one sign-in per run, three a day, nothing is tried again, and
//! the first unexpected answer ends it. If Proton asks whether a person is
//! there, the person answers on Proton's own page.

mod common;

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use account_guard::{Answer, CallKind, Gate, Reason, Sign};
use accounts_client::App;
use proton_api::{ApiClient, ApiClientConfig, ApiError, PROTON_MAIL};
use proton_auth::{
    AuthError, KeyPassphrases, SignedIn, confirm_password, sign_in_with_password, unlock_account,
};
use proton_testkit::TestAccount;
use zeroize::Zeroizing;

use common::StopsAtOnce;

/// Sign-ins allowed in a day.
const A_DAY: usize = 3;

/// A new client.
fn client() -> ApiClient {
    let config = ApiClientConfig::for_password(PROTON_MAIL);
    ApiClient::new(config, Arc::new(StopsAtOnce::default())).expect("a client")
}

/// Counts a sign-in, or says no if the day's are used up.
fn count_sign_in(file: &Path, now: u64) -> bool {
    let day_ago = now.saturating_sub(24 * 60 * 60);
    let recent: Vec<u64> = std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.parse().ok())
        .filter(|time| *time > day_ago)
        .collect();
    if recent.len() >= A_DAY {
        return false;
    }
    let lines: Vec<String> = recent.iter().chain([&now]).map(u64::to_string).collect();
    // Without a count there is no limit, so no sign-in either.
    std::fs::write(file, lines.join("\n")).is_ok()
}

/// Where sign-ins are counted, for all copies of the repo.
fn count_file() -> PathBuf {
    let folder = PathBuf::from(std::env::var_os("HOME").expect("a home folder"))
        .join(".cache/connectivity-live-tests");
    std::fs::create_dir_all(&folder).expect("the folder is made");
    folder.join("password-sign-ins")
}

/// An error with only what may be written down.
fn told(error: &AuthError) -> String {
    match error {
        AuthError::Api(ApiError::Api { status, code, .. }) => {
            format!("refused with status {status}, code {code}")
        }
        AuthError::Api(ApiError::Http { status }) => format!("status {status}"),
        AuthError::Api(ApiError::Stopped(_)) => "not sent, after the answer before".to_owned(),
        AuthError::Api(ApiError::Network(_) | ApiError::Timeout) => "no answer".to_owned(),
        AuthError::Api(_) => "an answer we can't read".to_owned(),
        AuthError::Crypto(_) => "the keys or the question can't be used".to_owned(),
        other => other.to_string(),
    }
}

/// Signs in once. Proton's question whether a person is there is part of it.
/// The question's address goes to the screen only (stderr), not to a log.
async fn sign_in(address: &str, password: &str) -> Result<(ApiClient, SignedIn), AuthError> {
    let api = client();
    let error = match sign_in_with_password(&api, address, password, None).await {
        Ok(signed_in) => return Ok((api, signed_in)),
        Err(error) => error,
    };
    let AuthError::Api(refusal) = &error else {
        return Err(error);
    };
    let Some(check) = refusal.human_check() else {
        return Err(error);
    };
    println!(
        "ANSWER sign-in: Proton asks for {}",
        check.methods.join(", ")
    );
    eprintln!("\nProton wants to know that you are a person. Open this page and answer it:\n");
    eprintln!("{}\n", check.url());
    eprint!("Then press Enter here. ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    if !matches!(read, Ok(1..)) {
        return Err(error);
    }
    let api = client();
    let signed_in = sign_in_with_password(&api, address, password, Some(&check)).await?;
    Ok((api, signed_in))
}

/// The two reads that the sign-in in the browser may not do, and whether the
/// password opens the keys. All must work for mail and calendars.
async fn look(api: &ApiClient, signed_in: &SignedIn, password: &str) -> bool {
    println!("ANSWER scopes: {}", signed_in.scopes.join(" "));
    if signed_in.second_step.is_needed() {
        println!("NOT TESTED the reads: the account has a second step at sign-in");
        return false;
    }
    let mut all = true;
    for path in ["calendar/v1/user-settings", "mail/v4/messages/count"] {
        match api.read_raw(path).await {
            Ok(_) => println!("ANSWER {path}: ok"),
            Err(error) => {
                all = false;
                println!("ANSWER {path}: {}", told(&error.into()));
            }
        }
    }
    if signed_in.has_second_password {
        println!("NOT TESTED the keys: they have a password of their own");
        return all;
    }
    let keys = async {
        let passphrases = KeyPassphrases::from_password(&api.key_salts().await?, password)?;
        unlock_account(api, &passphrases).await
    };
    match keys.await {
        Ok(_) => println!("ANSWER the password opens the keys"),
        Err(error) => {
            all = false;
            println!("ANSWER keys: {}", told(&error));
        }
    }
    all
}

/// Asks the person for the password, and counts the try. Each proof of the
/// password counts, not only sign-ins.
fn ask_password() -> Zeroizing<String> {
    let password = rpassword::prompt_password("Password of the Proton TEST account (hidden): ")
        .map(Zeroizing::new)
        .expect("run this in a terminal");
    assert!(!password.is_empty(), "no password, so nothing was sent");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    assert!(
        count_sign_in(&count_file(), now),
        "{A_DAY} sign-ins today already, so nothing was sent"
    );
    password
}

/// Whether the session may do what needs the password again.
async fn is_unlocked(api: &ApiClient, when: &str) -> bool {
    match api.scopes().await {
        Ok(scopes) => {
            let unlocked = scopes.iter().any(|scope| scope == "locked");
            println!("ANSWER {when}, has the scope locked: {unlocked}");
            unlocked
        }
        Err(error) => panic!("ANSWER {when}, scopes: {}", told(&error.into())),
    }
}

/// Deleting a calendar needs the scope `locked`, which a session loses soon.
/// Uses the session that Connectivity gives to Calendar, so it signs in nowhere.
#[tokio::test]
#[ignore = "calls the real Proton, and a person types the password"]
async fn the_password_again_unlocks_for_a_while() {
    let account = TestAccount::find(App::Calendar).await;
    let (api, _) = account.proton().await;
    if is_unlocked(&api, "before").await {
        api.give_back_locked().await.expect("gives it back");
        assert!(!is_unlocked(&api, "after giving it back").await);
    }
    let password = ask_password();
    if let Err(error) = confirm_password(&api, &account.info.email, &password).await {
        panic!("ANSWER the password again: {}", told(&error));
    }
    let unlocked = is_unlocked(&api, "after the password").await;
    if let Err(error) = api.give_back_locked().await {
        println!("ANSWER giving it back: {}", told(&error.into()));
    }
    let left = is_unlocked(&api, "at the end").await;
    assert!(unlocked && !left, "not as expected, see above");
}

#[tokio::test]
#[ignore = "signs in to the real Proton, and a person types the password"]
async fn a_password_sign_in_reads_mail_and_calendars() {
    // Only an account that is the named test account gets this far.
    let account = TestAccount::find(App::Drive).await;
    let password = ask_password();
    let (api, signed_in) = match sign_in(&account.info.email, &password).await {
        Ok(session) => session,
        Err(error) => panic!("ANSWER sign-in: {}", told(&error)),
    };
    let all = look(&api, &signed_in, &password).await;
    match api.logout().await {
        Ok(()) => println!("ANSWER signed out"),
        Err(error) => println!("ANSWER sign-out: {}", told(&error.into())),
    }
    assert!(all, "something was refused, see above");
}

#[test]
fn a_fourth_sign_in_in_a_day_is_not_sent() {
    let file = std::env::temp_dir().join(format!("sign-ins-{:08x}", rand::random::<u32>()));
    let day = 24 * 60 * 60;
    let start = 1_000_000;
    let allowed = [0, 1, 2, 3, day - 1, day].map(|after| count_sign_in(&file, start + after));
    let _ = std::fs::remove_file(&file);
    assert_eq!(allowed, [true, true, true, false, false, true]);
    // Nor when it can't be counted.
    assert!(!count_sign_in(Path::new("/nowhere/at/all"), start));
}

#[tokio::test]
async fn nothing_is_sent_after_a_warning_sign() {
    for (sign, code, goes_on) in [
        (Sign::Fine, Some(1000), true),
        (Sign::Unknown, Some(9100), true),
        (Sign::Unknown, None, false),
        (Sign::Wait(None), None, false),
        (Sign::Stop(Reason::HumanCheck), Some(9001), false),
        (Sign::StopService(Reason::Blocked), Some(2028), false),
    ] {
        let gate = StopsAtOnce::default();
        let pass = gate.enter(CallKind::Call, "test").await.expect("open");
        let answer = Answer {
            sign,
            status: None,
            code,
        };
        pass.finish(answer).await;
        let next = gate.enter(CallKind::Call, "test").await;
        assert_eq!(next.is_ok(), goes_on, "{sign:?}");
    }
}
