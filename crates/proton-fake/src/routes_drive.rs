//! Share, volume, events, listing and changes.

use serde_json::{Value, json};

use crate::request::{
    Reply, Req, error, error_with, hex_hash, nullable_string, ok, ok_many, optional_string, string,
    strings,
};
use crate::state::{Link, State};

/// Most thumbnails per call.
const THUMBNAILS_MAX: usize = 30;
/// Event page size.
const EVENTS_PAGE: usize = 50;
/// Most links per details call.
const DETAILS_MAX: usize = 100;
/// Most links per trash/restore/delete call.
const MULTI_MAX: usize = 100;
/// Most links per move.
const MOVE_MAX: usize = 150;

/// Routes the drive calls; `None` if the path isn't one of them.
pub(crate) fn dispatch(state: &mut State, req: &Req, method: &str, path: &[&str]) -> Option<Reply> {
    let volume_ok = |vol: &str, state: &State| state.has_volume(vol);
    Some(match (method, path) {
        ("GET", ["drive", "v2", "shares", "my-files"]) => my_files(state),
        ("GET", ["drive", "volumes", vol]) if volume_ok(vol, state) => volume(state),
        ("GET", ["drive", "volumes", vol, "events", "latest"]) if volume_ok(vol, state) => {
            ok(json!({ "EventID": state.latest_event_id() }))
        }
        ("GET", ["drive", "v2", "volumes", vol, "events", cursor]) if volume_ok(vol, state) => {
            events(state, vol, cursor)
        }
        ("GET", ["drive", "v2", "volumes", vol, "folders", link, "children"])
            if volume_ok(vol, state) =>
        {
            children(state, req, link)
        }
        ("POST", ["drive", "v2", "volumes", vol, "links"]) if volume_ok(vol, state) => {
            details(state, req)
        }
        (
            "POST",
            [
                "drive",
                "v2",
                "volumes",
                vol,
                "links",
                folder,
                "checkAvailableHashes",
            ],
        ) if volume_ok(vol, state) => check_hashes(state, req, folder),
        ("GET", ["drive", "v2", "volumes", vol, "trash"]) if volume_ok(vol, state) => {
            trash(state, vol, req)
        }
        ("POST", ["drive", "v2", "volumes", vol, "folders"]) if volume_ok(vol, state) => {
            create_folder(state, req)
        }
        ("PUT", ["drive", "v2", "volumes", vol, "links", link, "rename"])
            if volume_ok(vol, state) =>
        {
            rename(state, req, link)
        }
        ("PUT", ["drive", "volumes", vol, "links", "move-multiple"]) if volume_ok(vol, state) => {
            move_multiple(state, req)
        }
        // Proton's own description: "Copy a single file to a volume".
        ("POST", ["drive", "volumes", vol, "links", link, "copy"]) if volume_ok(vol, state) => {
            copy_link(state, req, link)
        }
        ("POST", ["drive", "v2", "volumes", vol, "trash_multiple"]) if volume_ok(vol, state) => {
            multi(state, req, Multi::Trash)
        }
        ("PUT", ["drive", "v2", "volumes", vol, "trash", "restore_multiple"])
            if volume_ok(vol, state) =>
        {
            multi(state, req, Multi::Restore)
        }
        ("POST", ["drive", "v2", "volumes", vol, "delete_multiple"]) if volume_ok(vol, state) => {
            multi(state, req, Multi::DeleteDraft)
        }
        ("POST", ["drive", "v2", "volumes", vol, "trash", "delete_multiple"])
            if volume_ok(vol, state) =>
        {
            multi(state, req, Multi::DeleteTrashed)
        }
        ("GET", ["drive", "devices"]) => {
            let devices: Vec<Value> = state.computers.iter().map(|c| c.device.clone()).collect();
            ok(json!({ "Devices": devices }))
        }
        (_, ["drive", "devices", id]) if matches!(method, "PUT" | "DELETE") => {
            change_computer(state, req, id)
        }
        ("GET", ["drive", "shares", id]) => {
            match state.computers.iter().find(|c| c.share["ShareID"] == *id) {
                Some(computer) => ok(computer.share.clone()),
                None => error(422, 2501, "Share not found"),
            }
        }
        ("POST", ["drive", "volumes", vol, "thumbnails"]) if volume_ok(vol, state) => {
            locate_thumbnails(state, req)
        }
        // The call Connectivity never makes: it would also delete what was
        // trashed after the user looked. Answer, but loudly.
        ("DELETE", ["drive", "volumes", _, "trash"]) => {
            error(418, 2011, "Connectivity deletes trashed items by ID only")
        }
        _ => return None,
    })
}

/// Clears a computer's unencrypted name, or removes it with its folders.
fn change_computer(state: &mut State, req: &Req, id: &str) -> Reply {
    let mut computers = state.computers.iter();
    let Some(at) = computers.position(|c| c.device["Device"]["DeviceID"] == *id) else {
        return error(422, 2501, "Device not found");
    };
    if req.method == "DELETE" {
        let computer = state.computers.remove(at);
        state.delete_tree(computer.share["LinkID"].as_str().unwrap_or_default());
        return ok(json!({}));
    }
    match req.json().map(|body| &body["Share"]["Name"]) {
        Ok(Value::String(name)) => {
            state.computers[at].device["Share"]["Name"] = json!(name);
            ok(json!({}))
        }
        Ok(_) => error(422, 2001, "Share.Name must be a string"),
        Err(reply) => reply,
    }
}

fn locate_thumbnails(state: &State, req: &Req) -> Reply {
    let ids = match req.json().and_then(|b| strings(b, "ThumbnailIDs")) {
        Ok(ids) if ids.len() <= THUMBNAILS_MAX => ids,
        Ok(_) => return error(422, 2001, "Too many ThumbnailIDs"),
        Err(reply) => return reply,
    };
    let (found, gone): (Vec<_>, Vec<_>) = ids
        .into_iter()
        .partition(|id| state.thumbnails.contains_key(id));
    let found: Vec<Value> = found
        .into_iter()
        .map(|id| {
            json!({
                "ThumbnailID": id, "Token": id,
                "BareURL": format!("{}storage/{id}", state.base_url),
            })
        })
        .collect();
    let gone: Vec<Value> = gone
        .into_iter()
        .map(|id| json!({ "ThumbnailID": id, "Error": "Not found", "Code": 2501 }))
        .collect();
    ok(json!({ "Thumbnails": found, "Errors": gone }))
}

fn my_files(state: &State) -> Reply {
    let root = state
        .details(&state.root_id)
        .expect("the root always exists");
    ok(json!({
        "Volume": { "VolumeID": state.volume_id, "UsedSpace": state.used_space },
        "Share": state.account.share,
        "Link": root,
    }))
}

fn volume(state: &State) -> Reply {
    ok(json!({
        "Volume": {
            "ID": state.volume_id,
            "VolumeID": state.volume_id,
            "CreationTime": state.now,
            "CreateTime": state.now,
            "ModifyTime": state.now,
            "MaxSpace": state.max_space,
            "UsedSpace": state.used_space,
            "DownloadedBytes": 0,
            "UploadedBytes": 0,
            "State": 1,
            "Type": 1,
            "Share": { "ShareID": "share-1", "ID": "share-1", "LinkID": state.root_id },
        }
    }))
}

fn events(state: &State, volume: &str, cursor: &str) -> Reply {
    let start = if cursor == "event-0" {
        Some(0)
    } else {
        state
            .events
            .iter()
            .position(|e| e.id == cursor)
            .map(|i| i + 1)
    };
    let Some(start) = start else {
        // Unknown cursor: the client must re-list.
        return ok(json!({
            "Events": [], "EventID": state.latest_event_id(), "More": false,
            "Refresh": true, "ConvertibleExternalInvitations": [], "DisableSdkQuotaChecks": false,
        }));
    };
    let end = (start + EVENTS_PAGE).min(state.events.len());
    let page: Vec<Value> = state.events[start..end]
        .iter()
        .filter(|e| e.volume == volume)
        .map(|e| {
            json!({
                "EventID": e.id,
                "EventType": e.kind,
                "Link": {
                    "LinkID": e.link_id,
                    "ParentLinkID": e.parent,
                    "IsShared": state.shares.iter().any(|s| s.link == e.link_id),
                    "IsTrashed": e.trashed,
                },
            })
        })
        .collect();
    let last = if end == 0 {
        "event-0".to_owned()
    } else {
        state.events[end - 1].id.clone()
    };
    ok(json!({
        "Events": page,
        "EventID": last,
        "More": end < state.events.len(),
        "Refresh": false,
        "ConvertibleExternalInvitations": [],
        "DisableSdkQuotaChecks": false,
    }))
}

/// The trash, paged like Proton's `OffsetPagination` (0-based `Page`).
fn trash(state: &State, volume: &str, req: &Req) -> Reply {
    let number = |name: &str, default: usize| match req.query.get(name) {
        None => Some(default),
        Some(v) => v.parse::<usize>().ok(),
    };
    let (Some(page), Some(size)) = (number("Page", 0), number("PageSize", 100)) else {
        return error(422, 2001, "Page and PageSize must be numbers");
    };
    if size == 0 || size > 1000 {
        return error(422, 2001, "PageSize must be 1 to 1000");
    }
    let trashed: Vec<&String> = state
        .links
        .values()
        .filter(|l| l.state == 2 && state.volume_of(&l.id) == volume)
        .map(|l| &l.id)
        .skip(page * size)
        .take(size)
        .collect();
    ok(json!({ "TrashedLinkIDs": trashed }))
}

fn children(state: &State, req: &Req, folder: &str) -> Reply {
    match state.links.get(folder) {
        Some(link) if link.is_folder => {}
        Some(_) => return error(422, 2001, "Not a folder"),
        None => return error(422, 2501, "Folder not found"),
    }
    // As the real service answers: what is in a trashed folder (or in a folder
    // inside one) can't be listed, "File or folder not found" (2501), though
    // the items themselves are still there.
    let mut above = Some(folder.to_owned());
    while let Some(id) = above {
        let Some(link) = state.links.get(&id) else {
            break;
        };
        if link.state != 1 {
            return error(422, 2501, "File or folder not found");
        }
        above = link.parent.clone();
    }
    let ids: Vec<&String> = state
        .links
        .values()
        .filter(|l| l.parent.as_deref() == Some(folder) && l.state == 1)
        .map(|l| &l.id)
        .collect();
    let start = match req.query.get("AnchorID") {
        Some(anchor) => match ids.iter().position(|id| *id == anchor) {
            Some(i) => i + 1,
            None => return error(422, 2001, "Unknown AnchorID"),
        },
        None => 0,
    };
    let page: Vec<&String> = ids
        .iter()
        .skip(start)
        .take(state.children_page_size)
        .copied()
        .collect();
    let more = start + page.len() < ids.len();
    ok(json!({ "LinkIDs": page, "AnchorID": page.last(), "More": more }))
}

fn details(state: &State, req: &Req) -> Reply {
    let ids = match req.json().and_then(|b| strings(b, "LinkIDs")) {
        Ok(ids) => ids,
        Err(reply) => return reply,
    };
    if ids.len() > DETAILS_MAX {
        return error(422, 2001, "Too many LinkIDs");
    }
    let links: Vec<Value> = ids.iter().filter_map(|id| state.details(id)).collect();
    ok(json!({ "Links": links }))
}

fn check_hashes(state: &State, req: &Req, folder: &str) -> Reply {
    let body = match req.json() {
        Ok(body) => body,
        Err(reply) => return reply,
    };
    let hashes = match strings(body, "Hashes") {
        Ok(h) => h,
        Err(reply) => return reply,
    };
    if !matches!(body.get("ClientUID"), Some(Value::Array(_) | Value::Null)) {
        return error(422, 2001, "ClientUID must be an array or null");
    }
    let mut available = Vec::new();
    let mut pending = Vec::new();
    for hash in hashes {
        match state.sibling_with_hash(folder, &hash, None) {
            None => available.push(json!(hash)),
            Some(link) if link.state == 0 => {
                let revision = link.revisions.first();
                pending.push(json!({
                    "Hash": hash,
                    "LinkID": link.id,
                    "RevisionID": revision.map(|r| r.id.clone()),
                    "ClientUID": revision.and_then(|r| r.client_uid.clone()),
                }));
            }
            Some(_) => {}
        }
    }
    ok(json!({ "AvailableHashes": available, "PendingHashes": pending }))
}

/// Checks the fields every new node carries; returns the parent ID.
pub(crate) fn check_new_node(
    state: &State,
    body: &Value,
    hash_field: &str,
) -> Result<String, Reply> {
    let parent = string(body, "ParentLinkID")?;
    for field in [
        "Name",
        "NodeKey",
        "NodePassphrase",
        "NodePassphraseSignature",
    ] {
        string(body, field)?;
    }
    let hash = hex_hash(body, hash_field)?;
    match state.links.get(&parent) {
        Some(link) if link.is_folder && link.state == 1 => {}
        _ => return Err(error(422, 2501, "Parent folder not found")),
    }
    if let Some(existing) = state.sibling_with_hash(&parent, &hash, None) {
        return Err(error_with(
            422,
            2500,
            "A file or folder with that name already exists",
            json!({ "ConflictLinkID": existing.id }),
        ));
    }
    Ok(parent)
}

fn create_folder(state: &mut State, req: &Req) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let checked = check_new_node(state, &body, "Hash").and_then(|parent| {
        string(&body, "NodeHashKey")?;
        let signature_address = nullable_string(&body, "SignatureAddress")?;
        let xattr = optional_string(&body, "XAttr")?;
        Ok((parent, signature_address, xattr))
    });
    let (parent, signature_address, xattr) = match checked {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let id = state.next_id("folder");
    let mut link = Link::new(id.clone(), Some(parent), true, state.now);
    link.name = body["Name"].as_str().unwrap_or_default().to_owned();
    link.hash = body["Hash"].as_str().unwrap_or_default().to_owned();
    link.node_key = body["NodeKey"].as_str().unwrap_or_default().to_owned();
    link.node_passphrase = body["NodePassphrase"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    link.node_passphrase_signature = body["NodePassphraseSignature"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    link.node_hash_key = body["NodeHashKey"].as_str().map(str::to_owned);
    link.signature_email = signature_address.clone();
    link.name_signature_email = signature_address;
    link.folder_xattr = xattr;
    state.links.insert(id.clone(), link);
    state.push_event(1, &id);
    ok(json!({ "Folder": { "ID": id } }))
}

fn rename(state: &mut State, req: &Req, link_id: &str) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let checked = (|| {
        let name = string(&body, "Name")?;
        let hash = match body.get("Hash") {
            // Only the root of a share has no hash: it has no siblings.
            None if state.links.get(link_id).is_some_and(|l| l.parent.is_none()) => String::new(),
            _ => hex_hash(&body, "Hash")?,
        };
        let original = nullable_string(&body, "OriginalHash")?;
        let email = nullable_string(&body, "NameSignatureEmail")?;
        Ok((name, hash, original, email))
    })();
    let (name, hash, original, email) = match checked {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let Some(link) = state.links.get(link_id) else {
        return error(422, 2501, "Link not found");
    };
    if original.unwrap_or_default() != link.hash {
        return error(422, 2000, "Link was modified, please refresh");
    }
    let parent = link.parent.clone().unwrap_or_default();
    if let Some(existing) = state.sibling_with_hash(&parent, &hash, Some(link_id)) {
        let conflict = existing.id.clone();
        return error_with(
            422,
            2500,
            "Name already exists",
            json!({ "ConflictLinkID": conflict }),
        );
    }
    let link = state.links.get_mut(link_id).expect("checked above");
    link.name = name;
    link.hash = hash;
    link.name_signature_email = email;
    state.push_event(2, link_id);
    ok(json!({}))
}

fn move_multiple(state: &mut State, req: &Req) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let parent = match string(&body, "ParentLinkID") {
        Ok(p) => p,
        Err(reply) => return reply,
    };
    if let Err(reply) = string(&body, "NameSignatureEmail") {
        return reply;
    }
    let batch_email = match optional_string(&body, "SignatureEmail") {
        Ok(email) => email,
        Err(reply) => return reply,
    };
    let Some(Value::Array(items)) = body.get("Links") else {
        return error(422, 2001, "Links must be an array");
    };
    if items.len() > MOVE_MAX {
        return error(422, 2001, "Too many links");
    }
    if !state
        .links
        .get(&parent)
        .is_some_and(|l| l.is_folder && l.state == 1)
    {
        return error(422, 2501, "Parent folder not found");
    }
    let mut results = Vec::new();
    for item in items {
        let fields = (|| {
            Ok::<_, Reply>((
                string(item, "LinkID")?,
                string(item, "Name")?,
                hex_hash(item, "Hash")?,
                nullable_string(item, "OriginalHash")?,
                string(item, "NodePassphrase")?,
                optional_string(item, "NodePassphraseSignature")?,
            ))
        })();
        let Ok((id, name, hash, original, passphrase, signature)) = fields else {
            return error(
                422,
                2001,
                "Each moved link needs LinkID, Name, Hash, OriginalHash, NodePassphrase",
            );
        };
        let outcome = match state.links.get(&id) {
            None => Err((2501, "Link not found".to_owned())),
            Some(link) if original.as_deref() != Some(link.hash.as_str()) => {
                Err((2000, "Link was modified, please refresh".to_owned()))
            }
            // Proton: the passphrase signature and SignatureEmail are given
            // if and only if the key was signed anonymously (SDK-JS
            // `moveNode`). Sending them for a signed key fails with 2000.
            Some(link)
                if link.signature_email.as_deref().is_none_or(str::is_empty)
                    != (signature.is_some() && batch_email.is_some()) =>
            {
                Err((
                    2000,
                    "NodePassphraseSignature and SignatureEmail are only for anonymous nodes"
                        .to_owned(),
                ))
            }
            Some(_) if state.sibling_with_hash(&parent, &hash, Some(&id)).is_some() => {
                Err((2500, "Name already exists".to_owned()))
            }
            Some(_) => Ok(()),
        };
        if outcome.is_ok() {
            let link = state.links.get_mut(&id).expect("checked above");
            link.parent = Some(parent.clone());
            link.name = name;
            link.hash = hash;
            link.node_passphrase = passphrase;
            if let Some(signature) = signature {
                link.node_passphrase_signature = signature;
                link.signature_email.clone_from(&batch_email);
            }
            state.push_event(2, &id);
        }
        results.push((id, outcome));
    }
    ok_many(results)
}

/// `POST drive/volumes/{vol}/links/{link}/copy`: a new link for the same file
/// content in another folder, with the name and the key passphrase the client
/// re-encrypted for it. Nothing is uploaded.
fn copy_link(state: &mut State, req: &Req, source: &str) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let fields = (|| {
        Ok::<_, Reply>((
            string(&body, "TargetParentLinkID")?,
            string(&body, "Name")?,
            hex_hash(&body, "Hash")?,
            string(&body, "NodePassphrase")?,
            string(&body, "NameSignatureEmail")?,
            optional_string(&body, "NodePassphraseSignature")?,
            optional_string(&body, "SignatureEmail")?,
        ))
    })();
    let Ok((parent, name, hash, passphrase, name_email, signature, key_email)) = fields else {
        return error(
            422,
            2001,
            "A copy needs TargetParentLinkID, Name, Hash, NodePassphrase, NameSignatureEmail",
        );
    };
    let Some(link) = state.links.get(source).filter(|l| l.state == 1) else {
        return error(422, 2501, "File or folder not found");
    };
    if link.is_folder {
        return error(422, 2001, "Only a single file can be copied");
    }
    // As for a move: the passphrase signature and SignatureEmail are given if
    // and only if the key was signed anonymously.
    if link.signature_email.as_deref().is_none_or(str::is_empty)
        != (signature.is_some() && key_email.is_some())
    {
        return error(
            422,
            2000,
            "NodePassphraseSignature and SignatureEmail are only for anonymous nodes",
        );
    }
    if !state
        .links
        .get(&parent)
        .is_some_and(|l| l.is_folder && l.state == 1)
    {
        return error(422, 2501, "parent folder was not found");
    }
    if state.sibling_with_hash(&parent, &hash, None).is_some() {
        return error(422, 2500, "Name already exists");
    }
    let id = state.next_id("link");
    let now = state.now;
    let mut copy = state.links.get(source).expect("checked above").clone();
    copy.id.clone_from(&id);
    copy.parent = Some(parent);
    copy.name = name;
    copy.hash = hash;
    copy.node_passphrase = passphrase;
    copy.name_signature_email = Some(name_email);
    if let (Some(signature), Some(email)) = (signature, key_email) {
        copy.node_passphrase_signature = signature;
        copy.signature_email = Some(email);
    }
    copy.create_time = now;
    copy.modify_time = now;
    // Only the version the file has now: its content under new IDs.
    let mut size = 0u64;
    copy.revisions.retain(|r| r.state == 1);
    for revision in &mut copy.revisions {
        revision.id = state_id(&id, &revision.id);
        for block in revision.blocks.values_mut() {
            block.download_token = crate::routes_upload::random_token();
            size += block.data.as_ref().map_or(0, |d| d.len() as u64);
        }
    }
    state.used_space += size;
    state.links.insert(id.clone(), copy);
    state.push_event(1, &id);
    ok(json!({ "LinkID": id }))
}

/// A revision ID for the copy of a file that is not the original's.
fn state_id(link: &str, revision: &str) -> String {
    format!("{revision}-copy-of-{link}")
}

#[derive(Clone, Copy)]
enum Multi {
    Trash,
    Restore,
    DeleteDraft,
    DeleteTrashed,
}

fn multi(state: &mut State, req: &Req, action: Multi) -> Reply {
    let ids = match req.json().and_then(|b| strings(b, "LinkIDs")) {
        Ok(ids) => ids,
        Err(reply) => return reply,
    };
    if ids.len() > MULTI_MAX {
        return error(422, 2001, "Too many LinkIDs");
    }
    let mut results = Vec::new();
    for id in ids {
        let state_now = state.links.get(&id).map(|l| l.state);
        let outcome = match (action, state_now) {
            (_, None) => Err((2501, "Link not found".to_owned())),
            (Multi::Trash, Some(1)) => {
                let now = state.now;
                let link = state.links.get_mut(&id).expect("checked above");
                link.state = 2;
                link.trash_time = Some(now);
                state.push_event(2, &id);
                Ok(())
            }
            // Only the item itself, not what is around it: what
            // was trashed on its own before its folder stays in the trash, and
            // what is under a trashed folder was never trashed itself.
            (Multi::Restore, Some(2))
                if state.links[&id]
                    .parent
                    .as_ref()
                    .is_some_and(|parent| !state.links.contains_key(parent)) =>
            {
                // Its folder was deleted for good while it was trashed on its own
                //: Proton can't restore it.
                Err((2501, "File or folder not found".to_owned()))
            }
            // Proton refuses to restore what is in a folder that is in the trash
            // (2511, "A parent folder has been deleted").
            (Multi::Restore, Some(2))
                if state.links[&id]
                    .parent
                    .as_ref()
                    .and_then(|parent| state.links.get(parent))
                    .is_some_and(|parent| parent.state == 2) =>
            {
                Err((
                    2511,
                    "This file or folder is no longer available. A parent folder has been deleted."
                        .to_owned(),
                ))
            }
            // Proton refuses a restore whose name is now taken in the folder by an
            // active item, whatever the two are (seen by pdsync).
            (Multi::Restore, Some(2))
                if state.links.iter().any(|(other, l)| {
                    *other != id
                        && l.state == 1
                        && l.parent == state.links[&id].parent
                        && l.hash == state.links[&id].hash
                }) =>
            {
                Err((2500, "An item with that name already exists".to_owned()))
            }
            (Multi::Restore, Some(2)) => {
                let link = state.links.get_mut(&id).expect("checked above");
                link.state = 1;
                link.trash_time = None;
                state.push_event(2, &id);
                Ok(())
            }
            (Multi::DeleteDraft, Some(0)) => {
                state.links.remove(&id);
                Ok(())
            }
            (Multi::DeleteTrashed, Some(2)) => {
                state.delete_tree(&id);
                Ok(())
            }
            (Multi::DeleteDraft, Some(_)) => Err((2011, "Only drafts can be deleted".to_owned())),
            _ => Err((2000, "Link is not in a state that allows this".to_owned())),
        };
        results.push((id, outcome));
    }
    ok_many(results)
}
