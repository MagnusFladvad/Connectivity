//! What Proton's answers say about how it sees the account. The table is in
//! docs/apis/account-protection.md.

use account_guard::{Answer, Reason, Sign};
use reqwest::StatusCode;

/// Which rules apply to an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    /// An ordinary call with the session.
    Call,
    /// Signing in through the browser: anything unexpected stops it.
    SignIn,
    /// Signing in with the password: as in the browser, and never tried twice.
    Password,
    /// Renewing the session.
    Renewal,
    /// A file block. Storage servers refuse expired links as a matter of course.
    Storage,
}

/// Reads the warning signs in an answer. `code` is Proton's own, if its body
/// had one, and `retry_after` the header in seconds.
pub(crate) fn read(
    setting: Setting,
    status: StatusCode,
    code: Option<i64>,
    retry_after: Option<u64>,
) -> Answer {
    Answer {
        sign: sign(setting, status, code, retry_after),
        status: Some(status.as_u16()),
        code,
    }
}

fn sign(setting: Setting, status: StatusCode, code: Option<i64>, retry_after: Option<u64>) -> Sign {
    match code {
        // Proton's source calls it "banned". It points to the network.
        Some(2028) => return Sign::StopService(Reason::Blocked),
        Some(9001) => return Sign::Stop(Reason::HumanCheck),
        Some(9002) => return Sign::Stop(Reason::DeviceCheck),
        Some(10003) => return Sign::Stop(Reason::Disabled),
        Some(12100) => return Sign::Stop(Reason::Restricted),
        Some(5003) => return Sign::Stop(Reason::AppRefused),
        // A wrong password or code. The user may type another.
        Some(8002) if setting == Setting::Password => return Sign::Ordinary,
        Some(8002 | 12060) => return Sign::SignInAgain,
        _ => {}
    }
    match status.as_u16() {
        429 | 503 => Sign::Wait(retry_after),
        200..=299 => Sign::Fine,
        500..=599 => Sign::ServerError,
        400 | 401 | 422 if setting == Setting::Renewal => Sign::SignInAgain,
        // Not approved in the browser yet.
        422 if setting == Setting::SignIn => Sign::Ordinary,
        _ if matches!(setting, Setting::SignIn | Setting::Password) => {
            Sign::Stop(Reason::UnknownRefusals)
        }
        // The access token expired; the renewal decides what that means.
        401 => Sign::Ordinary,
        403 if setting != Setting::Storage => Sign::Unknown,
        400..=499 if code.is_some() || setting == Setting::Storage => Sign::Ordinary,
        // A refusal without Proton's own code: a proxy, a firewall, or news.
        _ => Sign::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(setting: Setting, status: u16, code: Option<i64>) -> Sign {
        let status = StatusCode::from_u16(status).expect("a status");
        read(setting, status, code, Some(7)).sign
    }

    #[test]
    fn every_stop_sign_stops_whatever_the_status() {
        for status in [200, 401, 422, 429, 503] {
            for setting in [
                Setting::Call,
                Setting::SignIn,
                Setting::Password,
                Setting::Renewal,
            ] {
                assert_eq!(
                    seen(setting, status, Some(2028)),
                    Sign::StopService(Reason::Blocked)
                );
                for (code, reason) in [
                    (9001, Reason::HumanCheck),
                    (9002, Reason::DeviceCheck),
                    (10003, Reason::Disabled),
                    (12100, Reason::Restricted),
                    (5003, Reason::AppRefused),
                ] {
                    assert_eq!(seen(setting, status, Some(code)), Sign::Stop(reason));
                }
            }
        }
    }

    #[test]
    fn slow_down_answers_wait_as_long_as_asked() {
        for setting in [Setting::Call, Setting::Renewal, Setting::Storage] {
            assert_eq!(seen(setting, 429, None), Sign::Wait(Some(7)));
            assert_eq!(seen(setting, 503, Some(1)), Sign::Wait(Some(7)));
        }
    }

    #[test]
    fn a_refused_renewal_ends_the_session_but_other_failures_do_not() {
        for status in [400, 401, 422] {
            assert_eq!(
                seen(Setting::Renewal, status, Some(10013)),
                Sign::SignInAgain
            );
        }
        assert_eq!(seen(Setting::Renewal, 409, Some(1)), Sign::Ordinary);
        assert_eq!(seen(Setting::Renewal, 500, None), Sign::ServerError);
        assert_eq!(seen(Setting::Call, 401, Some(401)), Sign::Ordinary);
    }

    #[test]
    fn ordinary_refusals_are_not_warning_signs() {
        // A taken name, a missing item, a busy mailbox, an expired block link.
        assert_eq!(seen(Setting::Call, 422, Some(2500)), Sign::Ordinary);
        assert_eq!(seen(Setting::Call, 404, Some(2501)), Sign::Ordinary);
        assert_eq!(seen(Setting::Call, 409, Some(2000)), Sign::Ordinary);
        assert_eq!(seen(Setting::Call, 409, Some(2511)), Sign::Ordinary);
        assert_eq!(seen(Setting::Storage, 404, None), Sign::Ordinary);
    }

    #[test]
    fn refusals_we_do_not_know_are_counted_and_end_a_sign_in() {
        assert_eq!(seen(Setting::Call, 403, None), Sign::Unknown);
        assert_eq!(seen(Setting::Call, 418, None), Sign::Unknown);
        assert_eq!(seen(Setting::Call, 302, None), Sign::Unknown);
        assert_eq!(seen(Setting::SignIn, 422, Some(9203)), Sign::Ordinary);
        for (setting, status) in [(Setting::SignIn, 403), (Setting::Password, 422)] {
            assert_eq!(
                seen(setting, status, None),
                Sign::Stop(Reason::UnknownRefusals)
            );
        }
        // A wrong password.
        assert_eq!(seen(Setting::Password, 422, Some(8002)), Sign::Ordinary);
        assert_eq!(seen(Setting::Call, 401, Some(8002)), Sign::SignInAgain);
    }
}
