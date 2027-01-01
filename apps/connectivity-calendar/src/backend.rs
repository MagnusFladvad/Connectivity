//! What the window and the web page share.

use std::sync::Arc;

use tokio::sync::OnceCell;

use crate::{Hub, Problem};

/// The app behind its pages. It connects when it is first needed.
#[derive(Clone, Default)]
pub struct Backend(Arc<OnceCell<Arc<Hub>>>);

impl Backend {
    /// One that is connected already.
    #[cfg(test)]
    pub(crate) fn with(hub: Hub) -> Self {
        Self(Arc::new(OnceCell::new_with(Some(Arc::new(hub)))))
    }

    /// Connects to Connectivity, the first time.
    pub async fn hub(&self) -> Result<Arc<Hub>, Problem> {
        let hub = self
            .0
            .get_or_try_init(async || Ok::<_, Problem>(Arc::new(Hub::connect().await?)));
        Ok(Arc::clone(hub.await?))
    }
}
