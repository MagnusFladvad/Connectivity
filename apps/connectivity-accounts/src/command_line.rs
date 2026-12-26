//! The command line. Every setting in the window can be changed here too.

use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use account_guard::State;
use accounts_client::{
    AccountId, AccountInfo, Accounts, App, Failure, Service, SignInState, Typed, Way,
};
use app_ui::web::{Options, Web};
use clap::{Parser, Subcommand, ValueEnum};
use connectivity_accounts::mcp::AccountTools;
use connectivity_accounts::{Hub, Server, setup, ui, words};

/// How often to ask our own service how a sign-in goes.
const LOOK: Duration = Duration::from_millis(500);

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// Sign in once, for every Connectivity app.
#[derive(Parser)]
#[command(name = "connectivity-accounts", version)]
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

#[derive(Subcommand)]
enum Command {
    /// Show the accounts
    List {
        /// As JSON, for scripts
        #[arg(long)]
        json: bool,
    },
    /// Sign in to a Proton account in the browser, for Drive
    SignIn {
        /// Sign in with the password instead, typed here, for Mail and Calendar
        #[arg(long, conflicts_with = "no_browser")]
        password: bool,
        /// Show the link instead of opening it
        #[arg(long)]
        no_browser: bool,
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
    /// Choose the account an app uses for new things
    Default {
        /// The app
        app: AppName,
        /// The account's name, address or ID
        account: String,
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
    /// Show Accounts in a browser, for a server or another device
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
        Command::PackageFiles { folder } => return Ok(connectivity_accounts::ENTRY.write(&folder)?),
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
                println!("No accounts. Add one with: connectivity-accounts sign-in");
            }
            if !json {
                for account in &listed {
                    show(account);
                }
            }
        }
        Command::SignIn { password: true, .. } => sign_in_with_password(&accounts).await?,
        Command::SignIn { no_browser, .. } => sign_in(&accounts, no_browser).await?,
        Command::SignOut { account } => {
            if accounts.sign_out(&find(&account).await?).await? {
                println!("Signed out.");
            } else {
                println!("{}", words::SESSION_LEFT_OPEN);
            }
        }
        Command::Pause { account } => accounts.pause(&find(&account).await?).await?,
        Command::Resume { account } => {
            accounts.resume(&find(&account).await?).await?;
            println!("The account works again.");
        }
        Command::History { account } => {
            let id = find(&account).await?;
            for event in accounts.history(&id).await? {
                println!("{}", words::event(Service::Proton, &event));
            }
        }
        Command::Name { account, name } => accounts.set_name(&find(&account).await?, &name).await?,
        Command::Access {
            account,
            app,
            allowed,
        } => {
            let allowed = matches!(allowed, Switch::On);
            accounts
                .set_access(&find(&account).await?, app.into(), allowed)
                .await?;
        }
        Command::Default { app, account } => {
            accounts
                .set_default(app.into(), &find(&account).await?)
                .await?;
        }
        Command::Combined { account, shown } => {
            let on = matches!(shown, Switch::On);
            accounts.set_combined(&find(&account).await?, on).await?;
        }
        Command::Notify { account, told } => {
            let on = matches!(told, Switch::On);
            accounts.set_notify(&find(&account).await?, on).await?;
        }
        // Done above, without the service.
        Command::Service | Command::Mcp | Command::Web { .. } | Command::PackageFiles { .. } => {}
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
fn find(accounts: &[AccountInfo], given: &str) -> Result<AccountId, Failure> {
    if let Some(account) = accounts.iter().find(|a| a.id.0 == given) {
        return Ok(account.id.clone());
    }
    let mut fitting = accounts
        .iter()
        .filter(|a| a.name.eq_ignore_ascii_case(given) || a.email.eq_ignore_ascii_case(given));
    match (fitting.next(), fitting.next()) {
        (Some(account), None) => Ok(account.id.clone()),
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
    for &way in Way::ALL {
        if !account.ways.contains(&way) {
            println!("  Not signed in for {}", way.app_names());
        }
    }
    if matches!(account.state, State::Paused { .. }) {
        println!(
            "  Resume it with: connectivity-accounts resume {}",
            account.email
        );
    }
}

async fn sign_in(accounts: &Accounts, no_browser: bool) -> Outcome {
    let sign_in = accounts.begin_sign_in(Service::Proton).await?;
    println!("{}", words::FULL_ACCESS);
    if no_browser || !app_ui::desktop::open(&sign_in.url) {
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
            _ => tokio::time::sleep(LOOK).await,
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

async fn sign_in_with_password(accounts: &Accounts) -> Outcome {
    println!("{}\n", words::PASSWORD_ACCESS);
    let address = ask("Address")?;
    if address.is_empty() {
        return Err("Type the account's address.".into());
    }
    let id = accounts
        .sign_in_with_password(&address, ask_hidden("Password")?)
        .await?;
    loop {
        let answer = match accounts.sign_in_state(&id).await? {
            SignInState::Waiting => {
                tokio::time::sleep(LOOK).await;
                continue;
            }
            SignInState::HumanCheck { url } => {
                println!(
                    "Proton wants to know that you are a person. Open this page and solve the \
                     puzzle there. It is only for you:\n\n{url}\n"
                );
                ask("Then press Enter here")?;
                Typed(String::new())
            }
            SignInState::Code { wrong } => {
                if wrong {
                    println!("Proton did not accept that code.");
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
