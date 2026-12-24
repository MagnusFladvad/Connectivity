//! Every rule of docs/apis/account-protection.md and docs/apis/rate-limits.md,
//! with a clock the test turns.

use std::time::Duration;

use account_guard::{
    Answer, CallKind, Decision, EventKind, Guard, HISTORY_KEPT, Limits, Reason, Refusal, Saved,
    Sign, State, Ticket, call_label,
};

/// A guard and its clock, in milliseconds.
struct Account {
    guard: Guard,
    now: u64,
}

impl Account {
    fn new() -> Self {
        Self {
            guard: Guard::new(Limits::PROTON, Saved::default()),
            now: 1_000_000_000,
        }
    }

    fn ask(&mut self) -> Decision {
        self.guard.ask(CallKind::Call, self.now)
    }

    fn go(&mut self) -> Ticket {
        // Far enough apart that the calls per second never matter.
        self.now += 1000;
        match self.ask() {
            Decision::Go(ticket) => ticket,
            other => panic!("expected to go, got {other:?}"),
        }
    }

    fn end(&mut self, ticket: Ticket, sign: Sign) -> Option<EventKind> {
        let answer = Answer {
            sign,
            status: Some(200),
            code: None,
        };
        self.guard
            .finish(ticket, "core/v4/users", &answer, Duration::ZERO, self.now)
            .map(|event| event.kind)
    }

    fn call(&mut self, sign: Sign) -> Option<EventKind> {
        let ticket = self.go();
        self.end(ticket, sign)
    }

    fn paused_for(&self) -> Option<Reason> {
        match self.guard.state() {
            State::Paused { reason, .. } => Some(reason),
            _ => None,
        }
    }
}

#[test]
fn a_slow_down_answer_waits_as_long_as_asked_then_tries_one_call() {
    let mut account = Account::new();
    assert_eq!(account.call(Sign::Wait(Some(30))), Some(EventKind::Waiting));
    assert_eq!(account.guard.waiting(account.now), Some(30));
    account.now += 29_000;
    assert_eq!(
        account.ask(),
        Decision::Later {
            after: Duration::from_secs(1),
            asked: true
        }
    );
    let trial = account.go();
    account.now += 1000;
    assert!(
        matches!(account.ask(), Decision::Later { asked: false, .. }),
        "only one call is tried"
    );
    assert_eq!(account.end(trial, Sign::Fine), None);
    let (a, b) = (account.go(), account.go());
    assert_eq!(account.end(a, Sign::Fine), None);
    assert_eq!(account.end(b, Sign::Fine), None);
}

#[test]
fn a_long_wait_is_not_shortened() {
    let mut account = Account::new();
    account.call(Sign::Wait(Some(3 * 60 * 60)));
    assert_eq!(account.guard.waiting(account.now), Some(3 * 60 * 60));
}

#[test]
fn without_a_time_the_wait_starts_at_ten_seconds_and_doubles() {
    let mut account = Account::new();
    account.call(Sign::Wait(None));
    assert_eq!(account.guard.waiting(account.now), Some(10));
    account.now += 10_000;
    account.call(Sign::Wait(None));
    assert_eq!(account.guard.waiting(account.now), Some(20));
}

#[test]
fn the_random_extra_is_added() {
    let mut account = Account::new();
    let ticket = account.go();
    account.guard.finish(
        ticket,
        "x",
        &Answer::new(Sign::Wait(Some(10))),
        Duration::from_secs(2),
        account.now,
    );
    assert_eq!(account.guard.waiting(account.now), Some(12));
}

#[test]
fn answers_to_calls_already_on_their_way_count_as_one_wait() {
    let mut account = Account::new();
    let tickets = [account.go(), account.go(), account.go(), account.go()];
    assert_eq!(
        account.end(tickets[0], Sign::Wait(Some(5))),
        Some(EventKind::Waiting)
    );
    for ticket in &tickets[1..] {
        assert_eq!(account.end(*ticket, Sign::Wait(Some(9))), None);
    }
    assert_eq!(account.guard.state(), State::Active);
    assert_eq!(account.guard.waiting(account.now), Some(9), "the longest");
}

#[test]
fn the_third_wait_in_a_row_stops_the_account() {
    let mut account = Account::new();
    for _ in 0..2 {
        assert_eq!(account.call(Sign::Wait(Some(1))), Some(EventKind::Waiting));
        account.now += 1000;
    }
    assert_eq!(account.call(Sign::Wait(Some(1))), Some(EventKind::Paused));
    assert_eq!(account.paused_for(), Some(Reason::KeptAskingToWait));
    account.now += 1_000_000;
    assert_eq!(
        account.ask(),
        Decision::No(Refusal::Paused(Reason::KeptAskingToWait)),
        "it never resumes by itself"
    );
}

#[test]
fn a_call_that_goes_through_ends_the_row_of_waits() {
    let mut account = Account::new();
    for _ in 0..5 {
        assert_eq!(account.call(Sign::Wait(Some(1))), Some(EventKind::Waiting));
        account.now += 1000;
        assert_eq!(account.call(Sign::Fine), None);
    }
    assert_eq!(account.guard.state(), State::Active);
}

#[test]
fn a_stop_sign_stops_at_once_and_survives_a_restart() {
    let mut account = Account::new();
    assert_eq!(
        account.call(Sign::Stop(Reason::HumanCheck)),
        Some(EventKind::Paused)
    );
    let json = serde_json::to_string(account.guard.saved()).expect("saves");
    let saved: Saved = serde_json::from_str(&json).expect("loads");
    let mut restarted = Guard::new(Limits::PROTON, saved);
    assert_eq!(
        restarted.ask(CallKind::Transfer, account.now + 1_000_000),
        Decision::No(Refusal::Paused(Reason::HumanCheck))
    );
}

#[test]
fn a_wait_survives_a_restart_too() {
    let mut account = Account::new();
    account.call(Sign::Wait(Some(60)));
    let mut restarted = Guard::new(Limits::PROTON, account.guard.saved().clone());
    assert!(matches!(
        restarted.ask(CallKind::Call, account.now + 1000),
        Decision::Later { asked: true, .. }
    ));
}

#[test]
fn resuming_lets_only_one_check_through_until_it_succeeds() {
    let mut account = Account::new();
    account.call(Sign::Stop(Reason::Blocked));
    assert!(matches!(
        account.guard.ask(CallKind::Check, account.now),
        Decision::No(_)
    ));
    assert!(account.guard.begin_resume());
    assert!(matches!(account.ask(), Decision::No(_)), "apps still wait");
    let Decision::Go(check) = account.guard.ask(CallKind::Check, account.now) else {
        panic!("the check goes through");
    };
    assert!(
        matches!(
            account.guard.ask(CallKind::Check, account.now),
            Decision::No(_)
        ),
        "a single one"
    );
    assert_eq!(account.end(check, Sign::Fine), Some(EventKind::Resumed));
    assert_eq!(account.guard.state(), State::Active);
    account.call(Sign::Fine);
}

#[test]
fn a_refused_check_pauses_the_account_again() {
    for (sign, reason) in [
        (Sign::Stop(Reason::Restricted), Reason::Restricted),
        (Sign::Wait(Some(5)), Reason::TooManyCalls),
        (Sign::ServerError, Reason::ServerErrors),
        (Sign::Unknown, Reason::UnknownRefusals),
    ] {
        let mut account = Account::new();
        account.call(Sign::Stop(Reason::Blocked));
        assert!(account.guard.begin_resume());
        let Decision::Go(check) = account.guard.ask(CallKind::Check, account.now) else {
            panic!("the check goes through");
        };
        assert_eq!(account.end(check, sign), Some(EventKind::Paused));
        assert_eq!(account.paused_for(), Some(reason));
        assert!(matches!(account.ask(), Decision::No(_)));
    }
}

#[test]
fn an_offline_check_leaves_the_account_paused_for_the_same_reason() {
    let mut account = Account::new();
    account.call(Sign::Stop(Reason::Blocked));
    account.guard.begin_resume();
    let Decision::Go(check) = account.guard.ask(CallKind::Check, account.now) else {
        panic!("the check goes through");
    };
    assert_eq!(account.end(check, Sign::NoAnswer), None);
    assert_eq!(account.paused_for(), Some(Reason::Blocked));
}

#[test]
fn an_ended_session_asks_for_a_sign_in() {
    let mut account = Account::new();
    assert_eq!(account.call(Sign::SignInAgain), Some(EventKind::SignIn));
    account.now += 1000;
    assert_eq!(account.ask(), Decision::No(Refusal::SignIn));
    let event = account.guard.signed_in(account.now).expect("an event");
    assert_eq!(event.kind, EventKind::SignedIn);
    account.call(Sign::Fine);
}

#[test]
fn signing_in_does_not_resume_a_paused_account() {
    let mut account = Account::new();
    account.call(Sign::Stop(Reason::Blocked));
    assert!(account.guard.signed_in(account.now).is_none());
    assert_eq!(account.paused_for(), Some(Reason::Blocked));
}

#[test]
fn unknown_refusals_stop_the_account_only_in_a_row() {
    let mut account = Account::new();
    for _ in 0..4 {
        account.call(Sign::Unknown);
        account.call(Sign::Unknown);
        assert_eq!(account.call(Sign::Fine), None);
    }
    account.call(Sign::Unknown);
    account.call(Sign::Unknown);
    assert_eq!(account.call(Sign::Unknown), Some(EventKind::Paused));
}

#[test]
fn ordinary_refusals_and_lost_answers_never_stop_the_account() {
    let mut account = Account::new();
    for _ in 0..50 {
        assert_eq!(account.call(Sign::Ordinary), None);
        assert_eq!(account.call(Sign::NoAnswer), None);
    }
    assert_eq!(account.guard.state(), State::Active);
}

#[test]
fn many_server_errors_give_the_service_a_rest() {
    let mut account = Account::new();
    for _ in 0..9 {
        assert_eq!(account.call(Sign::ServerError), None);
    }
    assert_eq!(account.call(Sign::ServerError), Some(EventKind::Waiting));
    assert_eq!(account.guard.waiting(account.now), Some(60));
    assert_eq!(account.guard.state(), State::Active);
}

#[test]
fn the_user_can_pause_the_account() {
    let mut account = Account::new();
    let event = account.guard.pause(Reason::ByUser, account.now);
    assert_eq!(event.map(|e| e.kind), Some(EventKind::Paused));
    assert!(matches!(account.ask(), Decision::No(_)));
    assert!(
        account.guard.pause(Reason::Blocked, account.now).is_none(),
        "it is paused already"
    );
}

#[test]
fn at_most_four_calls_and_six_blocks_run_at_once() {
    let mut account = Account::new();
    let calls: Vec<Ticket> = (0..4).map(|_| account.go()).collect();
    account.now += 1000;
    assert!(matches!(account.ask(), Decision::Later { .. }));
    for _ in 0..6 {
        assert!(matches!(
            account.guard.ask(CallKind::Transfer, account.now),
            Decision::Go(_)
        ));
    }
    assert!(matches!(
        account.guard.ask(CallKind::Transfer, account.now),
        Decision::Later { .. }
    ));
    account.end(calls[0], Sign::Fine);
    assert!(matches!(account.ask(), Decision::Go(_)));
}

#[test]
fn no_more_than_four_calls_start_per_second() {
    let mut account = Account::new();
    let start = account.now;
    let mut sent = 0;
    while account.now < start + 10_000 {
        match account.ask() {
            Decision::Go(ticket) => {
                sent += 1;
                account.end(ticket, Sign::Fine);
            }
            Decision::Later { after, .. } => {
                account.now += u64::try_from(after.as_millis()).expect("short");
            }
            Decision::No(refusal) => panic!("{refusal}"),
        }
    }
    assert!((40..=44).contains(&sent), "{sent} calls in 10 seconds");
}

#[test]
fn the_history_says_what_happened_and_stays_short() {
    let mut account = Account::new();
    let ticket = account.go();
    let answer = Answer {
        sign: Sign::Stop(Reason::HumanCheck),
        status: Some(422),
        code: Some(9001),
    };
    account.guard.finish(
        ticket,
        "core/v4/users",
        &answer,
        Duration::ZERO,
        account.now,
    );
    let event = account.guard.saved().history.back().expect("an event");
    assert_eq!(event.reason, Some(Reason::HumanCheck));
    assert_eq!(event.status, Some(422));
    assert_eq!(event.code, Some(9001));
    assert_eq!(event.call.as_deref(), Some("core/v4/users"));
    assert_eq!(event.time, account.now / 1000);
    for _ in 0..HISTORY_KEPT {
        account.guard.begin_resume();
        let Decision::Go(check) = account.guard.ask(CallKind::Check, account.now) else {
            panic!("the check goes through");
        };
        account.end(check, Sign::Stop(Reason::Blocked));
    }
    assert_eq!(account.guard.saved().history.len(), HISTORY_KEPT);
}

#[test]
fn call_labels_hold_no_ids() {
    assert_eq!(
        call_label("drive/v2/volumes/Zm9v-YmFy_==/links/l1nK/rename?AnchorID=x"),
        "drive/v2/volumes/…/links/…/rename"
    );
    assert_eq!(
        call_label("auth/v4/sessions/forks/sel3ctor"),
        "auth/v4/sessions/forks/…"
    );
    assert_eq!(
        call_label("/core/v4/keys/all?Email=me%40example.com"),
        "core/v4/keys/all"
    );
}
