//! How service clients ask before a call, without knowing who decides.

use async_trait::async_trait;

use crate::{Answer, CallKind, Refusal};

/// Lets calls through, one at a time. Every service client asks its gate before
/// each request it sends, retries included.
#[async_trait]
pub trait Gate: Send + Sync {
    /// Waits until a call may be sent. `call` is a [`crate::call_label`].
    async fn enter(&self, kind: CallKind, call: &str) -> Result<Box<dyn Pass>, Refusal>;
}

/// Leave to send one request. Dropping it without [`Pass::finish`] counts as no
/// answer.
#[async_trait]
pub trait Pass: Send {
    /// Tells the gate what came back.
    async fn finish(self: Box<Self>, answer: Answer);
}

/// A gate that lets everything through. For tests of a service client alone.
#[derive(Clone, Copy, Debug, Default)]
pub struct OpenGate;

struct OpenPass;

#[async_trait]
impl Gate for OpenGate {
    async fn enter(&self, _kind: CallKind, _call: &str) -> Result<Box<dyn Pass>, Refusal> {
        Ok(Box::new(OpenPass))
    }
}

#[async_trait]
impl Pass for OpenPass {
    async fn finish(self: Box<Self>, _answer: Answer) {}
}
