//! For sessions that are not in the Connectivity app, which guards the others.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use account_guard::{Answer, CallKind, Gate, Pass, Reason, Refusal, Sign};
use async_trait::async_trait;

/// Lets nothing more through after a sign of a block, a limit or trouble. A
/// missing permission is no such sign.
#[derive(Default)]
pub struct StopsAtOnce(Arc<AtomicBool>);

struct Watched(Arc<AtomicBool>);

#[async_trait]
impl Gate for StopsAtOnce {
    async fn enter(&self, _kind: CallKind, _call: &str) -> Result<Box<dyn Pass>, Refusal> {
        if self.0.load(Ordering::SeqCst) {
            return Err(Refusal::Paused(Reason::UnknownRefusals));
        }
        Ok(Box::new(Watched(Arc::clone(&self.0))))
    }
}

#[async_trait]
impl Pass for Watched {
    async fn finish(self: Box<Self>, answer: Answer) {
        let missing_permission = answer.sign == Sign::Unknown && answer.code == Some(9100);
        if !missing_permission && !matches!(answer.sign, Sign::Fine | Sign::Ordinary) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
}
