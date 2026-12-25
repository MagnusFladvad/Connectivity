//! The command line. Every command runs one of the tools that assistants use
//! too ([`connectivity_mail::mcp`]), and shows the answer in words.

use std::io::{IsTerminal, Write};
use std::net::SocketAddr;
use std::path::PathBuf;

use app_ui::web::{Options, Web};
use app_ui::words;
use chrono::DateTime;
use clap::{Args, Parser, Subcommand, ValueEnum};
use connectivity_mail::mcp::MailTools;
use connectivity_mail::{Backend, letter};
use serde_json::{Map, Value, json};

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// Your mail in every account.
///
/// A mail is written as an id:… from a listing. Commands without --account use
/// the default account; listings and searches show all accounts together.
#[derive(Parser)]
#[command(name = "connectivity-mail", version)]
pub struct Arguments {
    /// Answer with JSON, for scripts
    #[arg(long, global = true)]
    json: bool,
    /// The account, by name or address
    #[arg(long, short, global = true)]
    account: Option<String>,
    /// Don't ask before sending, or deleting for good
    #[arg(long, short, global = true)]
    yes: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

impl Arguments {
    /// Whether to open the window: without a command.
    pub fn is_window(&self) -> bool {
        self.command.is_none()
    }
}

#[derive(Args)]
#[expect(clippy::struct_excessive_bools, reason = "each is an option")]
struct Listing {
    /// Inbox, Sent, Archive and so on, or a folder or label of --account
    folder: Option<String>,
    /// Words in the subject or the people
    #[arg(long, short)]
    words: Option<String>,
    /// Part of the sender's name or address
    #[arg(long)]
    from: Option<String>,
    /// Part of a recipient's name or address
    #[arg(long)]
    to: Option<String>,
    /// Words in the subject
    #[arg(long)]
    subject: Option<String>,
    /// The first day, as 2026-12-31
    #[arg(long)]
    since: Option<String>,
    /// The last day
    #[arg(long)]
    until: Option<String>,
    /// Only to or from this address of --account
    #[arg(long)]
    address: Option<String>,
    /// Only unread mails
    #[arg(long)]
    unread: bool,
    /// Only mails with files
    #[arg(long)]
    with_files: bool,
    /// Only starred mails
    #[arg(long)]
    starred: bool,
    /// Oldest first
    #[arg(long)]
    oldest_first: bool,
    /// How many pages of 50
    #[arg(long, default_value_t = 1)]
    pages: usize,
}

#[derive(Args)]
#[expect(clippy::struct_excessive_bools, reason = "each is an option")]
struct Writing {
    /// The address of the account it goes from
    #[arg(long)]
    from: Option<String>,
    /// Who it is to; may be given several times
    #[arg(long)]
    to: Vec<String>,
    /// Who gets a copy
    #[arg(long)]
    cc: Vec<String>,
    /// Who gets a copy without the others knowing
    #[arg(long)]
    bcc: Vec<String>,
    #[arg(long, short)]
    subject: Option<String>,
    /// The text; without it, it is read from what is piped in
    #[arg(long, short)]
    text: Option<String>,
    /// The text is HTML
    #[arg(long)]
    html: bool,
    /// A file to add; may be given several times
    #[arg(long, short)]
    file: Vec<PathBuf>,
    /// Ask for a read receipt
    #[arg(long)]
    ask_receipt: bool,
    /// Attach the address's public key
    #[arg(long)]
    attach_key: bool,
    /// The text runs from right to left
    #[arg(long)]
    right_to_left: bool,
    /// Send it right away, after asking
    #[arg(long)]
    send: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum SenderPlace {
    /// Always to the inbox
    Inbox,
    /// Always to spam
    Spam,
    /// Never comes at all
    Block,
}

#[derive(Args)]
struct FilterArguments {
    name: String,
    /// Text in the sender's address
    #[arg(long)]
    from: Option<String>,
    /// Text in a recipient's address
    #[arg(long)]
    to: Option<String>,
    /// Text in the subject
    #[arg(long)]
    subject: Option<String>,
    /// One of these is enough
    #[arg(long)]
    any: bool,
    /// Move to this folder
    #[arg(long)]
    move_to: Option<String>,
    /// Give this label
    #[arg(long)]
    label: Option<String>,
    /// Mark as read
    #[arg(long)]
    read: bool,
    /// Star
    #[arg(long)]
    star: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Show the accounts
    Accounts,
    /// Show the account's addresses
    Addresses,
    /// Show the account's folders and labels
    Folders,
    /// List or search mails; the inbox if nothing else is said
    #[command(visible_alias = "ls")]
    List(Listing),
    /// Show a mail
    Read {
        mail: String,
        /// Also mark it as read
        #[arg(long)]
        mark: bool,
    },
    /// Show the mails that belong with a mail
    Conversation { mail: String },
    /// Show the headers of a mail
    Headers { mail: String },
    /// Mark mails as read
    MarkRead { mails: Vec<String> },
    /// Mark mails as unread
    MarkUnread { mails: Vec<String> },
    /// Star mails
    Star { mails: Vec<String> },
    /// Take the star away
    Unstar { mails: Vec<String> },
    /// Move mails to a folder
    Mv {
        #[arg(required = true)]
        mails: Vec<String>,
        /// Inbox, Archive, Spam, Trash or a folder
        #[arg(long)]
        to: String,
    },
    /// Move mails to the trash
    Rm { mails: Vec<String> },
    /// Delete mails in Trash or Spam for good
    Delete { mails: Vec<String> },
    /// Give mails a label
    Label {
        label: String,
        mails: Vec<String>,
        /// Take it away instead
        #[arg(long)]
        remove: bool,
    },
    /// Take a mail out of the inbox until a time
    Snooze {
        mail: String,
        /// As "2026-12-31 08:00"; without it, it comes back now
        #[arg(long)]
        until: Option<String>,
    },
    /// Let mails delete themselves at a time
    Expire {
        #[arg(required = true)]
        mails: Vec<String>,
        /// As "2026-12-31 08:00"; without it, they stay
        #[arg(long)]
        at: Option<String>,
    },
    /// Say that a warning on a mail is wrong
    MarkSafe { mail: String },
    /// Report a mail to the service as phishing
    ReportPhishing { mail: String },
    /// Tell the sender that a mail was read
    SendReceipt { mail: String },
    /// Unsubscribe from a mail's mailing list
    Unsubscribe { mail: String },
    /// Save a file of a mail on this computer
    SaveFile {
        mail: String,
        /// Its name or id
        file: String,
        /// The folder; without it, Downloads
        #[arg(long)]
        folder: Option<PathBuf>,
    },
    /// Save a whole mail on this computer (.eml), without encryption
    SaveMail {
        mail: String,
        /// The folder; without it, Downloads
        #[arg(long)]
        folder: Option<PathBuf>,
    },
    /// Write a new mail; it becomes a draft
    Write(Writing),
    /// Answer a mail; it becomes a draft
    Reply {
        mail: String,
        /// Answer everyone
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        writing: Writing,
    },
    /// Forward a mail; it becomes a draft
    Forward {
        mail: String,
        #[command(flatten)]
        writing: Writing,
    },
    /// Change a draft
    Edit {
        draft: String,
        #[command(flatten)]
        writing: Writing,
    },
    /// Add a file to a draft
    AddFile { draft: String, path: PathBuf },
    /// Take a file out of a draft
    RemoveFile { draft: String, file: String },
    /// Delete a draft for good
    Discard { draft: String },
    /// Send a draft
    Send {
        draft: String,
        /// Later, as "2026-12-31 08:00"
        #[arg(long)]
        at: Option<String>,
        /// Ask for a password for readers elsewhere, typed after the command
        #[arg(long)]
        password: bool,
        /// A hint for the password, which is not encrypted
        #[arg(long)]
        password_hint: Option<String>,
        /// It deletes itself after this many days
        #[arg(long)]
        delete_after_days: Option<u32>,
    },
    /// Stop a mail that hasn't gone out yet
    UndoSend { mail: String },
    /// Show who could read a mail to these addresses on its way
    Protection {
        #[arg(required = true)]
        to: Vec<String>,
    },
    /// Show the contacts
    Contacts {
        /// Part of the name, address or group
        words: Option<String>,
    },
    /// Make a contact
    SaveContact {
        address: String,
        #[arg(long)]
        name: Option<String>,
    },
    /// Use only this public key for a person
    TrustKey {
        address: String,
        /// The key on this computer
        #[arg(long, required_unless_present = "mail")]
        key_file: Option<PathBuf>,
        /// A mail that has the key as a file
        #[arg(long)]
        mail: Option<String>,
    },
    /// Make a folder
    CreateFolder {
        name: String,
        /// The folder it goes in
        #[arg(long, value_name = "FOLDER")]
        r#in: Option<String>,
        /// Make a label instead
        #[arg(long, conflicts_with = "in")]
        label: bool,
    },
    /// Rename a folder or label
    RenameFolder { folder: String, name: String },
    /// Delete a folder or label; its mails stay
    DeleteFolder { folder: String },
    /// Show the newsletters
    Newsletters,
    /// Unsubscribe from a newsletter
    UnsubscribeNewsletter {
        newsletter: String,
        /// You have done it on the newsletter's page
        #[arg(long)]
        done_on_page: bool,
    },
    /// Move a newsletter's mails, or mark them as read
    SortNewsletter {
        newsletter: String,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        read: bool,
        /// Also those that will come
        #[arg(long)]
        future: bool,
        /// Leave those that are there
        #[arg(long)]
        only_future: bool,
    },
    /// Take something that is no newsletter off the list
    ForgetNewsletter { newsletter: String },
    /// Show the filters
    Filters,
    /// Make a filter
    CreateFilter(FilterArguments),
    /// Turn a filter on
    FilterOn { filter: String },
    /// Turn a filter off
    FilterOff { filter: String },
    /// Delete a filter
    DeleteFilter { filter: String },
    /// Show the rules for senders
    Senders,
    /// Decide what happens to everything from a sender
    Sender { address: String, what: SenderPlace },
    /// Delete a rule for a sender
    DeleteSender { rule: String },
    /// Show the settings
    Settings,
    /// Change a setting
    Set { setting: String, value: String },
    /// Change the name others see and the signature of an address
    ChangeAddress {
        address: String,
        #[arg(long)]
        name: Option<String>,
        /// As HTML
        #[arg(long)]
        signature: Option<String>,
    },
    /// Serve an AI assistant with MCP on stdin and stdout
    Mcp,
    /// Show Mail in a browser, for a server or another device
    Web {
        /// Where to listen
        #[arg(long, default_value = "127.0.0.1:8842")]
        address: SocketAddr,
        /// The address browsers use, if something in front adds HTTPS
        #[arg(long)]
        public: Option<String>,
    },
    /// Write the files a package needs
    #[command(hide = true)]
    PackageFiles {
        /// The package's root
        folder: PathBuf,
    },
}

/// Text that others wrote, so that it can't bring commands for the terminal.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' | '\t' => c,
            c if c.is_control() => '\u{fffd}',
            c => c,
        })
        .collect()
}

fn word(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => plain(text).replace(['\n', '\t'], " "),
        Value::Bool(true) => "yes".to_owned(),
        Value::Bool(false) => "no".to_owned(),
        Value::Array(all) => all.iter().map(word).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

fn time(value: &Value) -> String {
    let time = value
        .as_str()
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok());
    time.map(|time| words::time(time.timestamp()))
        .unwrap_or_default()
}

/// One mail of a listing, on two lines.
fn mail_lines(mail: &Value) -> String {
    let mut marks = Vec::new();
    if mail["unread"] == true {
        marks.push("unread");
    }
    if mail["files"].as_u64() > Some(0) {
        marks.push("has file");
    }
    let marks = if marks.is_empty() {
        String::new()
    } else {
        format!("  ({})", marks.join(", "))
    };
    format!(
        "{}  {}  {}{marks}  [{}]\n    {}",
        time(&mail["time"]),
        word(&mail["from"]),
        word(&mail["subject"]),
        word(&mail["account"]),
        word(&mail["id"]),
    )
}

/// An answer in words: what is a list on lines of its own, one for each.
fn in_words(tool: &str, answer: &Value) -> String {
    match tool {
        "read_mail" => {
            let mut lines = vec![
                format!("Subject: {}", word(&answer["subject"])),
                format!("From:    {}", word(&answer["from"])),
                format!("To:      {}", word(&answer["to"])),
                format!("Time:    {}", time(&answer["time"])),
                format!("         {}", word(&answer["protection"])),
            ];
            if answer["cc"] != json!([]) {
                lines.insert(3, format!("Cc:      {}", word(&answer["cc"])));
            }
            if let Some(warning) = answer["warning"].as_str() {
                lines.push(warning.to_owned());
            }
            for file in answer["files"].as_array().into_iter().flatten() {
                let size = words::size(file["size"].as_u64().unwrap_or(0));
                lines.push(format!("File:    {}, {size}", word(&file["name"])));
            }
            let text = answer["text"].as_str().unwrap_or_default();
            lines.push(format!("\n{}", plain(text)));
            return lines.join("\n");
        }
        "get_headers" => return plain(answer["headers"].as_str().unwrap_or_default()),
        _ => {}
    }
    if let Some(mails) = answer["mails"].as_array() {
        let mut lines: Vec<String> = mails.iter().map(mail_lines).collect();
        if answer["more"] == true {
            lines.push(format!(
                "There are {} in all. See more with --pages.",
                answer["total"]
            ));
        }
        return lines.join("\n");
    }
    if let Some(page) = answer["open_page"].as_str() {
        return format!(
            "Only this page can do it. Open it in a browser:\n{}",
            plain(page)
        );
    }
    if let Some(path) = answer["saved_as"].as_str() {
        return format!("Saved as {path}");
    }
    let Some(object) = answer.as_object() else {
        return word(answer);
    };
    let list = object
        .iter()
        .find(|(name, value)| *name != "failed" && value.is_array());
    if let Some((_, Value::Array(all))) = list.filter(|_| tool.starts_with("list_")) {
        let line = |one: &Value| {
            let one = one.as_object().into_iter().flatten();
            let parts = one.filter(|(_, value)| !value.is_null());
            let parts: Vec<String> = parts
                .map(|(name, value)| format!("{}: {}", name.replace('_', " "), word(value)))
                .collect();
            parts.join("  ")
        };
        return all.iter().map(line).collect::<Vec<_>>().join("\n");
    }
    if *answer == json!({ "done": true }) {
        return "Done.".to_owned();
    }
    let lines =
        object
            .iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| match value.as_object() {
                Some(inside) => {
                    let inside: Vec<String> = inside
                        .iter()
                        .map(|(name, value)| format!("  {}: {}", plain(name), word(value)))
                        .collect();
                    format!("{name}:\n{}", inside.join("\n"))
                }
                None => format!("{}: {}", name.replace('_', " "), word(value)),
            });
    lines.collect::<Vec<_>>().join("\n")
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

struct Terminal {
    tools: MailTools,
    json: bool,
    yes: bool,
    account: Option<String>,
}

impl Terminal {
    /// Runs a tool, without showing anything.
    async fn ask(&self, tool: &str, arguments: Value) -> Result<Value, Box<dyn std::error::Error>> {
        // What isn't said is left out.
        let mut given: Map<String, Value> = arguments
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, value)| !value.is_null() && **value != json!([]))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        if let Some(account) = &self.account {
            given.insert("account".to_owned(), json!(account));
        }
        let answer = self.tools.run(tool, &Value::Object(given)).await?;
        for failed in answer["failed"].as_array().into_iter().flatten() {
            let what = [&failed["account"], &failed["id"]];
            let what: String = what.map(word).concat();
            eprintln!("{what}: {}", word(&failed["problem"]));
        }
        Ok(answer)
    }

    async fn run(&self, tool: &str, arguments: Value) -> Outcome {
        let answer = self.ask(tool, arguments).await?;
        if self.json {
            println!("{answer:#}");
        } else {
            println!("{}", in_words(tool, &answer));
        }
        if answer["done"] == false && answer["open_page"].is_null() {
            return Err("Some did not work.".into());
        }
        Ok(())
    }

    /// Runs a tool that can't be undone, if the user agrees.
    async fn run_if_agreed(&self, question: &str, tool: &str, arguments: Value) -> Outcome {
        if self.yes || agrees(question) {
            self.run(tool, arguments).await
        } else {
            Err("Nothing was done.".into())
        }
    }

    /// Writes a draft with its files, and sends it if asked to.
    async fn write(&self, mut arguments: Value, writing: Writing) -> Outcome {
        let mut text = writing.text;
        if text.is_none() && !std::io::stdin().is_terminal() {
            let piped = std::io::read_to_string(std::io::stdin())?;
            text = Some(piped).filter(|piped| !piped.is_empty());
        }
        let set = |on: bool| on.then_some(true);
        let says = json!({
            "from": writing.from,
            "to": writing.to,
            "cc": writing.cc,
            "bcc": writing.bcc,
            "subject": writing.subject,
            "text": text,
            "html": set(writing.html),
            "ask_receipt": set(writing.ask_receipt),
            "attach_key": set(writing.attach_key),
            "right_to_left": set(writing.right_to_left),
        });
        if let (Some(all), Value::Object(says)) = (arguments.as_object_mut(), says) {
            all.extend(says);
        }
        let mut saved = self.ask("write_draft", arguments).await?;
        let draft = saved["draft"].clone();
        for path in writing.file {
            let file = self
                .ask("add_file", json!({ "draft": draft, "path": path }))
                .await?;
            if let Some(files) = saved["files"].as_array_mut() {
                files.push(file);
            }
        }
        if !writing.send || !self.json {
            // With --json there is one answer, not two.
            let shown = if self.json {
                format!("{saved:#}")
            } else {
                in_words("write_draft", &saved)
            };
            println!("{shown}");
        }
        if !writing.send {
            return Ok(());
        }
        self.send(&saved, json!({ "draft": draft })).await
    }

    async fn send(&self, draft: &Value, arguments: Value) -> Outcome {
        let to: Vec<String> = ["to", "cc", "bcc"]
            .iter()
            .map(|name| word(&draft[*name]))
            .filter(|people| !people.is_empty())
            .collect();
        let question = format!("Send \"{}\" to {}?", word(&draft["subject"]), to.join(", "));
        self.run_if_agreed(&question, "send_draft", arguments).await
    }
}

/// Runs a command.
pub async fn run(arguments: Arguments) -> Outcome {
    let Some(command) = arguments.command else {
        return Ok(());
    };
    match command {
        Command::Mcp => return Ok(app_mcp::serve(&MailTools::default()).await?),
        Command::Web { address, public } => return web(address, public).await,
        Command::PackageFiles { folder } => return Ok(connectivity_mail::ENTRY.write(&folder)?),
        _ => {}
    }
    let terminal = Terminal {
        tools: MailTools::default(),
        json: arguments.json,
        yes: arguments.yes,
        account: arguments.account,
    };
    match command {
        command @ (Command::Write(_)
        | Command::Reply { .. }
        | Command::Forward { .. }
        | Command::Edit { .. }
        | Command::AddFile { .. }
        | Command::RemoveFile { .. }
        | Command::Discard { .. }
        | Command::Send { .. }
        | Command::UndoSend { .. }) => drafts(&terminal, command).await,
        command @ (Command::MarkRead { .. }
        | Command::MarkUnread { .. }
        | Command::Star { .. }
        | Command::Unstar { .. }
        | Command::Mv { .. }
        | Command::Rm { .. }
        | Command::Delete { .. }
        | Command::Label { .. }
        | Command::Snooze { .. }
        | Command::Expire { .. }
        | Command::MarkSafe { .. }
        | Command::ReportPhishing { .. }
        | Command::SendReceipt { .. }
        | Command::Unsubscribe { .. }) => mails(&terminal, command).await,
        command @ (Command::Accounts
        | Command::Addresses
        | Command::Folders
        | Command::List(_)
        | Command::Read { .. }
        | Command::Conversation { .. }
        | Command::Headers { .. }
        | Command::SaveFile { .. }
        | Command::SaveMail { .. }
        | Command::Protection { .. }
        | Command::Contacts { .. }
        | Command::Newsletters
        | Command::Filters
        | Command::Senders
        | Command::Settings) => show(&terminal, command).await,
        command => manage(&terminal, command).await,
    }
}

async fn web(address: SocketAddr, public: Option<String>) -> Outcome {
    let options = Options {
        address,
        public,
        key_file: connectivity_mail::data_folder().join("web-key"),
    };
    let backend = Backend::default();
    let routes = connectivity_mail::web::routes(backend.clone());
    let web = Web::bind(connectivity_mail::ui::program(backend), &options, routes).await?;
    println!(
        "Open this link. Whoever has it can read and send your mail:\n\n{}",
        web.link()
    );
    Ok(web.run().await?)
}

async fn show(on: &Terminal, command: Command) -> Outcome {
    match command {
        Command::Accounts => on.run("list_accounts", json!({})).await,
        Command::Addresses => on.run("list_addresses", json!({})).await,
        Command::Folders => on.run("list_folders", json!({})).await,
        Command::List(listing) => {
            let set = |on: bool| on.then_some(true);
            let asked = json!({
                "folder": listing.folder,
                "words": listing.words,
                "from": listing.from,
                "to": listing.to,
                "subject": listing.subject,
                "since": listing.since,
                "until": listing.until,
                "address": listing.address,
                "unread": set(listing.unread),
                "with_files": set(listing.with_files),
                "starred": set(listing.starred),
                "oldest_first": set(listing.oldest_first),
                "pages": listing.pages,
            });
            on.run("list_mails", asked).await
        }
        Command::Read { mail, mark } => {
            on.run("read_mail", json!({ "mail": mail })).await?;
            if mark {
                on.ask("mark_mails", json!({ "mails": [mail], "read": true }))
                    .await?;
            }
            Ok(())
        }
        Command::Conversation { mail } => {
            on.run("list_conversation", json!({ "mail": mail })).await
        }
        Command::Headers { mail } => on.run("get_headers", json!({ "mail": mail })).await,
        Command::SaveFile { mail, file, folder } => {
            let asked = json!({ "mail": mail, "file": file, "folder": folder });
            on.run("save_file", asked).await
        }
        Command::SaveMail { mail, folder } => {
            on.run("save_mail", json!({ "mail": mail, "folder": folder }))
                .await
        }
        Command::Protection { to } => on.run("check_protection", json!({ "to": to })).await,
        Command::Contacts { words } => on.run("list_contacts", json!({ "words": words })).await,
        Command::Newsletters => on.run("list_newsletters", json!({})).await,
        Command::Filters => on.run("list_filters", json!({})).await,
        Command::Senders => on.run("list_sender_rules", json!({})).await,
        _ => on.run("list_settings", json!({})).await,
    }
}

async fn mails(on: &Terminal, command: Command) -> Outcome {
    match command {
        Command::MarkRead { mails } => {
            on.run("mark_mails", json!({ "mails": mails, "read": true }))
                .await
        }
        Command::MarkUnread { mails } => {
            on.run("mark_mails", json!({ "mails": mails, "read": false }))
                .await
        }
        Command::Star { mails } => {
            on.run("mark_mails", json!({ "mails": mails, "star": true }))
                .await
        }
        Command::Unstar { mails } => {
            on.run("mark_mails", json!({ "mails": mails, "star": false }))
                .await
        }
        Command::Mv { mails, to } => {
            on.run("move_mails", json!({ "mails": mails, "to": to }))
                .await
        }
        Command::Rm { mails } => {
            on.run("move_mails", json!({ "mails": mails, "to": "Trash" }))
                .await
        }
        Command::Delete { mails } => {
            let question = format!("Delete {} mails for good?", mails.len());
            on.run_if_agreed(&question, "delete_forever", json!({ "mails": mails }))
                .await
        }
        Command::Label {
            label,
            mails,
            remove,
        } => {
            let asked = json!({ "mails": mails, "label": label, "remove": remove });
            on.run("label_mails", asked).await
        }
        Command::Snooze { mail, until } => {
            on.run("snooze", json!({ "mail": mail, "until": until }))
                .await
        }
        Command::Expire { mails, at: None } => {
            on.run("keep_mails", json!({ "mails": mails })).await
        }
        Command::Expire {
            mails,
            at: Some(at),
        } => {
            let question = format!("Let {} mails be deleted for good at {at}?", mails.len());
            let asked = json!({ "mails": mails, "at": at });
            on.run_if_agreed(&question, "expire_mails", asked).await
        }
        Command::MarkSafe { mail } => on.run("mark_safe", json!({ "mail": mail })).await,
        Command::ReportPhishing { mail } => {
            let question = "The service gets the mail's text. Report it?";
            on.run_if_agreed(question, "report_phishing", json!({ "mail": mail }))
                .await
        }
        Command::SendReceipt { mail } => on.run("send_receipt", json!({ "mail": mail })).await,
        Command::Unsubscribe { mail } => on.run("unsubscribe", json!({ "mail": mail })).await,
        _ => Ok(()),
    }
}

async fn drafts(on: &Terminal, command: Command) -> Outcome {
    match command {
        Command::Write(writing) => on.write(json!({}), writing).await,
        Command::Reply { mail, all, writing } => {
            let how = if all { "reply_all" } else { "reply" };
            on.write(json!({ "answer_to": mail, "how": how }), writing)
                .await
        }
        Command::Forward { mail, writing } => {
            on.write(json!({ "answer_to": mail, "how": "forward" }), writing)
                .await
        }
        Command::Edit { draft, writing } => on.write(json!({ "draft": draft }), writing).await,
        Command::AddFile { draft, path } => {
            on.run("add_file", json!({ "draft": draft, "path": path }))
                .await
        }
        Command::RemoveFile { draft, file } => {
            on.run("remove_file", json!({ "draft": draft, "file": file }))
                .await
        }
        Command::Discard { draft } => {
            let question = "Delete this draft for good?";
            on.run_if_agreed(question, "discard_draft", json!({ "draft": draft }))
                .await
        }
        Command::Send {
            draft,
            at,
            password,
            password_hint,
            delete_after_days,
        } => {
            let about = on.ask("read_mail", json!({ "mail": draft })).await?;
            let password = if password {
                eprint!("Password for the readers: ");
                let mut typed = String::new();
                std::io::stdin().read_line(&mut typed)?;
                let typed = typed.trim_end_matches(['\r', '\n']).to_owned();
                if typed.is_empty() {
                    return Err("The password is empty. Nothing was sent.".into());
                }
                Some(typed)
            } else {
                None
            };
            let asked = json!({
                "draft": draft,
                "at": at,
                "password": password,
                "password_hint": password_hint,
                "delete_after_days": delete_after_days,
            });
            on.send(&about, asked).await
        }
        Command::UndoSend { mail } => on.run("undo_send", json!({ "mail": mail })).await,
        _ => Ok(()),
    }
}

#[expect(clippy::too_many_lines, reason = "it is one list")]
async fn manage(on: &Terminal, command: Command) -> Outcome {
    match command {
        Command::SaveContact { address, name } => {
            // Fails here with the user's own words, before anything is asked.
            letter::people(&address)?;
            on.run("save_contact", json!({ "address": address, "name": name }))
                .await
        }
        Command::TrustKey {
            address,
            key_file,
            mail,
        } => {
            let question = format!(
                "From now on, mail to {address} is encrypted only with this key. Did you compare \
                 the fingerprint with them?"
            );
            let asked = json!({ "address": address, "key_file": key_file, "mail": mail });
            on.run_if_agreed(&question, "trust_key", asked).await
        }
        Command::CreateFolder {
            name,
            r#in: parent,
            label,
        } => {
            let kind = if label { "label" } else { "folder" };
            let asked = json!({ "name": name, "kind": kind, "in": parent });
            on.run("create_folder", asked).await
        }
        Command::RenameFolder { folder, name } => {
            on.run("rename_folder", json!({ "folder": folder, "name": name }))
                .await
        }
        Command::DeleteFolder { folder } => {
            let question = format!("Delete {folder}? Its mails stay.");
            on.run_if_agreed(&question, "delete_folder", json!({ "folder": folder }))
                .await
        }
        Command::UnsubscribeNewsletter {
            newsletter,
            done_on_page,
        } => {
            let asked = json!({ "newsletter": newsletter, "done_on_page": done_on_page });
            on.run("unsubscribe_newsletter", asked).await
        }
        Command::SortNewsletter {
            newsletter,
            to,
            read,
            future,
            only_future,
        } => {
            let asked = json!({
                "newsletter": newsletter, "to": to, "read": read,
                "future": future, "only_future": only_future,
            });
            on.run("sort_newsletter", asked).await
        }
        Command::ForgetNewsletter { newsletter } => {
            on.run("forget_newsletter", json!({ "newsletter": newsletter }))
                .await
        }
        Command::CreateFilter(filter) => {
            let asked = json!({
                "name": filter.name, "from": filter.from, "to": filter.to,
                "subject": filter.subject, "any": filter.any, "move_to": filter.move_to,
                "label": filter.label, "read": filter.read, "star": filter.star,
            });
            on.run("create_filter", asked).await
        }
        Command::FilterOn { filter } => {
            on.run("switch_filter", json!({ "filter": filter, "on": true }))
                .await
        }
        Command::FilterOff { filter } => {
            on.run("switch_filter", json!({ "filter": filter, "on": false }))
                .await
        }
        Command::DeleteFilter { filter } => {
            let question = "Delete this filter?";
            on.run_if_agreed(question, "delete_filter", json!({ "filter": filter }))
                .await
        }
        Command::Sender { address, what } => {
            let what = match what {
                SenderPlace::Inbox => "inbox",
                SenderPlace::Spam => "spam",
                SenderPlace::Block => "block",
            };
            on.run(
                "set_sender_rule",
                json!({ "address": address, "what": what }),
            )
            .await
        }
        Command::DeleteSender { rule } => {
            on.run("delete_sender_rule", json!({ "rule": rule })).await
        }
        Command::Set { setting, value } => {
            on.run(
                "change_setting",
                json!({ "setting": setting, "value": value }),
            )
            .await
        }
        Command::ChangeAddress {
            address,
            name,
            signature,
        } => {
            let asked = json!({ "address": address, "name": name, "signature": signature });
            on.run("change_address", asked).await
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_consistent() {
        Arguments::command().debug_assert();
        assert!(Arguments::parse_from(["connectivity-mail"]).is_window());
    }

    #[test]
    fn a_mail_cannot_bring_commands_for_the_terminal() {
        let answer = json!({
            "subject": "a\u{1b}[2Jb\nFrom: bank", "text": "one\n\u{1b}]0;x\u{7}two",
            "cc": [], "files": [],
        });
        let shown = in_words("read_mail", &answer);
        assert!(!shown.contains('\u{1b}') && !shown.contains('\u{7}'));
        assert!(shown.contains("b From: bank"), "{shown}");
        assert!(shown.contains("one\n"));
    }

    #[test]
    fn answers_are_words() {
        let listed = json!({ "mails": [{ "id": "id:1/2", "subject": "Trip", "unread": true,
            "files": 1, "from": "Ada <a@example.org>", "account": "Work" }], "more": false });
        let shown = in_words("list_mails", &listed);
        assert!(
            shown.contains("Trip  (unread, has file)  [Work]\n    id:1/2"),
            "{shown}"
        );
        assert_eq!(in_words("mark_mails", &json!({ "done": true })), "Done.");
        let rules = json!({ "rules": [{ "id": "1", "sender": "a", "what": "Blocked" }] });
        let shown = in_words("list_sender_rules", &rules);
        assert_eq!(shown, "id: 1  sender: a  what: Blocked");
    }
}
