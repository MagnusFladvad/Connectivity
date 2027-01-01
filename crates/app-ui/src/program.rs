//! An app, ready to be shown.

use std::sync::Arc;

use dioxus::prelude::*;

use crate::{Platform, theme};

type Setup = Arc<dyn Fn(VirtualDom) -> VirtualDom + Send + Sync>;

/// An app: its name and its root component.
#[derive(Clone)]
pub struct Program {
    pub(crate) title: &'static str,
    pub(crate) id: &'static str,
    pub(crate) css: &'static str,
    root: fn() -> Element,
    setup: Setup,
}

impl Program {
    /// An app called `title`, with the desktop ID `id`
    /// (`io.github.magnusfladvad.connectivity.…`).
    #[must_use]
    pub fn new(title: &'static str, id: &'static str, root: fn() -> Element) -> Self {
        Self {
            title,
            id,
            css: theme::CSS,
            root,
            setup: Arc::new(|dom| dom),
        }
    }

    /// Keeps the look before the one of today, for an app that has not moved to
    /// it yet.
    #[must_use]
    pub fn in_the_look_before(mut self) -> Self {
        self.css = theme::BEFORE;
        self
    }

    /// Gives the root component something, as a context.
    #[must_use]
    pub fn with<T: Clone + Send + Sync + 'static>(mut self, context: T) -> Self {
        let before = self.setup;
        self.setup = Arc::new(move |dom| before(dom).with_root_context(context.clone()));
        self
    }

    /// Starts the app once: for a window, or for one browser tab.
    #[must_use]
    pub fn start(&self, platform: Platform) -> VirtualDom {
        (self.setup)(VirtualDom::new(self.root).with_root_context(platform))
    }
}
