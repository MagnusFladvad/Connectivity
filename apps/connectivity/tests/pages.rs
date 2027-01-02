//! The pages in a real browser, from the app itself to the service. Nothing
//! here reaches a service on the internet: the accounts are made up.

use accounts_client::Way;
use app_testkit::{Alone, Page, Scheme, Site};
use connectivity::{Backend, TestService, ui};

const WINDOW: Alone = Alone {
    test: "be_the_window",
};

/// Not a test: the others run it, in an environment of its own.
#[tokio::test]
async fn be_the_window() {
    WINDOW.run(|| ui::program(Backend::default())).await;
}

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
            WINDOW
                .command(folder.path())
                .env("CONNECTIVITY_ACCOUNTS_SOCKET", service.socket())
                .env("XDG_DATA_HOME", folder.path())
                .env("XDG_CONFIG_HOME", folder.path()),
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
    page.click("button", "Manage someone@example.org, Proton")
        .await;
    page.see("heading", "someone@example.org").await;
    page.see("heading", "This sign-in").await;
}

#[tokio::test]
async fn one_sign_in_with_the_password_is_for_every_app() {
    let setup = Setup::new(false).await;
    let page = setup.open(Scheme::Light).await;
    page.see("heading", "Sign in once, for every app").await;
    page.check("no accounts").await;
    page.click("button", "Add your first account").await;
    page.see("heading", "Choose a service").await;
    page.check("choosing a service").await;
    page.click("button", "Proton Mail, Calendar and Drive")
        .await;
    page.see("heading", "Sign in to Proton").await;
    page.read("Once, for Mail, Calendar and Drive.").await;
    page.check("before typing the password").await;
    page.write("textbox", "Address", "someone@example.org")
        .await;
    page.write("textbox", "Password", "made up").await;
    page.click_while_off("button", "Sign in").await;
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
    page.click("button", "Proton Mail, Calendar and Drive")
        .await;
    page.see("heading", "Sign in another way").await;
    page.check("the sign-in, dark").await;
    page.click("button", "Use the Proton page").await;
    page.see("heading", "Sign in on the Proton page").await;
    page.check("before signing in on the Proton page").await;
    page.click_while_off("button", "Continue to Proton").await;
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
        page.read(app).await;
    }
    page.read("Only an app shows what is in it.").await;
    // The service is always beside the address.
    page.see("button", "someone@example.org Proton").await;
    page.check("the start page").await;
    let dark = setup.open(Scheme::Dark).await;
    dark.see("heading", "Your accounts").await;
    dark.check("the start page, dark").await;
    // One column, on a narrow window or with large text.
    dark.resize(360, 800).await;
    dark.check("the start page, narrow").await;

    page.write("searchbox", "Search apps and accounts", "OTHER")
        .await;
    page.see("heading", "Search: OTHER").await;
    page.gone("button", "Manage someone@example.org, Proton")
        .await;
    page.gone("heading", "More apps").await;
    page.see("button", "Manage other@example.org, Proton").await;
    page.write("searchbox", "Search apps and accounts", "proton")
        .await;
    page.see("button", "Manage someone@example.org, Proton")
        .await;
    page.write("searchbox", "Search apps and accounts", "nothing")
        .await;
    page.read("No app or account has that in its name.").await;
    page.write("searchbox", "Search apps and accounts", "cal")
        .await;
    page.see("heading", "More apps").await;
    page.gone("heading", "Your accounts").await;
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
    page.focus("switch", "Show together").await;
    page.press("Space").await;

    let again = setup.open(Scheme::Light).await;
    manage(&again).await;
    again.see("switch", "Show together").await;
    assert_eq!(
        again
            .attribute("switch", "Show together", "aria-checked")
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
    again.see("heading", "Sign in once, for every app").await;
    page.click("button", "Home").await;
    page.see("heading", "Sign in once, for every app").await;
}

#[tokio::test]
async fn the_side_fits_its_names_until_the_user_sets_its_width() {
    const WIDTH: &str = "document.querySelector('.side').offsetWidth";
    let folder = tempfile::tempdir().expect("a folder");
    TestService::add_account(folder.path(), "someone.else@example.org").await;
    let setup = Setup::over(folder).await;
    let page = setup.open(Scheme::Light).await;
    let name = "someone.else@example.org Proton";
    page.see("button", name).await;
    let one_line = "[...document.querySelectorAll('.side .grow')]\
        .every((name) => name.offsetHeight < 50)";
    page.until("each name is on one line", one_line).await;

    page.focus("separator", "Width of the side menu").await;
    page.press("Home").await;
    page.until("the side is narrow", &format!("{WIDTH} === 192"))
        .await;
    page.press("ArrowRight").await;
    page.until("the side is wider", &format!("{WIDTH} === 208"))
        .await;
    page.check("a side that the user set").await;
    // The next page that is opened keeps it.
    page.until("it is kept", "localStorage.getItem('side') === '208'")
        .await;
    page.focus("separator", "Width of the side menu").await;
    page.press("Enter").await;
    page.until("it fits again", one_line).await;
}

#[tokio::test]
async fn the_settings_are_for_every_account_and_app() {
    const SIDE: &str = "[...document.querySelectorAll('.side .grow')].slice(1)\
        .map((name) => name.textContent.split('@')[0].trim()).join()";
    const PAGE: &str = "getComputedStyle(document.body).backgroundColor";
    let folder = tempfile::tempdir().expect("a folder");
    for name in ["one", "two"] {
        TestService::add_account(folder.path(), &format!("{name}@example.org")).await;
    }
    let setup = Setup::over(folder).await;
    let page = setup.open(Scheme::Light).await;
    page.click("button", "Settings").await;
    page.see("heading", "In every app").await;
    page.check("the settings").await;
    // Settings is at the far right at every width, as in every app.
    for width in [1200, 700, 360] {
        page.resize(width, 800).await;
        page.until(
            "Settings is at the right",
            "(() => { const all = [...document.querySelectorAll('.actions button')]; \
             const edge = all.at(-1).getBoundingClientRect().right; \
             return all.at(-1).textContent.trim() === 'Settings' && innerWidth - edge < 40; })()",
        )
        .await;
    }
    page.check("the settings, narrow").await;
    page.resize(1200, 800).await;

    page.click("button", "Move up two@example.org").await;
    page.until("it is first", &format!("{SIDE} === 'two,one'"))
        .await;
    page.click("button", "Move down two@example.org").await;
    page.until("it is last again", &format!("{SIDE} === 'one,two'"))
        .await;

    let told = "Notices";
    page.click("switch", told).await;
    page.until(
        "nothing is told",
        "document.querySelector('[role=switch]').ariaChecked === 'false'",
    )
    .await;

    // Dark here, and in the next window, whatever the browser prefers.
    page.set("combobox", "Light or dark", "Dark").await;
    let dark = format!("{PAGE} === 'rgb(30, 30, 30)'");
    page.until("it is dark", &dark).await;
    page.check("the settings, dark").await;
    let next = setup.open(Scheme::Light).await;
    next.see("heading", "Your accounts").await;
    next.until("the next one is dark", &dark).await;
    next.click("button", "Settings").await;
    next.set("combobox", "Light or dark", "Light").await;
    next.until("it is light", &format!("{PAGE} === 'rgb(255, 255, 255)'"))
        .await;
    // The first one follows when the user comes back to it.
    page.until(
        "the user is back",
        "(window.dispatchEvent(new Event('focus')), true)",
    )
    .await;
    page.until("it follows", &format!("{PAGE} === 'rgb(255, 255, 255)'"))
        .await;

    page.click("button", "Sign out of all accounts").await;
    page.see("dialog", "Sign out of all accounts?").await;
    page.check("before signing out of all").await;
}

#[tokio::test]
async fn every_page_starts_at_its_top() {
    let folder = tempfile::tempdir().expect("a folder");
    for name in ["one", "two", "three", "four", "five", "six"] {
        TestService::add_account(folder.path(), &format!("{name}@example.org")).await;
    }
    let setup = Setup::over(folder).await;
    let page = setup.open(Scheme::Dark).await;
    page.see("heading", "Your accounts").await;
    page.resize(1200, 500).await;
    page.until(
        "the page is scrolled down",
        "(() => { const body = document.querySelector('.body'); \
         body.scrollTop = 200; return body.scrollTop === 200; })()",
    )
    .await;
    page.click("button", "one@example.org Proton").await;
    page.see("heading", "This sign-in").await;
    page.until(
        "the next page is at its top",
        "document.querySelector('.body').scrollTop === 0",
    )
    .await;
}

#[tokio::test]
async fn the_browsers_icloud_login_is_imported_with_consent() {
    let folder = tempfile::tempdir().expect("a folder");
    TestService::add_browser_login(folder.path(), "someone@example.org");
    TestService::add_browser_login(folder.path(), "other@example.org");
    TestService::add_browser_login(folder.path(), "ended@example.org");
    let setup = Setup::over(folder).await;
    let page = setup.open(Scheme::Light).await;
    page.click("button", "Add account").await;
    page.click("button", "iCloud No app can use it yet").await;
    page.see("heading", "Import from your browser").await;
    page.check("the logins that were found").await;
    page.click_while_off("button", "Import these logins").await;
    page.click("checkbox", "someone@example.org in Firefox")
        .await;
    page.click("checkbox", "I understand that this gives full access")
        .await;
    page.click("button", "Import these logins").await;
    page.read("It is added. No app can use iCloud yet.").await;
    page.check("an imported account").await;
    page.click("button", "Show the account").await;
    page.read("Imported from your browser").await;
    page.check("the account of an imported login").await;
    page.click("button", "Sign out").await;
    page.see("dialog", "Sign out of someone@example.org?").await;
    page.see("button", "Cancel").await;
    page.click("button", "Sign out").await;
    page.see("heading", "Sign in once, for every app").await;
}

#[tokio::test]
async fn a_browser_without_a_login_that_works_is_said_so() {
    for (address, heading) in [
        (None, "No login was found"),
        (
            Some("ended@example.org"),
            "The login in the browser has ended",
        ),
        (Some("off@example.org"), "Web access is off"),
    ] {
        let folder = tempfile::tempdir().expect("a folder");
        if let Some(address) = address {
            TestService::add_browser_login(folder.path(), address);
        }
        let setup = Setup::over(folder).await;
        let page = setup.open(Scheme::Dark).await;
        page.click("button", "Add account").await;
        page.click("button", "iCloud No app can use it yet").await;
        page.see("heading", heading).await;
        page.check(heading).await;
        page.click("button", "Look again").await;
        page.see("heading", heading).await;
    }
}

#[tokio::test]
async fn one_login_is_asked_for_as_one() {
    let folder = tempfile::tempdir().expect("a folder");
    TestService::add_browser_login(folder.path(), "someone@example.org");
    let setup = Setup::over(folder).await;
    let page = setup.open(Scheme::Light).await;
    page.click("button", "Add account").await;
    page.click("button", "iCloud No app can use it yet").await;
    page.click_while_off("button", "Import this login").await;
}
