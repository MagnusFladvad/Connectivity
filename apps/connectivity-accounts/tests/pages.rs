//! The pages in a real browser, from the program itself to the fake Proton.

use accounts_client::{Accounts, App, Service, SignInState};
use app_testkit::{Page, Scheme, Site};
use connectivity_accounts::TestService;
use proton_fake::{FakeProton, Fault};
use tokio::process::Command;

struct Setup {
    fake: FakeProton,
    service: TestService,
    site: Site,
    _folder: tempfile::TempDir,
}

impl Setup {
    async fn new() -> Self {
        let fake = proton_testkit::start().await;
        let folder = tempfile::tempdir().expect("a folder");
        let service = TestService::start(fake.base_url(), folder.path());
        let site = Site::start(
            Command::new(env!("CARGO_BIN_EXE_connectivity-accounts"))
                .args(["web", "--address", "127.0.0.1:0"])
                .env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket())
                .env("XDG_DATA_HOME", folder.path()),
        )
        .await;
        Self {
            fake,
            service,
            site,
            _folder: folder,
        }
    }

    /// Signs in without the page.
    async fn sign_in(&self) {
        let accounts = Accounts::at(self.service.socket(), App::Accounts);
        let sign_in = accounts
            .begin_sign_in(Service::Proton)
            .await
            .expect("begins");
        proton_testkit::approve_sign_in(&self.fake, &sign_in.url);
        while accounts
            .sign_in_state(&sign_in.id)
            .await
            .expect("the sign-in is known")
            == SignInState::Waiting
        {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    async fn open(&self, scheme: Scheme) -> Page {
        Page::open(self.site.link(), scheme).await
    }
}

#[tokio::test]
async fn signing_in_takes_consent_and_the_proton_page() {
    let setup = Setup::new().await;
    let page = setup.open(Scheme::Light).await;
    page.see("heading", "No accounts yet").await;
    page.check("no accounts").await;

    page.click("button", "Add a Proton account").await;
    page.see("heading", "Add a Proton account").await;
    page.check("before signing in").await;
    page.click("button", "Continue to Proton").await;
    assert!(
        !page.has("heading", "Waiting for Proton").await,
        "nothing starts without consent"
    );
    page.click("checkbox", "I understand that this gives full access")
        .await;
    page.click("button", "Continue to Proton").await;
    page.see("heading", "Waiting for Proton").await;
    page.check("waiting").await;

    let link = page
        .attribute("link", "Open the Proton page", "href")
        .await
        .expect("a link");
    proton_testkit::approve_sign_in(&setup.fake, &link);
    page.see("heading", "The account is ready").await;
    page.check("signed in").await;
    page.click("button", "Choose apps").await;
    page.see("switch", "Drive").await;
}

#[tokio::test]
async fn an_account_can_be_renamed_with_the_keyboard() {
    let setup = Setup::new().await;
    setup.sign_in().await;
    let page = setup.open(Scheme::Light).await;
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
    let setup = Setup::new().await;
    setup.sign_in().await;
    let page = setup.open(Scheme::Dark).await;
    page.click("button", "Pause now").await;
    page.see("heading", "This account is paused").await;
    page.read("You paused the account.").await;
    page.check("paused").await;

    page.click("button", "Resume").await;
    page.see("checkbox", "I have checked the account in the browser")
        .await;
    page.check("before resuming").await;
    setup.fake.inject(Fault::ApiError {
        path: "core/v4/users".to_owned(),
        status: 422,
        code: 9001,
    });
    page.click("checkbox", "I have checked the account in the browser")
        .await;
    page.click("button", "Resume").await;
    page.read("Proton wants to check that you are a person.")
        .await;
    page.see("heading", "This account is paused").await;

    page.click("button", "Resume").await;
    page.click("checkbox", "I have checked the account in the browser")
        .await;
    page.click("button", "Resume").await;
    page.gone("heading", "This account is paused").await;
    page.click("button", "Show history").await;
    page.read("code 9001").await;
    page.check("the history").await;
}

#[tokio::test]
async fn choices_are_kept_and_signing_out_is_asked_first() {
    let setup = Setup::new().await;
    setup.sign_in().await;
    let page = setup.open(Scheme::Dark).await;
    page.check("the overview").await;
    page.focus("switch", "Show in combined views").await;
    page.press("Space").await;
    page.click("button", "Default accounts").await;
    page.see("heading", "Default accounts").await;
    page.check("default accounts").await;

    let again = setup.open(Scheme::Light).await;
    again.see("switch", "Show in combined views").await;
    assert_eq!(
        again
            .attribute("switch", "Show in combined views", "aria-checked")
            .await
            .as_deref(),
        Some("false")
    );
    again.check("the overview").await;

    again.click("button", "Sign out").await;
    again.see("button", "Cancel").await;
    again.check("before signing out").await;
    again.click("button", "Cancel").await;
    again.see("button", "Change name").await;
    again.click("button", "Sign out").await;
    again.see("button", "Cancel").await;
    again.click("button", "Sign out").await;
    // Both pages follow.
    again.see("heading", "No accounts yet").await;
    page.click("button", "All accounts 0").await;
    page.see("heading", "No accounts yet").await;
}
