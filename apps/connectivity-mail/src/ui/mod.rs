//! stub
use app_ui::Program;
use dioxus::prelude::*;
/// stub
#[must_use]
pub fn program(backend: crate::Backend) -> Program {
    Program::new("Mail", crate::APP_ID, Root).with(backend)
}
#[component]
fn Root() -> Element {
    rsx! {}
}
