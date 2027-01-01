//! Reading what a page shows.

use std::sync::Arc;

use dioxus::prelude::*;

use super::Shared;
use crate::{Hub, Problem};

/// Reads something, and again whenever anything changed.
pub(super) fn use_loaded<T: 'static, F>(
    read: impl Fn(Arc<Hub>) -> F + 'static,
) -> Resource<Result<T, Problem>>
where
    F: Future<Output = Result<T, Problem>> + 'static,
{
    let shared = Shared::use_it();
    use_resource(move || {
        let _ = shared.changes.read();
        let hub = shared.hub.read().clone();
        let answer = hub.map(&read);
        async move {
            match answer {
                Some(answer) => answer.await,
                None => std::future::pending().await,
            }
        }
    })
}
