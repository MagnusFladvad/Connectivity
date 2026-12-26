//! The pages in a real browser, from the program itself to the service.
//! Nothing here reaches Proton: the account is made up.

use accounts_client::Way;
use app_testkit::{Page, Scheme, Site};
use connectivity::TestService;
use tokio::process::Command;

struct Setup {
    _service: TestService,
    site: Site,
    _folder: tempfile::TempDir,
}

impl Setup {
    async fn new(signed_in: bool) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        if signed_in {
            TestService::add_account(folder.path(), "someone@example.org").await;
        }
        Self::over(folder).await
    }

    async fn over(folder: tempfile::TempDir) -> Self {
        let service = TestService::start(folder.path());
        let site = Site::start(
            Command::new(env!("CARGO_BIN_EXE_connectivity"))
                .args(["web", "--address", "127.0.0.1:0"])
                .env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket())
                .env("XDG_DATA_HOME", folder.path()),
        )
        .await;
        Self {
            _service: service,
            site,
            _folder: folder,
        }
    }

    async fn open(&self, scheme: Scheme) -> Page {
        Page::open(self.site.link(), scheme).await
    }
}

/// The account's own page.
async fn manage(page: &Page) {
    page.click("button", "Manage someone@example.org").await;
    page.see("heading", "someone@example.org").await;
    page.see("heading", "This sign-in").await;
}

#[tokio::test]
async fn one_sign_in_with_the_password_is_for_every_app() {
    let setup = Setup::new(false).await;
    let page = setup.open(Scheme::Light).await;
    page.see("heading", "No accounts yet").await;
    page.check("no accounts").await;
    page.click("button", "Add your first account").await;
    page.see("heading", "Sign in to Proton").await;
    page.read("Once, for Mail, Calendar and Drive.").await;
    page.check("before typing the password").await;
    page.write("textbox", "Address", "someone@example.org")
        .await;
    page.write("textbox", "Password", "made up").await;
    page.click("button", "Sign in").await;
    assert!(
        !page.has("heading", "Asking Proton…").await,
        "nothing starts without consent"
    );
    page.click("checkbox", "I understand that this gives full access")
        .await;
    page.click("button", "Sign in").await;
    // Nothing answers here, and nothing is tried again.
    page.see("heading", "Sign-in did not finish").await;
    page.check("a failed sign-in with the password").await;
    page.click("button", "Try again").await;
    page.see("textbox", "Password").await;
}

#[tokio::test]
async fn signing_in_on_the_proton_page_takes_consent() {
    let setup = Setup::new(false).await;
    let page = setup.open(Scheme::Dark).await;
    page.click("button", "Add account").await;
    page.see("heading", "Sign in another way").await;
    page.check("the sign-in, dark").await;
    page.click("button", "Use the Proton page").await;
    page.see("heading", "Sign in on the Proton page").await;
    page.check("before signing in on the Proton page").await;
    page.click("button", "Continue to Proton").await;
    assert!(
        !page.has("heading", "Waiting for Proton").await,
        "nothing starts without consent"
    );
    page.click("checkbox", "I understand that this gives full access")
        .await;
    page.click("button", "Continue to Proton").await;
    // Nothing answers here: the page says so, and the user can try again.
    page.see("heading", "Sign-in did not finish").await;
    page.check("a failed sign-in").await;
    page.click("button", "Use your password").await;
    page.see("textbox", "Password").await;
}

#[tokio::test]
async fn the_start_page_shows_apps_and_accounts_and_finds_them() {
    let folder = tempfile::tempdir().expect("a folder");
    TestService::add_account(folder.path(), "someone@example.org").await;
    let ways = [Way::ServicePage];
    TestService::add_account_with(folder.path(), "other@example.org", &ways).await;
    let setup = Setup::over(folder).await;
    let page = setup.open(Scheme::Light).await;
    page.see("heading", "Your accounts").await;
    for app in ["Mail", "Calendar", "Drive"] {
        page.see("heading", app).await;
    }
    page.read("Only an app shows what is in it.").await;
    // The service is always beside the address.
    page.see("button", "someone@example.org (Proton)").await;
    page.check("the start page").await;
    let dark = setup.open(Scheme::Dark).await;
    dark.see("heading", "Your accounts").await;
    dark.check("the start page, dark").await;
    // One column, on a narrow window or with large text.
    dark.resize(360, 800).await;
    dark.check("the start page, narrow").await;

    page.write("searchbox", "Search apps and accounts", "OTHER")
        .await;
    page.gone("heading", "someone@example.org").await;
    page.gone("heading", "Drive").await;
    page.see("heading", "other@example.org").await;
    page.write("searchbox", "Search apps and accounts", "proton")
        .await;
    page.see("heading", "someone@example.org").await;
    page.write("searchbox", "Search apps and accounts", "nothing")
        .await;
    page.read("No app or account has that in its name.").await;
    page.write("searchbox", "Search apps and accounts", "cal")
        .await;
    page.see("heading", "Calendar").await;
}

#[tokio::test]
async fn an_account_shows_which_sign_in_it_lacks() {
    let folder = tempfile::tempdir().expect("a folder");
    let ways = [Way::ServicePage];
    TestService::add_account_with(folder.path(), "someone@example.org", &ways).await;
    let setup = Setup::over(folder).await;
    let page = setup.open(Scheme::Light).await;
    manage(&page).await;
    page.check("an account for Drive only").await;
    page.click("button", "Sign in for Mail and Calendar").await;
    page.see(
        "heading",
        "Sign in to someone@example.org for Mail and Calendar",
    )
    .await;
    // The address is known, so only the password is asked for.
    page.see("textbox", "Password").await;
    assert!(!page.has("textbox", "Address").await);
    page.check("the password for an account").await;
}

#[tokio::test]
async fn an_account_can_be_renamed_with_the_keyboard() {
    let setup = Setup::new(true).await;
    let page = setup.open(Scheme::Light).await;
    manage(&page).await;
    page.focus("button", "Change name").await;
    page.press("Enter").await;
    page.see("dialog", "Name in the apps").await;
    page.focused("Name").await;
    page.check("renaming").await;
    page.press("Escape").await;
    page.gone("dialog", "Name in the apps").await;
    page.focused("Change name").await;

    page.press("Enter").await;
    page.focused("Name").await;
    page.write("textbox", "Name", "Test account").await;
    page.press("Enter").await;
    page.see("heading", "Test account").await;
    page.focused("Change name").await;
}

#[tokio::test]
async fn a_paused_account_says_why_and_resumes_only_after_a_check() {
    let setup = Setup::new(true).await;
    let page = setup.open(Scheme::Dark).await;
    manage(&page).await;
    page.click("button", "Pause").await;
    page.see("heading", "This account is paused").await;
    page.read("You paused the account.").await;
    page.check("paused").await;

    page.click("button", "Resume").await;
    page.see("checkbox", "I have checked the account in the browser")
        .await;
    page.check("before resuming").await;
    page.click("checkbox", "I have checked the account in the browser")
        .await;
    page.click("button", "Resume").await;
    // Nothing answers the call that checks it, so it stays paused.
    page.see("heading", "That did not work").await;
    page.see("heading", "This account is paused").await;
    page.click("button", "Show history").await;
    page.read("There are no addresses or file names in this list")
        .await;
    page.check("the history").await;
}

#[tokio::test]
async fn choices_are_kept_and_signing_out_is_asked_first() {
    let setup = Setup::new(true).await;
    let page = setup.open(Scheme::Dark).await;
    manage(&page).await;
    page.check("an account").await;
    page.focus("switch", "Show together with other accounts")
        .await;
    page.press("Space").await;
    page.click("button", "Default accounts").await;
    page.see("heading", "Default accounts").await;
    page.check("default accounts").await;

    let again = setup.open(Scheme::Light).await;
    manage(&again).await;
    again
        .see("switch", "Show together with other accounts")
        .await;
    assert_eq!(
        again
            .attribute(
                "switch",
                "Show together with other accounts",
                "aria-checked"
            )
            .await
            .as_deref(),
        Some("false")
    );
    again.check("an account, light").await;

    again.click("button", "Sign out").await;
    again.see("button", "Cancel").await;
    again.check("before signing out").await;
    again.click("button", "Cancel").await;
    again.see("button", "Change name").await;
    // Signing out of a paused account sends nothing, so it is done at once.
    again.click("button", "Pause").await;
    again.see("heading", "This account is paused").await;
    again.click("button", "Sign out").await;
    again.see("button", "Cancel").await;
    again.click("button", "Sign out").await;
    // Both pages follow.
    again.see("heading", "No accounts yet").await;
    page.click("button", "Home").await;
    page.see("heading", "No accounts yet").await;
}
