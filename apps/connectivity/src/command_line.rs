//! The command line. Every setting in the window can be changed here too.

use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use account_guard::State;
use accounts_client::{
    AccountId, AccountInfo, Accounts, App, Failure, Service, SignInState, Typed,
};
use app_ui::look::Look;
use app_ui::web::{Options, Web};
use clap::{Parser, Subcommand, ValueEnum};
use connectivity::mcp::AccountTools;
use connectivity::{Hub, Server, claude, setup, ui, words};

/// How often to ask our own service how a sign-in goes.
const PAUSE: Duration = Duration::from_millis(500);

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// Your apps, and the accounts they use.
#[derive(Parser)]
#[command(name = "connectivity", version)]
pub struct Arguments {
    #[command(subcommand)]
    command: Option<Command>,
}

impl Arguments {
    /// Whether to open the window: without a command.
    pub fn is_window(&self) -> bool {
        self.command.is_none()
    }
}

/// On or off.
#[derive(Clone, Copy, ValueEnum)]
enum Switch {
    On,
    Off,
}

/// What the apps look like.
#[derive(Clone, Copy, ValueEnum)]
enum LookName {
    Automatic,
    Light,
    Dark,
}

impl From<LookName> for Look {
    fn from(name: LookName) -> Self {
        match name {
            LookName::Automatic => Self::Automatic,
            LookName::Light => Self::Light,
            LookName::Dark => Self::Dark,
        }
    }
}

/// An app, by name.
#[derive(Clone, Copy, ValueEnum)]
enum AppName {
    Drive,
    Mail,
    Calendar,
}

impl From<AppName> for App {
    fn from(name: AppName) -> Self {
        match name {
            AppName::Drive => Self::Drive,
            AppName::Mail => Self::Mail,
            AppName::Calendar => Self::Calendar,
        }
    }
}

/// A service, by name.
#[derive(Clone, Copy, ValueEnum)]
enum ServiceName {
    Proton,
}

impl From<ServiceName> for Service {
    fn from(name: ServiceName) -> Self {
        match name {
            ServiceName::Proton => Self::Proton,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Show the accounts
    List {
        /// As JSON, for scripts
        #[arg(long)]
        json: bool,
    },
    /// Sign in to an account with its password, typed here
    SignIn {
        /// The service the account is at
        #[arg(default_value = "proton")]
        service: ServiceName,
        /// Sign in on the service's own page in the browser instead
        #[arg(long)]
        browser: bool,
        /// Show the link to that page instead of opening it
        #[arg(long, requires = "browser")]
        no_open: bool,
    },
    /// Forget an account and end its session
    SignOut {
        /// The account's name, address or ID
        account: String,
    },
    /// Stop every app from using an account
    Pause {
        /// The account's name, address or ID
        account: String,
    },
    /// Check with one call whether a paused account works again
    Resume {
        /// The account's name, address or ID
        account: String,
    },
    /// Show what stopped an account, and when
    History {
        /// The account's name, address or ID
        account: String,
    },
    /// Give an account a name
    Name {
        /// The account's name, address or ID
        account: String,
        /// What to call it
        name: String,
    },
    /// Let an app use an account, or not
    Access {
        /// The account's name, address or ID
        account: String,
        /// The app
        app: AppName,
        /// Whether it may
        allowed: Switch,
    },
    /// Show an account in views of several accounts together, or not
    Combined {
        /// The account's name, address or ID
        account: String,
        /// Whether to
        shown: Switch,
    },
    /// Be told when an account stops, or not
    Notify {
        /// The account's name, address or ID
        account: String,
        /// Whether to
        told: Switch,
    },
    /// Make every app light or dark, or as the computer is
    Look {
        /// The look
        look: LookName,
    },
    /// Let the Claude app on this computer use the apps, or not
    Claude {
        /// Whether it may. Without it, this only shows if it may now
        allowed: Option<Switch>,
    },
    /// Show Connectivity in a browser, for a server or another device
    Web {
        /// Where to listen
        #[arg(long, default_value = "127.0.0.1:8840")]
        address: SocketAddr,
        /// The address browsers use, if something in front adds HTTPS
        #[arg(long)]
        public: Option<String>,
    },
    /// Serve an AI assistant with MCP on stdin and stdout
    Mcp,
    /// Run the background service (the apps start it themselves)
    Service,
    /// Write the files a package needs
    #[command(hide = true)]
    PackageFiles {
        /// The package's root
        folder: PathBuf,
    },
}

/// Runs a command.
pub async fn run(arguments: Arguments) -> Outcome {
    let Some(command) = arguments.command else {
        return Ok(());
    };
    match command {
        Command::Service => return service().await,
        Command::Mcp => return Ok(app_mcp::serve(&AccountTools).await?),
        Command::Web { address, public } => return web(address, public).await,
        Command::Look { look } => return Ok(Look::from(look).keep()?),
        Command::Claude { allowed } => {
            match allowed {
                Some(Switch::On) => claude::add()?,
                Some(Switch::Off) => claude::remove()?,
                None => {}
            }
            println!("{}", claude::state().text());
            return Ok(());
        }
        Command::PackageFiles { folder } => return Ok(connectivity::ENTRY.write(&folder)?),
        _ => {}
    }
    let accounts = Accounts::connect(App::Accounts).await?;
    let find = async |given: &str| find(&accounts.list().await?, given);
    match command {
        Command::List { json } => {
            let listed = accounts.list().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&listed)?);
            } else if listed.is_empty() {
                println!("No accounts. Add one with: connectivity sign-in");
            }
            if !json {
                for account in &listed {
                    show(account);
                }
            }
        }
        Command::SignIn {
            service,
            browser: true,
            no_open,
        } => sign_in(&accounts, service.into(), no_open).await?,
        Command::SignIn { service, .. } => {
            sign_in_with_password(&accounts, service.into()).await?;
        }
        Command::SignOut { account } => {
            let account = find(&account).await?;
            if accounts.sign_out(&account.id).await? {
                println!("Signed out.");
            } else {
                println!("{}", words::session_left_open(account.service));
            }
        }
        Command::Pause { account } => accounts.pause(&find(&account).await?.id).await?,
        Command::Resume { account } => {
            accounts.resume(&find(&account).await?.id).await?;
            println!("The account works again.");
        }
        Command::History { account } => {
            let account = find(&account).await?;
            for event in accounts.history(&account.id).await? {
                println!("{}", words::event(account.service, &event));
            }
        }
        Command::Name { account, name } => {
            accounts.set_name(&find(&account).await?.id, &name).await?;
        }
        Command::Access {
            account,
            app,
            allowed,
        } => {
            let allowed = matches!(allowed, Switch::On);
            accounts
                .set_access(&find(&account).await?.id, app.into(), allowed)
                .await?;
        }
        Command::Combined { account, shown } => {
            let on = matches!(shown, Switch::On);
            accounts.set_combined(&find(&account).await?.id, on).await?;
        }
        Command::Notify { account, told } => {
            let on = matches!(told, Switch::On);
            accounts.set_notify(&find(&account).await?.id, on).await?;
        }
        // Done above, without the service.
        Command::Service
        | Command::Mcp
        | Command::Web { .. }
        | Command::Look { .. }
        | Command::Claude { .. }
        | Command::PackageFiles { .. } => {}
    }
    Ok(())
}

async fn service() -> Outcome {
    // Held before anything is read, so two services never share the files.
    let Some(server) = Server::bind(&accounts_client::socket_path())? else {
        tracing::info!("the service runs already");
        return Ok(());
    };
    let hub = Hub::open(setup::config())?;
    let mut ended = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = server.run(hub, Some(setup::IDLE)) => result?,
        _ = ended.recv() => {}
    }
    Ok(())
}

async fn web(address: SocketAddr, public: Option<String>) -> Outcome {
    let options = Options {
        address,
        public,
        key_file: setup::folder().join("web-key"),
    };
    let web = Web::bind(ui::program(), &options, axum::Router::new()).await?;
    println!(
        "Open this link. Whoever has it can use your accounts:\n\n{}",
        web.link()
    );
    Ok(web.run().await?)
}

/// The account the user means: by ID, name or address. Two that fit are an
/// error, never a guess.
fn find(accounts: &[AccountInfo], given: &str) -> Result<AccountInfo, Failure> {
    if let Some(account) = accounts.iter().find(|a| a.id.0 == given) {
        return Ok(account.clone());
    }
    let mut fitting = accounts
        .iter()
        .filter(|a| a.name.eq_ignore_ascii_case(given) || a.email.eq_ignore_ascii_case(given));
    match (fitting.next(), fitting.next()) {
        (Some(account), None) => Ok(account.clone()),
        (None, _) => Err(Failure::Invalid(format!("There is no account {given}."))),
        _ => Err(Failure::Invalid(format!(
            "Several accounts are called {given}. Use the ID from `list --json`."
        ))),
    }
}

fn show(account: &AccountInfo) {
    println!(
        "{} ({}, {})",
        account.name,
        account.email,
        account.service.name()
    );
    println!("  {}", words::state(account.service, account.state));
    let missing = words::not_signed_in_for(account);
    if !missing.is_empty() {
        println!("  Not signed in for {missing}");
    }
    if matches!(account.state, State::Paused { .. }) {
        println!("  Resume it with: connectivity resume {}", account.email);
    }
}

async fn sign_in(accounts: &Accounts, service: Service, no_open: bool) -> Outcome {
    let sign_in = accounts.begin_sign_in(service).await?;
    println!("{}", words::full_access(service));
    if no_open || !app_ui::desktop::open(&sign_in.url) {
        println!(
            "Open this page in your browser. It is only for you:\n\n{}\n",
            sign_in.url
        );
    }
    println!(
        "The page shows the code {}. Waiting for you to sign in…",
        sign_in.code
    );
    loop {
        match accounts.sign_in_state(&sign_in.id).await? {
            SignInState::Done(id) => return signed_in(accounts, &id).await,
            SignInState::Failed(reason) => return Err(reason.into()),
            // Only a sign-in with the password asks for more.
            _ => tokio::time::sleep(PAUSE).await,
        }
    }
}

async fn signed_in(accounts: &Accounts, id: &AccountId) -> Outcome {
    let listed = accounts.list().await?;
    let account = listed.iter().find(|account| &account.id == id);
    let email = account.map(|account| account.email.as_str());
    println!("Signed in to {}.", email.unwrap_or("the account"));
    Ok(())
}

/// Asks for a line that may be seen.
fn ask(question: &str) -> std::io::Result<String> {
    print!("{question}: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

/// Asks for something secret. It is read from the terminal, never from a pipe,
/// so that it isn't written into scripts.
fn ask_hidden(question: &str) -> std::io::Result<Typed> {
    rpassword::prompt_password(format!("{question} (hidden): ")).map(Typed)
}

async fn sign_in_with_password(accounts: &Accounts, service: Service) -> Outcome {
    println!("{}\n", words::password_access(service));
    let address = ask("Address")?;
    if address.is_empty() {
        return Err("Type the account's address.".into());
    }
    let id = accounts
        .sign_in_with_password(service, &address, ask_hidden("Password")?)
        .await?;
    loop {
        let answer = match accounts.sign_in_state(&id).await? {
            SignInState::Waiting => {
                tokio::time::sleep(PAUSE).await;
                continue;
            }
            SignInState::HumanCheck { url } => {
                println!(
                    "{} wants to know that you are a person. Open this page and solve the \
                     puzzle there. It is only for you:\n\n{url}\n",
                    service.name()
                );
                ask("Then press Enter here")?;
                Typed(String::new())
            }
            SignInState::Code { wrong } => {
                if wrong {
                    println!("{} did not accept that code.", service.name());
                }
                ask_hidden("Code from your authenticator app")?
            }
            SignInState::SecondPassword { wrong } => {
                if wrong {
                    println!("That password did not open the keys.");
                }
                ask_hidden("Second password")?
            }
            SignInState::Done(id) => return signed_in(accounts, &id).await,
            SignInState::Failed(reason) => return Err(reason.into()),
        };
        accounts.answer_sign_in(&id, answer).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::Arguments;

    #[test]
    fn the_command_line_is_consistent() {
        use clap::CommandFactory;
        Arguments::command().debug_assert();
    }
}
