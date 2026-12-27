//! The command line.

use std::io::{IsTerminal, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use accounts_client::AccountInfo;
use app_ui::web::{Options, Web};
use app_ui::words;
use clap::{Args, Parser, Subcommand, ValueEnum};
use connectivity_drive::folders::{self, Folders};
use connectivity_drive::mcp::{self, DriveTools};
use connectivity_drive::{
    Backend, Each, Hub, IfTaken, Invite, Item, Job, Kind, LinkSettings, Place, Problem, Role,
    Status, Together, Transfers, View, described, written,
};
use serde_json::Value;

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// Your files in every account.
///
/// An item is written as /Letters/a.txt (My files of the default account), with
/// an account in front (Work:/Letters/a.txt, by name or address), or as an id:…
/// from a listing.
#[expect(
    clippy::doc_markdown,
    reason = "it is the help text, which is not Markdown"
)]
#[derive(Parser)]
#[command(name = "connectivity-drive", version)]
pub struct Arguments {
    /// Answer with JSON, for scripts
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

impl Arguments {
    /// Whether to open the window: without a command.
    pub fn is_window(&self) -> bool {
        self.command.is_none()
    }

    /// The folder and the name of a file to show to the user's program for it.
    /// That needs none of the rest.
    pub fn opened(&self) -> Option<(&Path, &str)> {
        match &self.command {
            Some(Command::Opened { under, name }) => Some((under, name)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum RoleName {
    View,
    Edit,
}

impl From<RoleName> for Role {
    fn from(name: RoleName) -> Self {
        match name {
            RoleName::View => Self::View,
            RoleName::Edit => Self::Edit,
        }
    }
}

/// What to do when a name is taken.
#[derive(Clone, Copy, ValueEnum)]
enum Taken {
    /// Stop
    Stop,
    /// Give the new file a number
    KeepBoth,
    /// Make it a new version of the file that is there
    NewVersion,
    /// Leave the new file out
    Skip,
}

impl From<Taken> for IfTaken {
    fn from(taken: Taken) -> Self {
        match taken {
            Taken::Stop => Self::Ask,
            Taken::KeepBoth => Self::KeepBoth,
            Taken::NewVersion => Self::Replace,
            Taken::Skip => Self::Skip,
        }
    }
}

#[derive(Args)]
struct LinkArguments {
    item: String,
    /// What visitors may do
    #[arg(long, default_value = "view")]
    role: RoleName,
    /// Ask for a password, typed after the command
    #[arg(long)]
    password: bool,
    /// The last day it works, as 2026-12-31
    #[arg(long)]
    ends: Option<String>,
    /// Remove the link
    #[arg(long, conflicts_with_all = ["password", "ends", "role"])]
    remove: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Show the accounts
    Accounts,
    /// List a folder
    Ls {
        #[arg(default_value = "/")]
        folder: String,
    },
    /// Show everything about an item
    Info { item: String },
    /// Search files in all accounts
    Search {
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// List the files that changed last, in all accounts
    Recent,
    /// Download files or folders
    Get {
        #[arg(required = true)]
        items: Vec<String>,
        /// The folder on this computer
        #[arg(long, default_value = ".")]
        to: PathBuf,
        /// An older version, from `versions`
        #[arg(long)]
        version: Option<String>,
    },
    /// Upload files or folders
    Put {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// The folder they go in
        #[arg(long, default_value = "/")]
        to: String,
        /// If a name is taken
        #[arg(long, default_value = "stop")]
        if_taken: Taken,
    },
    /// Make a folder
    Mkdir { folder: String },
    /// Give an item another name
    Rename { item: String, name: String },
    /// Move an item to a folder, also of another account
    Mv {
        item: String,
        folder: String,
        /// If a name is taken in another account
        #[arg(long, default_value = "stop")]
        if_taken: Taken,
    },
    /// Copy an item to a folder, also of another account
    Cp {
        item: String,
        folder: String,
        /// If a name is taken
        #[arg(long, default_value = "stop")]
        if_taken: Taken,
    },
    /// Move items to the trash
    Rm {
        #[arg(required = true)]
        items: Vec<String>,
    },
    /// List the trash of all accounts
    Trash,
    /// Put items in the trash back
    Restore {
        #[arg(required = true)]
        items: Vec<String>,
    },
    /// Delete items in the trash for good
    Delete {
        #[arg(required = true)]
        items: Vec<String>,
        /// Don't ask
        #[arg(long)]
        yes: bool,
    },
    /// List the versions of a file
    Versions { item: String },
    /// Make an older version the current one
    RestoreVersion { item: String, version: String },
    /// Show who can open an item
    Sharing { item: String },
    /// Invite someone to an item, or change what they may do
    Share {
        item: String,
        email: String,
        #[arg(default_value = "view")]
        role: RoleName,
        /// A message for the email. The service can read it
        #[arg(long)]
        message: Option<String>,
        /// Put the item's name in the email. The service can then read it
        #[arg(long)]
        name_in_email: bool,
    },
    /// End someone's access, or everyone's with --all
    Unshare {
        item: String,
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        email: Option<String>,
        /// Everyone's, and the public link
        #[arg(long)]
        all: bool,
    },
    /// Make, change or remove the public link
    Link(LinkArguments),
    /// List what the accounts share, or what others share with them
    Shared {
        /// What others share
        #[arg(long)]
        with_me: bool,
    },
    /// Give up something that someone shares with you
    Leave { item: String },
    /// List invitations from others
    Invitations,
    /// Accept an invitation
    Accept { account: String, invitation: String },
    /// Decline an invitation
    Decline { account: String, invitation: String },
    /// List the computers that sync to an account
    Computers { account: Option<String> },
    /// Show how full the accounts are
    Storage,
    /// Serve an AI assistant with MCP on stdin and stdout
    Mcp,
    /// Show Drive in a browser, for a server or another device
    Web {
        /// Where to listen
        #[arg(long, default_value = "127.0.0.1:8841")]
        address: SocketAddr,
        /// The address browsers use, if something in front adds HTTPS
        #[arg(long)]
        public: Option<String>,
    },
    /// Show the accounts chosen in Settings as folders. The window starts it
    #[command(hide = true)]
    Folders,
    /// Show a file in the user's program for it. The window starts it
    #[command(hide = true)]
    Opened {
        /// The folder to show it under
        under: PathBuf,
        /// Its name
        name: String,
    },
    /// Write the files a package needs
    #[command(hide = true)]
    PackageFiles {
        /// The package's root
        folder: PathBuf,
    },
}

/// Shows answers, for people or for scripts.
struct Out {
    json: bool,
}

impl Out {
    /// `value` for scripts; `words` prints for people.
    fn show(&self, value: &Value, words: impl FnOnce()) {
        if self.json {
            println!("{value:#}");
        } else {
            words();
        }
    }

    fn done(&self, words: &str) {
        self.show(&serde_json::json!({ "done": true }), || println!("{words}"));
    }

    fn items(&self, account: &AccountInfo, items: &[Item]) {
        self.show(&described::items(account, items), || {
            for item in items {
                println!("{}", line(item));
            }
        });
    }

    /// Items of all accounts. An account that failed is not silent, but the
    /// others count.
    fn together(&self, view: &View, answer: &Together<Item>) {
        self.show(&described::together(answer), || {
            for (account, item) in &answer.found {
                // The time that the list goes by.
                let time = match view {
                    View::Recent => item.touched,
                    View::Deleted => item.deleted.unwrap_or(item.changed),
                    _ => item.changed,
                };
                println!("{}  [{}]", line_at(time, item), account.name);
                println!("    {}", written(&account.id, &item.id));
            }
        });
        for (account, problem) in &answer.failed {
            eprintln!("{}: {problem}", account.name);
        }
    }

    fn transferred(&self, over: &connectivity_drive::Transfer) {
        let value =
            serde_json::json!({ "name": over.name, "saved_as": over.result, "note": over.note });
        self.show(&value, || {
            match &over.result {
                Some(path) => println!("{} is in {}", over.name, path.display()),
                None => println!("{} is done", over.name),
            }
            if let Some(note) = &over.note {
                println!("{note}");
            }
        });
    }
}

/// An item on one line. Others may have chosen the name, so it can't bring
/// commands for the terminal.
fn line(item: &Item) -> String {
    line_at(item.changed, item)
}

fn line_at(time: i64, item: &Item) -> String {
    let size = match item.kind {
        Kind::Folder => "folder".to_owned(),
        Kind::Document => "document".to_owned(),
        Kind::Spreadsheet => "spreadsheet".to_owned(),
        Kind::File => item.size.map(words::size).unwrap_or_default(),
    };
    let shared = if item.shared { "  (shared)" } else { "" };
    let time = words::time(time);
    format!("{time}  {size:>11}  {}{shared}", plain(&item.name))
}

fn plain(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

/// Asks on the terminal. Without one the answer is no.
fn agrees(question: &str) -> bool {
    if !std::io::stdin().is_terminal() {
        eprintln!("{question} Say so with --yes.");
        return false;
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok() && matches!(answer.trim(), "y" | "Y" | "yes")
}

/// Runs a command.
pub async fn run(arguments: Arguments) -> Outcome {
    let Some(command) = arguments.command else {
        return Ok(());
    };
    match command {
        Command::Mcp => return Ok(app_mcp::serve(&DriveTools::default()).await?),
        Command::Web { address, public } => return web(address, public).await,
        Command::PackageFiles { folder } => return Ok(connectivity_drive::ENTRY.write(&folder)?),
        _ => {}
    }
    let hub = Arc::new(Hub::connect().await?);
    if matches!(command, Command::Folders) {
        let folders = Folders::of(&hub);
        return Ok(folders::serve(hub, &folders).await?);
    }
    let out = Out {
        json: arguments.json,
    };
    match command {
        command @ (Command::Get { .. }
        | Command::Put { .. }
        | Command::Mv { .. }
        | Command::Cp { .. }) => transfer(&hub, &out, command).await,
        command @ (Command::Rm { .. } | Command::Restore { .. } | Command::Delete { .. }) => {
            trash(&hub, command).await
        }
        command @ (Command::Sharing { .. }
        | Command::Share { .. }
        | Command::Unshare { .. }
        | Command::Link(_)
        | Command::Leave { .. }) => share(&hub, &out, command).await,
        command @ (Command::Mkdir { .. }
        | Command::Rename { .. }
        | Command::RestoreVersion { .. }
        | Command::Accept { .. }
        | Command::Decline { .. }) => change(&hub, &out, command).await,
        command => show(&hub, &out, command).await,
    }
}

async fn web(address: SocketAddr, public: Option<String>) -> Outcome {
    let options = Options {
        address,
        public,
        key_file: connectivity_drive::files::data_folder().join("web-key"),
    };
    let backend = Backend::default();
    let routes = connectivity_drive::web::routes(backend.clone());
    let web = Web::bind(connectivity_drive::ui::program(backend), &options, routes).await?;
    println!(
        "Open this link. Whoever has it can use your files:\n\n{}",
        web.link()
    );
    Ok(web.run().await?)
}

async fn show(hub: &Hub, out: &Out, command: Command) -> Outcome {
    match command {
        Command::Accounts => {
            let listed = hub.accounts().await?;
            let values: Vec<Value> = listed.iter().map(described::account).collect();
            out.show(&Value::Array(values), || {
                for account in &listed {
                    let default = account.is_default(accounts_client::App::Drive);
                    let mark = if default { "  (default)" } else { "" };
                    println!("{}  {}{mark}", account.name, account.email);
                }
            });
        }
        Command::Ls { folder } => {
            let folder = hub.place(&folder).await?;
            let mut inside = folder.files.list(&folder.item.id).await?;
            mcp::in_order(&mut inside);
            out.items(&folder.account, &inside);
        }
        Command::Info { item } => {
            let place = hub.place(&item).await?;
            let value = described::item(&place.account, &place.item);
            println!("{value:#}");
        }
        Command::Search { words } => {
            let view = View::Search(words.join(" "));
            out.together(&view, &hub.view(&view).await?);
        }
        Command::Recent => out.together(&View::Recent, &hub.view(&View::Recent).await?),
        Command::Trash => out.together(&View::Deleted, &hub.view(&View::Deleted).await?),
        Command::Shared { with_me: true } => {
            out.together(&View::SharedWithMe, &hub.view(&View::SharedWithMe).await?);
        }
        Command::Shared { with_me: false } => {
            out.together(&View::SharedByMe, &hub.view(&View::SharedByMe).await?);
        }
        Command::Versions { item } => {
            let place = hub.place(&item).await?;
            let versions = place.files.versions(&place.item.id).await?;
            let values: Vec<Value> = versions.iter().map(described::version).collect();
            out.show(&Value::Array(values), || {
                for version in &versions {
                    let now = if version.current { "  (now)" } else { "" };
                    let size = version.size.map(words::size).unwrap_or_default();
                    println!("{}  {size:>11}{now}", words::time(version.uploaded));
                    println!("    {}", version.id);
                }
            });
        }
        Command::Invitations => {
            let answer = hub.invitations().await?;
            out.show(&described::invitations(&answer), || {
                for (account, one) in &answer.found {
                    let unproven = if one.verified {
                        ""
                    } else {
                        " (sender not proven)"
                    };
                    println!("{} from {}{unproven}", plain(&one.name), plain(&one.from));
                    println!("    accept {} {}", account.email, one.id);
                }
            });
            for (account, problem) in &answer.failed {
                eprintln!("{}: {problem}", account.name);
            }
        }
        Command::Computers { account } => {
            let account = match account {
                Some(account) => hub.find_account(&account).await?,
                None => hub.default_account().await?,
            };
            let computers = hub.files(&account.id).await?.computers().await?;
            let values = computers.iter().map(|computer| {
                let folder = written(&account.id, &computer.folder);
                serde_json::json!({ "name": computer.name, "folder": folder })
            });
            out.show(&Value::Array(values.collect()), || {
                for computer in &computers {
                    println!("{}", plain(&computer.name));
                    println!("    {}", written(&account.id, &computer.folder));
                }
            });
        }
        Command::Storage => storage(hub, out).await?,
        _ => {}
    }
    Ok(())
}

async fn storage(hub: &Hub, out: &Out) -> Outcome {
    let all = described::storage(hub).await?;
    let values = all.iter().map(|(_, value)| value.clone()).collect();
    out.show(&Value::Array(values), || {
        for (account, value) in &all {
            let bytes = |name: &str| words::size(value[name].as_u64().unwrap_or(0));
            match value["problem"].as_str() {
                Some(problem) => println!("{}: {problem}", account.name),
                None => println!(
                    "{}: {} of {} used, {} by files",
                    account.name,
                    bytes("used_bytes"),
                    bytes("all_bytes"),
                    bytes("drive_bytes")
                ),
            }
        }
    });
    Ok(())
}

async fn change(hub: &Hub, out: &Out, command: Command) -> Outcome {
    match command {
        Command::Mkdir { folder } => {
            let (parent, name) = hub.new_place(&folder).await?;
            let made = parent.files.create_folder(&parent.item.id, name).await?;
            let value = described::item(&parent.account, &made);
            out.show(&value, || println!("Made {}.", made.name));
        }
        Command::Rename { item, name } => {
            let place = hub.place(&item).await?;
            place.files.rename(&place.item.id, &name).await?;
            out.done("Renamed.");
        }
        Command::RestoreVersion { item, version } => {
            let place = hub.place(&item).await?;
            place
                .files
                .restore_version(&place.item.id, &version)
                .await?;
            out.done("Restored. The content it had is kept as a version.");
        }
        Command::Accept {
            account,
            invitation,
        } => {
            let account = hub.find_account(&account).await?;
            let files = hub.files(&account.id).await?;
            files.answer_invitation(&invitation, true).await?;
            out.done("Accepted. See it with: connectivity-drive shared --with-me");
        }
        Command::Decline {
            account,
            invitation,
        } => {
            let account = hub.find_account(&account).await?;
            let files = hub.files(&account.id).await?;
            files.answer_invitation(&invitation, false).await?;
            out.done("Declined.");
        }
        _ => {}
    }
    Ok(())
}

/// The error of an action on one item.
fn single(each: Each) -> Result<(), Problem> {
    each.into_iter().try_for_each(|(_, result)| result)
}

async fn transfer(hub: &Arc<Hub>, out: &Out, command: Command) -> Outcome {
    let copy = async |item: &str, folder: &str, if_taken: Taken, then_trash: bool| {
        let item = hub.place(item).await?;
        let folder = hub.place(folder).await?;
        Ok::<Job, Problem>(Job::Copy {
            account: item.account.id,
            item: item.item,
            to: folder.account.id,
            folder: folder.item.id,
            if_taken: if_taken.into(),
            then_trash,
        })
    };
    let mut jobs = Vec::new();
    match command {
        Command::Get { items, to, version } => {
            for item in items {
                let place = hub.place(&item).await?;
                jobs.push(Job::Download {
                    account: place.account.id,
                    item: place.item,
                    version: version.clone(),
                    to: to.clone(),
                });
            }
        }
        Command::Put {
            files,
            to,
            if_taken,
        } => {
            let folder = hub.place(&to).await?;
            for from in files {
                jobs.push(Job::Upload {
                    // "." has no name of its own.
                    from: std::fs::canonicalize(&from)
                        .map_err(|error| format!("{}: {error}", from.display()))?,
                    account: folder.account.id.clone(),
                    folder: folder.item.id.clone(),
                    if_taken: if_taken.into(),
                });
            }
        }
        Command::Cp {
            item,
            folder,
            if_taken,
        } => jobs.push(copy(&item, &folder, if_taken, false).await?),
        Command::Mv {
            item,
            folder,
            if_taken,
        } => {
            let Place { account, item, .. } = hub.place(&item).await?;
            let target = hub.place(&folder).await?;
            if account.id == target.account.id {
                single(target.files.move_to(&[item.id], &target.item.id).await?)?;
                out.done("Moved.");
                return Ok(());
            }
            jobs.push(Job::Copy {
                account: account.id,
                item,
                to: target.account.id,
                folder: target.item.id,
                if_taken: if_taken.into(),
                then_trash: true,
            });
        }
        _ => {}
    }
    let transfers = Transfers::new(Arc::clone(hub));
    let started: Vec<u64> = jobs.into_iter().map(|job| transfers.start(job)).collect();
    let mut failed = 0;
    for id in started {
        let Some(over) = wait(&transfers, id).await else {
            continue;
        };
        if let Status::Failed(problem) = &over.status {
            eprintln!("{}: {problem}", plain(&over.name));
            failed += 1;
        } else {
            out.transferred(&over);
        }
    }
    match failed {
        0 => Ok(()),
        1 => Err("1 transfer failed.".into()),
        count => Err(format!("{count} transfers failed.").into()),
    }
}

/// Waits for a transfer, and shows how far it is on a terminal.
async fn wait(transfers: &Transfers, id: u64) -> Option<connectivity_drive::Transfer> {
    if !std::io::stderr().is_terminal() {
        return transfers.wait(id).await;
    }
    let mut every = tokio::time::interval(std::time::Duration::from_millis(200));
    let over = transfers.wait(id);
    tokio::pin!(over);
    loop {
        tokio::select! {
            over = &mut over => {
                eprint!("\r\x1b[K");
                return over;
            }
            _ = every.tick() => {
                if let Some(now) = transfers.list().into_iter().find(|t| t.id == id) {
                    eprint!("\r\x1b[K{:>3} %  {}", now.percent(), plain(&now.name));
                }
            }
        }
    }
}

async fn trash(hub: &Hub, command: Command) -> Outcome {
    // All are found first, so that a wrong one stops everything.
    let mut places = Vec::new();
    let (Command::Rm { items: named }
    | Command::Restore { items: named }
    | Command::Delete { items: named, .. }) = &command
    else {
        return Ok(());
    };
    for item in named {
        places.push(match command {
            Command::Rm { .. } => hub.place(item).await?,
            _ => hub.trashed_place(item).await?,
        });
    }
    if let Command::Delete { yes: false, .. } = command {
        for place in &places {
            println!("{}  [{}]", line(&place.item), place.account.name);
        }
        if !agrees("Delete this for good? It can't be undone.") {
            return Err("Nothing was deleted.".into());
        }
    }
    for Place { files, item, .. } in places {
        let id = std::slice::from_ref(&item.id);
        let (done, words) = match command {
            Command::Rm { .. } => (files.trash(id).await?, "is in the trash."),
            Command::Restore { .. } => (files.restore(id).await?, "is back."),
            _ => (files.delete_forever(id).await?, "is deleted."),
        };
        single(done).map_err(|problem| format!("{}: {problem}", plain(&item.name)))?;
        eprintln!("{} {words}", plain(&item.name));
    }
    Ok(())
}

async fn share(hub: &Hub, out: &Out, command: Command) -> Outcome {
    let (Command::Sharing { item }
    | Command::Share { item, .. }
    | Command::Unshare { item, .. }
    | Command::Leave { item }
    | Command::Link(LinkArguments { item, .. })) = &command
    else {
        return Ok(());
    };
    let Place { files, item, .. } = hub.place(item).await?;
    let id = &item.id;
    match command {
        Command::Sharing { .. } => {
            let sharing = files.sharing(id).await?;
            out.show(&described::sharing(&sharing), || {
                for person in &sharing.people {
                    let role = described::role(person.role);
                    println!(
                        "{}  {role}, {}",
                        person.email,
                        described::access(person.access)
                    );
                }
                if let Some(link) = &sharing.link {
                    println!(
                        "{}  {}, anyone with the link",
                        link.url,
                        described::role(link.role)
                    );
                }
                if sharing.people.is_empty() && sharing.link.is_none() {
                    println!("Only you can open it.");
                }
            });
        }
        Command::Share {
            email,
            role,
            message,
            name_in_email,
            ..
        } => {
            let known = mcp::person(files.sharing(id).await?.people, &email);
            if let Ok(person) = known {
                files.set_role(id, &person, role.into()).await?;
                out.done("Changed.");
            } else {
                let invite = Invite {
                    email,
                    role: role.into(),
                    message,
                    names_item: name_in_email,
                };
                files.invite(id, &invite).await?;
                out.done("Invited.");
            }
        }
        Command::Unshare { all: true, .. } => {
            files.stop_sharing(id).await?;
            out.done("Only you can open it now.");
        }
        Command::Unshare { email, .. } => {
            let email = email.unwrap_or_default();
            let person = mcp::person(files.sharing(id).await?.people, &email)?;
            files.remove_person(id, &person).await?;
            out.done("Removed.");
        }
        Command::Leave { .. } => {
            files.leave(id).await?;
            out.done("It is not shared with you any more.");
        }
        Command::Link(link) if link.remove => {
            files.remove_link(id).await?;
            out.done("The link does not work any more.");
        }
        Command::Link(link) => {
            let password = if link.password {
                Some(typed_password()?)
            } else {
                None
            };
            let settings = LinkSettings {
                role: link.role.into(),
                password,
                ends: link.ends.as_deref().map(mcp::end_of_day).transpose()?,
            };
            let made = files.set_link(id, &settings).await?;
            out.show(&described::link(&made), || println!("{}", made.url));
        }
        _ => {}
    }
    Ok(())
}

/// A password from standard input, so that it is not in the shell's history.
fn typed_password() -> Result<String, Box<dyn std::error::Error>> {
    eprint!("Password for the link: ");
    let mut password = String::new();
    std::io::stdin().read_line(&mut password)?;
    let password = password.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        return Err("The password is empty.".into());
    }
    Ok(password.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Arguments, plain};

    #[test]
    fn the_command_line_is_consistent() {
        use clap::CommandFactory;
        Arguments::command().debug_assert();
    }

    #[test]
    fn names_cannot_command_the_terminal() {
        assert_eq!(plain("a\x1b[2Jb"), "a\u{fffd}[2Jb");
    }
}
