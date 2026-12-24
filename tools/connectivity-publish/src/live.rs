//! Reading the live site.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::Result;

/// The live site, read past GitHub Pages' cache.
pub struct Live {
    address: String,
    /// Makes this run's addresses its own: Pages caches each address together
    /// with its query for up to ten minutes.
    run: u128,
    reads: AtomicU64,
    client: reqwest::Client,
}

impl Live {
    /// The site at `address`, which has no trailing slash.
    pub fn new(address: &str) -> Self {
        Self {
            address: address.to_owned(),
            run: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |t| t.as_nanos()),
            reads: AtomicU64::new(0),
            client: reqwest::Client::new(),
        }
    }

    /// A file of the site. `None` only when the site says it doesn't exist
    /// (404), so a network error never looks like an empty site.
    pub async fn get(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let read = self.reads.fetch_add(1, Ordering::Relaxed);
        // The colon of a package's epoch and similar are fine in a path.
        let url = format!("{}/{path}?run={}-{read}", self.address, self.run);
        let answer = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("{url}: {e}"))?;
        let status = answer.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(format!("The live site answered {status} for {path}."));
        }
        let body = answer.bytes().await.map_err(|e| format!("{url}: {e}"))?;
        Ok(Some(body.to_vec()))
    }

    /// A file that must be there.
    pub async fn need(&self, path: &str) -> Result<Vec<u8>> {
        self.get(path)
            .await?
            .ok_or_else(|| format!("The live site has no {path}."))
    }
}
