//! Shows an app's window in a browser. The installed apps can't do this.

use std::path::Path;

use app_ui::web::{Options, Web};
use app_ui::{Platform, Program};
use axum::Router;
use tokio::process::Command;

/// Names the folder for the key, for a second run of a test program that is the
/// app.
const VARIABLE: &str = "CONNECTIVITY_TEST_WINDOW";

async fn bind(program: Program, folder: &Path) -> Web {
    let options = Options {
        address: ([127, 0, 0, 1], 0).into(),
        public: None,
        key_file: folder.join("key"),
    };
    let program = program.with(Platform::Desktop);
    let web = Web::bind(program, &options, Router::new()).await;
    web.expect("listens")
}

/// Shows an app in this process, until the test ends. The browser's key is kept
/// in `folder`. Returns the link for [`Page::open`](crate::Page::open).
///
/// # Panics
///
/// If it can't listen.
pub async fn show(program: Program, folder: &Path) -> String {
    let web = bind(program, folder).await;
    let link = web.link().to_owned();
    tokio::spawn(web.run());
    link
}

/// An app that runs in a process of its own, as it does for the user, so that a
/// test can choose its environment. That process is the test program itself: in
/// it, one test named here is the app.
#[derive(Clone, Copy)]
pub struct Alone {
    /// The name of that test. All it does is call [`Alone::run`].
    pub test: &'static str,
}

impl Alone {
    /// The command for [`Site::start`](crate::Site::start), to give the
    /// environment to.
    ///
    /// # Panics
    ///
    /// If the test program can't be found.
    #[must_use]
    pub fn command(self, folder: &Path) -> Command {
        let mut command = Command::new(std::env::current_exe().expect("this program"));
        command
            .args(["--exact", self.test, "--nocapture", "--include-ignored"])
            .env(VARIABLE, folder);
        command
    }

    /// Is the app, in the process of [`Alone::command`]. Does nothing when the
    /// tests are run.
    ///
    /// # Panics
    ///
    /// If it can't listen.
    pub async fn run(self, program: impl FnOnce() -> Program) {
        let Some(folder) = std::env::var_os(VARIABLE) else {
            return;
        };
        let web = bind(program(), Path::new(&folder)).await;
        println!("\n{}", web.link());
        web.run().await.expect("serves");
    }
}
