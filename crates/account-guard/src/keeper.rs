//! A [`Guard`] with a clock and a queue: the gate that really decides.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::{Answer, CallKind, Decision, Event, Gate, Guard, Pass, Reason, Refusal, Sign, Ticket};

/// The longest a call waits inside [`Gate::enter`]. For a longer wait the call
/// fails with [`Refusal::Waiting`], so that the app can tell the user.
const PATIENCE: Duration = Duration::from_secs(45);

/// At most this much is added at random to every wait the service asks for.
const LARGEST_EXTRA_MS: u64 = 2000;

/// Hears about every change that must be saved or shown. Called with the state
/// after the change; it must not call back into the keeper.
pub type Listener = Box<dyn Fn(&Guard, &Event) + Send + Sync>;

/// Holds one account's guard and lets calls through as it allows.
pub struct Keeper {
    guard: Mutex<Guard>,
    changed: Notify,
    listener: Listener,
}

impl Keeper {
    /// Keeps `guard`, and tells `listener` about every event.
    #[must_use]
    pub fn new(guard: Guard, listener: Listener) -> Arc<Self> {
        Arc::new(Self {
            guard: Mutex::new(guard),
            changed: Notify::new(),
            listener,
        })
    }

    /// Reads from the guard.
    pub fn read<T>(&self, read: impl FnOnce(&Guard, u64) -> T) -> T {
        read(&self.lock(), now())
    }

    /// Stops the account.
    pub fn pause(&self, reason: Reason) {
        self.change(|guard, now| guard.pause(reason, now));
    }

    /// Lets one check through ([`Guard::begin_resume`]).
    pub fn begin_resume(&self) -> bool {
        self.lock().begin_resume()
    }

    /// The user signed in again.
    pub fn signed_in(&self) {
        self.change(Guard::signed_in);
    }

    fn change(&self, change: impl FnOnce(&mut Guard, u64) -> Option<Event>) {
        {
            let mut guard = self.lock();
            if let Some(event) = change(&mut guard, now()) {
                (self.listener)(&guard, &event);
            }
        }
        self.changed.notify_waiters();
    }

    fn lock(&self) -> MutexGuard<'_, Guard> {
        self.guard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for leave to send a call, as [`Gate::enter`].
    pub async fn admit(self: &Arc<Self>, kind: CallKind, call: &str) -> Result<Leave, Refusal> {
        loop {
            // Listening starts before asking, so no change is missed.
            let changed = self.changed.notified();
            let decision = self.lock().ask(kind, now());
            match decision {
                Decision::Go(ticket) => {
                    return Ok(Leave {
                        keeper: Arc::clone(self),
                        ticket: Some(ticket),
                        call: call.to_owned(),
                    });
                }
                Decision::No(refusal) => return Err(refusal),
                Decision::Later { after, asked } => {
                    if asked && after > PATIENCE {
                        return Err(Refusal::Waiting(after.as_secs()));
                    }
                    tokio::select! {
                        () = changed => {}
                        () = tokio::time::sleep(after) => {}
                    }
                }
            }
        }
    }
}

/// Leave to send one call. Dropping it counts as no answer.
pub struct Leave {
    keeper: Arc<Keeper>,
    ticket: Option<Ticket>,
    call: String,
}

impl Leave {
    /// Tells the guard what came back.
    pub fn end(mut self, answer: &Answer) {
        self.close(answer);
    }

    fn close(&mut self, answer: &Answer) {
        if let Some(ticket) = self.ticket.take() {
            let extra = Duration::from_millis(random_below(LARGEST_EXTRA_MS));
            self.keeper
                .change(|guard, now| guard.finish(ticket, &self.call, answer, extra, now));
        }
    }
}

impl Drop for Leave {
    fn drop(&mut self) {
        self.close(&Answer::new(Sign::NoAnswer));
    }
}

#[async_trait]
impl Pass for Leave {
    async fn finish(self: Box<Self>, answer: Answer) {
        self.end(&answer);
    }
}

/// A [`Keeper`] as a [`Gate`].
#[derive(Clone)]
pub struct KeptGate(pub Arc<Keeper>);

#[async_trait]
impl Gate for KeptGate {
    async fn enter(&self, kind: CallKind, call: &str) -> Result<Box<dyn Pass>, Refusal> {
        Ok(Box::new(self.0.admit(kind, call).await?))
    }
}

/// Unix time in milliseconds.
fn now() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// Random enough to spread calls out. Nothing secret depends on it.
fn random_below(limit: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    RandomState::new().build_hasher().finish() % limit.max(1)
}
