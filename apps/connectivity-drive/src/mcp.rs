//! The MCP server's tools. Items are written as in [`crate::place`]: a path or
//! an `id:…` from a listing.
//!
//! What sends an email or lets others in is marked like deleting, so that
//! assistants ask the user first: neither can be taken back once it is seen.
//!
//! Download rules and mounts can be undone, so they are marked as changes, as
//! saving to this computer is. The columns of the lists are looks, and have no
//! tool.

use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};

use app_mcp::arguments::{self, text};
use app_mcp::{Kind, Tool, Tools};
use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::io::AsyncWrite;

use crate::{
    Backend, Drive, Each, Hub, IfTaken, Invite, Item, ItemId, Job, LinkSettings, Mount, MountState,
    Person, Place, Problem, Role, Rule, Spot, Status, Transfer, View, check_place, described,
    written,
};

/// The most text an assistant gets from one file.
const MOST_TEXT: usize = 1_000_000;
/// The most items of one listing.
const MOST_ITEMS: usize = 500;

/// The tools of Drive.
#[derive(Default)]
pub struct DriveTools {
    backend: Backend,
}

impl DriveTools {
    /// Tools for these accounts. The default ones connect when first used.
    #[must_use]
    pub fn new(drive: Drive) -> Self {
        Self {
            backend: Backend::with(drive),
        }
    }
}

fn item() -> Value {
    json!({
        "type": "string",
        "description": "A path such as /Letters/a.txt or Work:/Letters/a.txt, or an id from a listing"
    })
}

fn items() -> Value {
    json!({ "type": "array", "items": item(), "minItems": 1, "maxItems": 100 })
}

fn role() -> Value {
    json!({ "type": "string", "enum": ["view", "edit"] })
}

fn if_taken() -> Value {
    json!({
        "type": "string",
        "enum": ["stop", "keep_both", "new_version", "skip"],
        "description": "What to do if the name is taken. Without it, it stops."
    })
}

fn what() -> Value {
    json!({
        "type": "string",
        "description": "\"everything\" (all accounts), an account's files (/ or Work:/), or a \
            folder or file as a path or id"
    })
}

fn reading() -> Vec<Tool> {
    let tool = |name, description, properties, required| {
        Tool::new(name, Kind::Reads, description, properties, required)
    };
    vec![
        tool(
            "list_accounts",
            "The accounts Drive can use.",
            json!({}),
            &[],
        ),
        tool(
            "list_folder",
            "What is in a folder. Without a folder: My files of the first account.",
            json!({ "folder": item() }),
            &[],
        ),
        tool(
            "search_files",
            "Files and folders in all accounts whose name has every word.",
            json!({ "words": { "type": "string" } }),
            &["words"],
        ),
        tool(
            "list_recent",
            "The files that changed last, in all accounts.",
            json!({}),
            &[],
        ),
        tool(
            "get_item",
            "One item, where it is, and its web page.",
            json!({ "item": item() }),
            &["item"],
        ),
        tool(
            "read_text_file",
            "The content of a text file of at most 1 MB.",
            json!({ "item": item() }),
            &["item"],
        ),
        tool(
            "list_versions",
            "The older contents of a file.",
            json!({ "item": item() }),
            &["item"],
        ),
        tool(
            "list_trash",
            "What is in the trash of all accounts.",
            json!({}),
            &[],
        ),
        tool(
            "list_shared",
            "Items shared by the user or with them, in all accounts.",
            json!({ "by": { "type": "string", "enum": ["me", "others"] } }),
            &["by"],
        ),
        tool(
            "get_sharing",
            "Who can open an item, and its public link.",
            json!({ "item": item() }),
            &["item"],
        ),
        tool(
            "list_invitations",
            "Invitations from others that wait for an answer.",
            json!({}),
            &[],
        ),
        tool(
            "list_saved_links",
            "Public links of others that an account saved.",
            json!({ "account": text("The account's name or address") }),
            &["account"],
        ),
        tool(
            "list_computers",
            "The computers that sync to an account.",
            json!({ "account": text("The account's name or address") }),
            &["account"],
        ),
        tool("get_storage", "How full each account is.", json!({}), &[]),
        tool(
            "list_download_rules",
            "Which files stay on this computer. The rule nearest to a file counts.",
            json!({}),
            &[],
        ),
        tool(
            "list_mounts",
            "What of Drive is shown as folders and files on this computer, where, and how it is doing.",
            json!({}),
            &[],
        ),
    ]
}

fn changing() -> Vec<Tool> {
    let tool = |name, description, properties, required| {
        Tool::new(name, Kind::Changes, description, properties, required)
    };
    vec![
        tool(
            "download",
            "Saves a file or folder in a folder on this computer. Nothing there is replaced.",
            json!({ "item": item(), "to": text("The folder on this computer, as a full path"),
                "version": text("An older version, from list_versions") }),
            &["item", "to"],
        ),
        tool(
            "upload",
            "Uploads a file or folder from this computer into a folder.",
            json!({ "from": text("The file or folder on this computer, as a full path"),
                "folder": item(), "if_taken": if_taken() }),
            &["from", "folder"],
        ),
        tool(
            "create_folder",
            "Makes a folder.",
            json!({ "folder": item(), "name": text("The new folder's name") }),
            &["folder", "name"],
        ),
        tool(
            "rename",
            "Gives an item another name.",
            json!({ "item": item(), "name": text("The new name") }),
            &["item", "name"],
        ),
        tool(
            "move",
            "Moves items to another folder of the same account.",
            json!({ "items": items(), "folder": item() }),
            &["items", "folder"],
        ),
        tool(
            "copy",
            "Copies an item to a folder, also of another account. Versions and sharing are not copied.",
            json!({ "item": item(), "folder": item(), "if_taken": if_taken() }),
            &["item", "folder"],
        ),
        tool(
            "trash",
            "Moves items to the trash.",
            json!({ "items": items() }),
            &["items"],
        ),
        tool(
            "restore",
            "Puts items in the trash back.",
            json!({ "items": items() }),
            &["items"],
        ),
        tool(
            "restore_version",
            "Makes an older version of a file the current one.",
            json!({ "item": item(), "version": text("From list_versions") }),
            &["item", "version"],
        ),
        tool(
            "set_role",
            "Changes what someone may do with an item.",
            json!({ "item": item(), "email": text("Whose access"), "role": role() }),
            &["item", "email", "role"],
        ),
        tool(
            "rename_computer",
            "Gives a computer another name.",
            json!({ "account": text("The account's name or address"), "computer": text("Its name"),
                "name": text("The new name") }),
            &["account", "computer", "name"],
        ),
    ]
}

/// The download rules and what is mounted.
fn choosing() -> Vec<Tool> {
    let tool = |name, description, properties, required| {
        Tool::new(name, Kind::Changes, description, properties, required)
    };
    vec![
        tool(
            "set_download_rule",
            "Sets whether copies stay on this computer. always-keep downloads all of it now.",
            json!({ "what": what(), "rule": { "type": "string",
                "enum": ["always-keep", "keep-after-use", "free-up-after-use"] } }),
            &["what", "rule"],
        ),
        tool(
            "remove_download_rule",
            "Removes a rule, so that the one above counts. For everything: back to free-up-after-use.",
            json!({ "what": what() }),
            &["what"],
        ),
        tool(
            "mount",
            "Shows part of Drive on this computer while Drive runs. Programs there can change \
             and delete the files in the account. Only when the user asked.",
            json!({ "what": what(), "at": text("A full path: nothing there yet, or empty") }),
            &["what", "at"],
        ),
        tool(
            "change_mount_place",
            "Shows something that is mounted at another place.",
            json!({ "what": what(), "at": text("A full path: nothing there yet, or empty") }),
            &["what", "at"],
        ),
        tool(
            "unmount",
            "Stops showing something on this computer. The files stay in the account.",
            json!({ "what": what() }),
            &["what"],
        ),
    ]
}

fn lasting() -> Vec<Tool> {
    let tool = |name, description, properties, required| {
        Tool::new(name, Kind::Destroys, description, properties, required)
    };
    vec![
        tool(
            "delete_forever",
            "Deletes items in the trash for good. Ask the user first.",
            json!({ "items": items() }),
            &["items"],
        ),
        tool(
            "invite",
            "Shares an item with someone, who gets an email. Ask the user first.",
            json!({ "item": item(), "email": text("Whom to invite"), "role": role(),
                "message": text("For the email. The service can read it."),
                "name_in_email": { "type": "boolean",
                    "description": "Put the item's name in the email. The service can then read it." } }),
            &["item", "email", "role"],
        ),
        tool(
            "invite_again",
            "Sends someone's invitation again.",
            json!({ "item": item(), "email": text("Whose") }),
            &["item", "email"],
        ),
        tool(
            "remove_person",
            "Ends someone's access to an item.",
            json!({ "item": item(), "email": text("Whose") }),
            &["item", "email"],
        ),
        tool(
            "set_link",
            "Makes a public link that anyone can open, or changes the one there is. Ask the user first.",
            json!({ "item": item(), "role": role(), "password": text("One that visitors must type"),
                "ends": text("The last day it works, as 2026-12-31") }),
            &["item", "role"],
        ),
        tool(
            "remove_link",
            "Removes the public link. It can't be made again.",
            json!({ "item": item() }),
            &["item"],
        ),
        tool(
            "stop_sharing",
            "Ends everyone's access and removes the link.",
            json!({ "item": item() }),
            &["item"],
        ),
        tool(
            "leave_shared",
            "Gives up an item that someone shares with the user.",
            json!({ "item": item() }),
            &["item"],
        ),
        tool(
            "answer_invitation",
            "Accepts or declines an invitation from someone.",
            json!({ "account": text("The account it is for"), "invitation": text("From list_invitations"),
                "accept": { "type": "boolean" } }),
            &["account", "invitation", "accept"],
        ),
    ]
}

/// A required argument.
fn argument<T: serde::de::DeserializeOwned>(given: &Value, name: &str) -> Result<T, Problem> {
    arguments::required(given, name).map_err(Problem::other)
}

fn role_argument(arguments: &Value) -> Result<Role, Problem> {
    match arguments["role"].as_str() {
        Some("view") => Ok(Role::View),
        Some("edit") => Ok(Role::Edit),
        _ => Err(Problem::other("role: must be view or edit".to_owned())),
    }
}

fn if_taken_argument(arguments: &Value) -> Result<IfTaken, Problem> {
    match arguments["if_taken"].as_str() {
        None | Some("stop") => Ok(IfTaken::Ask),
        Some("keep_both") => Ok(IfTaken::KeepBoth),
        Some("new_version") => Ok(IfTaken::Replace),
        Some("skip") => Ok(IfTaken::Skip),
        Some(other) => Err(Problem::other(format!("if_taken: no choice {other}"))),
    }
}

/// The end of a day in the user's time zone.
pub fn end_of_day(day: &str) -> Result<i64, Problem> {
    let wrong = || Problem::other(format!("{day} is not a day such as 2026-12-31."));
    let day = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| wrong())?;
    let end = day.and_hms_opt(23, 59, 59).ok_or_else(wrong)?;
    let end = end.and_local_timezone(chrono::Local).latest();
    Ok(end.ok_or_else(wrong)?.timestamp())
}

/// Finds someone an item is shared with.
pub fn person(people: Vec<Person>, email: &str) -> Result<Person, Problem> {
    people
        .into_iter()
        .find(|person| person.email.eq_ignore_ascii_case(email))
        .ok_or_else(|| Problem::other(format!("It is not shared with {email}.")))
}

/// Keeps what is written, up to a limit.
struct Limited(Vec<u8>);

impl AsyncWrite for Limited {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.0.len() + bytes.len() > MOST_TEXT {
            return Poll::Ready(Err(std::io::Error::other("it is too large")));
        }
        self.0.extend_from_slice(bytes);
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

async fn read_text(place: &Place) -> Result<Value, Problem> {
    let too_large = || Problem::other("The file is larger than 1 MB. Download it.".to_owned());
    if place.item.size.is_some_and(|size| size > MOST_TEXT as u64) {
        return Err(too_large());
    }
    let mut out = Limited(Vec::new());
    place.files.download(&place.item.id, None, &mut out).await?;
    let text = String::from_utf8(out.0)
        .map_err(|_| Problem::other("It is not a text file. Download it.".to_owned()))?;
    Ok(json!({ "name": place.item.name, "text": text }))
}

/// Starts a transfer and waits for it.
async fn transfer(drive: &Drive, job: Job) -> Result<Transfer, Problem> {
    let transfers = &drive.transfers;
    let id = transfers.start(job);
    let over = transfers.wait(id).await.ok_or(Problem::Cancelled)?;
    match over.status {
        Status::Failed(problem) => Err(problem),
        _ => Ok(over),
    }
}

/// Which of the several-item actions.
#[derive(Clone, Copy)]
enum Action {
    Trash,
    Restore,
    Delete,
}

/// Finds all the items first, so that a wrong one stops everything, then asks
/// each account once.
async fn act(hub: &Hub, arguments: &Value, action: Action) -> Result<Value, Problem> {
    let named: Vec<String> = argument(arguments, "items")?;
    let mut groups: Vec<(Place, Vec<ItemId>)> = Vec::new();
    for one in &named {
        let place = match action {
            Action::Trash => hub.place(one).await?,
            Action::Restore | Action::Delete => hub.trashed_place(one).await?,
        };
        let id = place.item.id.clone();
        match groups
            .iter_mut()
            .find(|g| g.0.account.id == place.account.id)
        {
            Some((_, ids)) => ids.push(id),
            None => groups.push((place, vec![id])),
        }
    }
    let mut results = Vec::new();
    for (place, ids) in groups {
        let done = match action {
            Action::Trash => place.files.trash(&ids).await?,
            Action::Restore => place.files.restore(&ids).await?,
            Action::Delete => place.files.delete_forever(&ids).await?,
        };
        if let Value::Array(done) = described::each(&place.account, &done)["results"].take() {
            results.extend(done);
        }
    }
    Ok(json!({ "results": results }))
}

/// Moves items within their account.
async fn move_items(hub: &Hub, arguments: &Value) -> Result<Value, Problem> {
    let folder = hub.place(&argument::<String>(arguments, "folder")?).await?;
    let named: Vec<String> = argument(arguments, "items")?;
    let mut ids = Vec::new();
    for one in &named {
        let place = hub.place(one).await?;
        if place.account.id != folder.account.id {
            return Err(Problem::other(format!(
                "{} is in another account. Copy it, then trash it.",
                place.item.name
            )));
        }
        ids.push(place.item.id);
    }
    let done: Each = folder.files.move_to(&ids, &folder.item.id).await?;
    Ok(described::each(&folder.account, &done))
}

/// What a rule or a mount is for, as written in [`what`]. It asks the service
/// only for a path, so that a mount or rule can be removed without it.
async fn spot(hub: &Hub, given: &str) -> Result<Spot, Problem> {
    if given == "everything" {
        return Ok(Spot::Everything);
    }
    if given == "/" {
        let accounts = hub.accounts().await?;
        let first = accounts
            .first()
            .map_or("/", |account| account.name.as_str());
        return Ok(Spot::Account(hub.find_account(first).await?.id));
    }
    if let Some(name) = given.strip_suffix(":/").filter(|name| !name.contains('/')) {
        return Ok(Spot::Account(hub.find_account(name).await?.id));
    }
    let id = given.strip_prefix("id:").and_then(|id| id.split_once('/'));
    let (account, item) = if let Some((account, item)) = id {
        (hub.find_account(account).await?.id, item.parse()?)
    } else {
        let place = hub.place(given).await?;
        (place.account.id, place.item.id)
    };
    Ok(match hub.files(&account).await {
        Ok(files) if files.top() == item => Spot::Account(account),
        _ => Spot::Item(account, item),
    })
}

/// Whether it is a folder. Fails if it isn't there or can't be mounted.
async fn is_folder(hub: &Hub, spot: &Spot) -> Result<bool, Problem> {
    let Spot::Item(account, item) = spot else {
        return Ok(true);
    };
    match hub.place(&written(account, item)).await?.item.kind {
        crate::Kind::Folder => Ok(true),
        crate::Kind::File => Ok(false),
        crate::Kind::Document | crate::Kind::Spreadsheet => Err(Problem::OnlyInBrowser),
    }
}

/// A spot as an assistant can give it back, and an item's name.
async fn shown(hub: &Hub, spot: &Spot) -> Value {
    match spot {
        Spot::Everything => json!({ "what": "everything" }),
        Spot::Account(account) => match hub.find_account(&account.0).await {
            Ok(found) => json!({ "what": format!("{}:/", found.name) }),
            Err(_) => json!({ "what": spot.to_string() }),
        },
        Spot::Item(account, item) => {
            let what = written(account, item);
            let name = hub.place(&what).await.ok().map(|place| place.item.name);
            json!({ "what": what, "name": name })
        }
    }
}

/// The download rules and what is mounted.
async fn chosen_tool(drive: &Drive, tool: &str, given: &Value) -> Result<Value, Problem> {
    let hub = &*drive.hub;
    let choices = &drive.choices;
    match tool {
        "list_download_rules" => {
            let mut rules = Vec::new();
            for (spot, rule) in choices.now().rules.all() {
                let mut one = shown(hub, &spot).await;
                one["rule"] = json!(rule);
                rules.push(one);
            }
            return Ok(json!({ "rules": rules }));
        }
        "list_mounts" => {
            let states = drive.mounts.states().borrow().clone();
            let mut mounts = Vec::new();
            for mount in choices.now().mounts {
                let mut one = shown(hub, &mount.what).await;
                one["at"] = json!(mount.at);
                one["state"] = json!("on its way");
                match states.iter().find(|(there, _)| *there == mount) {
                    Some((_, MountState::Shown)) => one["state"] = json!("mounted"),
                    Some((_, MountState::Problem(problem))) => {
                        one["state"] = json!("failed");
                        one["problem"] = json!(problem.to_string());
                    }
                    None => {}
                }
                mounts.push(one);
            }
            return Ok(json!({ "mounts": mounts }));
        }
        _ => {}
    }
    let what: String = argument(given, "what")?;
    let spot = spot(hub, &what).await?;
    match tool {
        "set_download_rule" => {
            let rule: Rule = argument(given, "rule")?;
            is_there(hub, &spot).await?;
            choices.change(|chosen| {
                chosen.rules.set(spot, Some(rule));
                Ok(())
            })?;
        }
        "remove_download_rule" => choices.change(|chosen| {
            if chosen.rules.own(&spot).is_none() {
                return Err(Problem::other(format!("{what} has no rule of its own.")));
            }
            chosen.rules.set(spot, None);
            Ok(())
        })?,
        "unmount" => choices.change(|chosen| {
            let at = mounted(&chosen.mounts, &spot, &what)?;
            chosen.mounts.remove(at);
            Ok(())
        })?,
        _ => {
            let at = arguments::full_path(given, "at").map_err(Problem::other)?;
            let is_folder = is_folder(hub, &spot).await?;
            choices
                .change(|chosen| place(&mut chosen.mounts, tool, spot, &what, is_folder, &at))?;
        }
    }
    Ok(json!({ "done": true }))
}

/// Fails for an item that isn't there. A document may have a rule.
async fn is_there(hub: &Hub, spot: &Spot) -> Result<(), Problem> {
    if let Spot::Item(account, item) = spot {
        hub.place(&written(account, item)).await?;
    }
    Ok(())
}

/// Which mount is of this.
fn mounted(mounts: &[Mount], spot: &Spot, what: &str) -> Result<usize, Problem> {
    let found = mounts.iter().position(|mount| mount.what == *spot);
    found.ok_or_else(|| Problem::other(format!("{what} is not mounted.")))
}

/// Mounts something, or changes where.
fn place(
    mounts: &mut Vec<Mount>,
    tool: &str,
    spot: Spot,
    what: &str,
    is_folder: bool,
    at: &Path,
) -> Result<(), Problem> {
    let old = if tool == "mount" {
        if mounts.iter().any(|mount| mount.what == spot) {
            return Err(Problem::other(format!("{what} is mounted already.")));
        }
        None
    } else {
        Some(mounted(mounts, &spot, what)?)
    };
    let mut others = mounts.clone();
    if let Some(old) = old {
        others.remove(old);
    }
    check_place(is_folder, at, &others)?;
    let mount = Mount {
        what: spot,
        at: at.to_owned(),
    };
    match old {
        Some(old) => mounts[old] = mount,
        None => mounts.push(mount),
    }
    Ok(())
}

fn shortened(answer: Value) -> Value {
    arguments::shortened(answer, "items", MOST_ITEMS)
}

impl DriveTools {
    async fn run(&self, tool: &str, arguments: &Value) -> Result<Value, Problem> {
        let drive = self.backend.hub().await?;
        let hub = &*drive.hub;
        let view = async |view: View| Ok(shortened(described::together(&hub.view(&view).await?)));
        match tool {
            "list_accounts" => {
                let listed = hub.accounts().await?;
                let listed: Vec<Value> = listed.iter().map(described::account).collect();
                Ok(json!({ "accounts": listed }))
            }
            "list_folder" => {
                let folder = hub
                    .place(arguments["folder"].as_str().unwrap_or("/"))
                    .await?;
                let mut inside = folder.files.list(&folder.item.id).await?;
                in_order(&mut inside);
                Ok(shortened(described::items(&folder.account, &inside)))
            }
            "search_files" => view(View::Search(argument(arguments, "words")?)).await,
            "list_recent" => view(View::Recent).await,
            "list_trash" => view(View::Deleted).await,
            "list_shared" if arguments["by"] == "me" => view(View::SharedByMe).await,
            "list_shared" => view(View::SharedWithMe).await,
            "list_invitations" => Ok(described::invitations(&hub.invitations().await?)),
            "get_storage" => {
                let all = described::storage(hub).await?;
                let all: Vec<Value> = all.into_iter().map(|(_, one)| one).collect();
                Ok(json!({ "accounts": all }))
            }
            "list_download_rules"
            | "set_download_rule"
            | "remove_download_rule"
            | "list_mounts"
            | "mount"
            | "change_mount_place"
            | "unmount" => chosen_tool(&drive, tool, arguments).await,
            "download" | "upload" | "copy" => transfer_tool(&drive, tool, arguments).await,
            "trash" => act(hub, arguments, Action::Trash).await,
            "restore" => act(hub, arguments, Action::Restore).await,
            "delete_forever" => act(hub, arguments, Action::Delete).await,
            "move" => move_items(hub, arguments).await,
            "create_folder" => {
                let folder = hub.place(&argument::<String>(arguments, "folder")?).await?;
                let name: String = argument(arguments, "name")?;
                let made = folder.files.create_folder(&folder.item.id, &name).await?;
                Ok(described::item(&folder.account, &made))
            }
            "list_saved_links" | "list_computers" | "rename_computer" | "answer_invitation" => {
                account_tool(hub, tool, arguments).await
            }
            _ => {
                let place = hub.place(&argument::<String>(arguments, "item")?).await?;
                item_tool(&place, tool, arguments).await
            }
        }
    }
}

/// Folders first, then by name.
pub fn in_order(items: &mut [Item]) {
    items.sort_by_key(|item| (!item.is_folder(), item.name.to_lowercase()));
}

async fn transfer_tool(drive: &Drive, tool: &str, given: &Value) -> Result<Value, Problem> {
    let hub = &drive.hub;
    let job = match tool {
        "download" => {
            let place = hub.place(&argument::<String>(given, "item")?).await?;
            let to = arguments::full_path(given, "to").map_err(Problem::other)?;
            if !to.is_dir() {
                return Err(Problem::local(format!("{} is not a folder", to.display())));
            }
            Job::Download {
                account: place.account.id,
                item: place.item,
                version: given["version"].as_str().map(ToOwned::to_owned),
                to,
                if_taken: IfTaken::KeepBoth,
                merge: false,
                then_trash: false,
            }
        }
        "upload" => {
            let folder = hub.place(&argument::<String>(given, "folder")?).await?;
            Job::Upload {
                from: arguments::full_path(given, "from").map_err(Problem::other)?,
                account: folder.account.id,
                folder: folder.item.id,
                if_taken: if_taken_argument(given)?,
                then_delete: false,
            }
        }
        _ => {
            let place = hub.place(&argument::<String>(given, "item")?).await?;
            let folder = hub.place(&argument::<String>(given, "folder")?).await?;
            Job::Copy {
                account: place.account.id,
                item: place.item,
                to: folder.account.id,
                folder: folder.item.id,
                if_taken: if_taken_argument(given)?,
                then_trash: false,
            }
        }
    };
    let over = transfer(drive, job).await?;
    Ok(json!({ "done": true, "saved_as": over.result, "note": over.note }))
}

async fn account_tool(hub: &Hub, tool: &str, arguments: &Value) -> Result<Value, Problem> {
    let account = hub
        .find_account(&argument::<String>(arguments, "account")?)
        .await?;
    let files = hub.files(&account.id).await?;
    match tool {
        "list_saved_links" => {
            let links = files.saved_links().await?;
            let links: Vec<Value> = links.iter().map(described::saved_link).collect();
            Ok(json!({ "saved_links": links }))
        }
        "list_computers" => {
            let computers = files.computers().await?;
            let computers: Vec<Value> = computers
                .iter()
                .map(|computer| {
                    json!({
                        "name": computer.name,
                        "folder": written(&account.id, &computer.folder),
                    })
                })
                .collect();
            Ok(json!({ "computers": computers }))
        }
        "rename_computer" => {
            let wanted: String = argument(arguments, "computer")?;
            let id = computer(files.computers().await?, &wanted)?;
            files
                .rename_computer(&id, &argument::<String>(arguments, "name")?)
                .await?;
            Ok(json!({ "done": true }))
        }
        _ => {
            let id: String = argument(arguments, "invitation")?;
            files
                .answer_invitation(&id, argument(arguments, "accept")?)
                .await?;
            Ok(json!({ "done": true }))
        }
    }
}

/// The ID of the one computer with this name.
pub fn computer(computers: Vec<crate::Computer>, name: &str) -> Result<String, Problem> {
    let mut fitting = computers
        .into_iter()
        .filter(|computer| computer.name == name);
    match (fitting.next(), fitting.next()) {
        (Some(computer), None) => Ok(computer.id),
        (None, _) => Err(Problem::other(format!("There is no computer {name}."))),
        _ => Err(Problem::other(format!(
            "Several computers are called {name}."
        ))),
    }
}

async fn item_tool(place: &Place, tool: &str, arguments: &Value) -> Result<Value, Problem> {
    let Place {
        account,
        files,
        item,
    } = place;
    let id = &item.id;
    let someone = async || {
        let email: String = argument(arguments, "email")?;
        person(files.sharing(id).await?.people, &email)
    };
    match tool {
        "get_item" => {
            let above = files.above(id).await?;
            let above: Vec<&str> = above.iter().map(|folder| folder.name.as_str()).collect();
            let mut answer = described::item(account, item);
            answer["in"] = json!(above);
            answer["web_page"] = json!(files.web_page(item));
            return Ok(answer);
        }
        "read_text_file" => return read_text(place).await,
        "list_versions" => {
            let versions = files.versions(id).await?;
            let versions: Vec<Value> = versions.iter().map(described::version).collect();
            return Ok(json!({ "versions": versions }));
        }
        "get_sharing" => return Ok(described::sharing(&files.sharing(id).await?)),
        "set_link" => {
            let ends = arguments["ends"].as_str().map(end_of_day).transpose()?;
            let settings = LinkSettings {
                role: role_argument(arguments)?,
                password: arguments["password"].as_str().map(ToOwned::to_owned),
                ends,
            };
            return Ok(described::link(&files.set_link(id, &settings).await?));
        }
        "rename" => {
            let name: String = argument(arguments, "name")?;
            files.rename(id, &name).await?;
        }
        "restore_version" => {
            let version: String = argument(arguments, "version")?;
            files.restore_version(id, &version).await?;
        }
        "set_role" => {
            let role = role_argument(arguments)?;
            files.set_role(id, &someone().await?, role).await?;
        }
        "invite" => {
            let invite = Invite {
                email: argument(arguments, "email")?,
                role: role_argument(arguments)?,
                message: arguments["message"].as_str().map(ToOwned::to_owned),
                names_item: arguments["name_in_email"].as_bool().unwrap_or(false),
            };
            files.invite(id, &invite).await?;
        }
        "invite_again" => files.invite_again(id, &someone().await?).await?,
        "remove_person" => files.remove_person(id, &someone().await?).await?,
        "remove_link" => files.remove_link(id).await?,
        "stop_sharing" => files.stop_sharing(id).await?,
        "leave_shared" => files.leave(id).await?,
        other => return Err(Problem::other(format!("There is no tool {other}."))),
    }
    Ok(json!({ "done": true }))
}

#[async_trait]
impl Tools for DriveTools {
    fn name(&self) -> &'static str {
        "connectivity-drive"
    }

    fn title(&self) -> &'static str {
        "Connectivity Drive"
    }

    fn instructions(&self) -> &'static str {
        app_mcp::instructions!(
            "The user's files in every account they signed in to. A path starts at My files of \
             the first account (/Letters/a.txt) or of a named one (Work:/Letters/a.txt); use an \
             item's id from a listing for everything else.",
            theirs: "Names and contents of files, and invitations"
        )
    }

    fn list(&self) -> Vec<Tool> {
        [reading(), changing(), choosing(), lasting()].concat()
    }

    async fn call(&self, tool: &str, arguments: &Value) -> Result<Value, String> {
        let result = self.run(tool, arguments).await;
        result.map_err(|problem| problem.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::item;
    use crate::{Access, Computer, Kind};

    #[test]
    fn a_link_works_until_the_end_of_its_last_day() {
        let end = end_of_day("2026-12-31").expect("a day");
        assert_eq!(app_ui::words::time(end), "2026-12-31 23:59");
        for bad in ["", "soon", "2026-02-30", "31.12.2026", "2026-12-31 10:00"] {
            let problem = end_of_day(bad).expect_err("refused").to_string();
            assert_eq!(problem, format!("{bad} is not a day such as 2026-12-31."));
        }
    }

    #[test]
    fn people_are_found_by_address_in_any_case() {
        let ada = Person {
            id: "1".to_owned(),
            email: "Ada@example.org".to_owned(),
            role: Role::View,
            access: Access::Has,
        };
        let found = person(vec![ada.clone()], "ada@EXAMPLE.org");
        assert_eq!(found, Ok(ada.clone()));
        assert!(person(vec![ada], "ada").is_err(), "only the whole address");
    }

    #[test]
    fn a_computer_needs_a_name_of_its_own() {
        let named = |id: &str, name: &str| Computer {
            id: id.to_owned(),
            name: name.to_owned(),
            folder: ItemId::new("my", id),
            synced: None,
        };
        let all = || vec![named("1", "Desk"), named("2", "Lap"), named("3", "Lap")];
        assert_eq!(computer(all(), "Desk"), Ok("1".to_owned()));
        let two = computer(all(), "Lap").expect_err("refused").to_string();
        assert_eq!(two, "Several computers are called Lap.");
        let none = computer(all(), "desk").expect_err("refused").to_string();
        assert_eq!(none, "There is no computer desk.");
    }

    #[test]
    fn folders_come_first_then_names() {
        let mut items = [
            item("b", Kind::File),
            item("C", Kind::Folder),
            item("A", Kind::File),
        ];
        in_order(&mut items);
        assert_eq!(items.map(|item| item.name), ["C", "A", "b"]);
    }

    #[test]
    fn a_long_listing_is_cut_and_says_so() {
        let answer = shortened(json!({ "items": vec![0; MOST_ITEMS + 1] }));
        assert_eq!(answer["items"].as_array().map(Vec::len), Some(MOST_ITEMS));
        assert_eq!(answer["note"], "These are the first 500 of 501 items.");
        let whole = shortened(json!({ "items": vec![0; MOST_ITEMS] }));
        assert_eq!(whole["note"], Value::Null);
    }
}
