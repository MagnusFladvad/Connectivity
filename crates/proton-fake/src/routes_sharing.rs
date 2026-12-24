//! Sharing with people and by link, and what others share with the account.

use serde_json::{Value, json};

use crate::request::{Reply, Req, error, ok, string};
use crate::state::State;

/// Proton's signed modulus, from the tests of its `proton-srp` crate.
const MODULUS: &str = include_str!("../../proton-crypto/tests/data/srp_modulus.asc");
/// What people may be allowed to do.
const ROLES: [u64; 3] = [4, 6, 22];
/// What visitors of a public link may be allowed to do.
const LINK_ROLES: [u64; 2] = [4, 6];
/// Items per page of a list.
const PAGE: usize = 2;

/// A share of one item: the owner's side.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shared {
    pub id: String,
    pub link: String,
    /// As `GET drive/shares/{id}` returns it.
    pub share: Value,
    pub invitations: Vec<Value>,
    pub external: Vec<Value>,
    pub members: Vec<Value>,
    pub urls: Vec<Value>,
}

/// Something another account shares with this one.
#[derive(Clone, Debug)]
pub(crate) struct Received {
    pub volume: String,
    pub root: String,
    pub role: u8,
    /// As `GET drive/shares/{id}` returns it.
    pub share: Value,
    /// The invitation, until it is answered.
    pub invitation: Option<Value>,
}

impl Received {
    pub fn share_id(&self) -> &str {
        self.share["ShareID"].as_str().unwrap_or_default()
    }
}

fn not_found() -> Reply {
    error(422, 2501, "Not found")
}

fn role(body: &Value, allowed: &[u64]) -> Result<Value, Reply> {
    match body.get("Permissions").and_then(Value::as_u64) {
        Some(role) if allowed.contains(&role) => Ok(json!(role)),
        _ => Err(error(422, 2001, "Permissions must be a known number")),
    }
}

/// One page of `all`, whose items are told apart by their field `id`.
fn paged(req: &Req, name: &str, id: &str, all: Vec<Value>) -> Reply {
    let start = match req.query.get("AnchorID") {
        None => 0,
        Some(anchor) => match all.iter().position(|item| item[id] == *anchor) {
            Some(position) => position + 1,
            None => return error(422, 2001, "Unknown AnchorID"),
        },
    };
    let page: Vec<Value> = all.iter().skip(start).take(PAGE).cloned().collect();
    let anchor = page.last().map(|item| item[id].clone());
    ok(json!({ name: page, "AnchorID": anchor, "More": start + PAGE < all.len() }))
}

/// Routes the sharing calls; `None` if the path isn't one of them.
pub(crate) fn dispatch(state: &mut State, req: &Req, method: &str, path: &[&str]) -> Option<Reply> {
    let result = match (method, path) {
        ("GET", ["core", "v4", "auth", "modulus"]) => {
            Ok(ok(json!({ "Modulus": MODULUS, "ModulusID": "modulus-1" })))
        }
        ("GET", ["drive", "v2", "volumes", vol, "shares"]) if *vol == state.volume_id => {
            let links = state.shares.iter();
            let links = links
                .map(|s| json!({ "LinkID": s.link, "ShareID": s.id }))
                .collect();
            Ok(paged(req, "Links", "LinkID", links))
        }
        ("GET", ["drive", "v2", "sharedwithme"]) => {
            let accepted = state.received.iter().filter(|r| r.invitation.is_none());
            let links = accepted
                .map(|r| {
                    json!({
                        "VolumeID": r.volume, "ShareID": r.share_id(), "LinkID": r.root,
                        "ShareTargetType": 1,
                    })
                })
                .collect();
            Ok(paged(req, "Links", "LinkID", links))
        }
        ("GET", ["drive", "v2", "shares", "invitations"]) => {
            let waiting = state.received.iter().filter_map(|r| {
                let invitation = r.invitation.as_ref()?;
                Some(json!({
                    "InvitationID": invitation["Invitation"]["InvitationID"],
                    "ShareID": r.share_id(), "ShareTargetType": 1,
                }))
            });
            let waiting = waiting.collect();
            Ok(paged(req, "Invitations", "InvitationID", waiting))
        }
        (_, ["drive", "v2", "shares", "invitations", id, rest @ ..]) => {
            answer_invitation(state, req, method, id, rest)
        }
        ("POST", ["drive", "volumes", vol, "shares"]) if *vol == state.volume_id => {
            create(state, req)
        }
        ("GET", ["drive", "shares", id]) => share(state, id)?,
        ("DELETE", ["drive", "shares", id]) => delete(state, req, id),
        (_, ["drive", "shares", id, "urls", rest @ ..]) => urls(state, req, method, id, rest),
        (_, ["drive", "v2", "shares", id, kind, rest @ ..]) => {
            people(state, req, method, id, kind, rest)
        }
        ("GET", ["drive", "v2", "shared-bookmarks"]) => {
            Ok(ok(json!({ "Bookmarks": state.bookmarks })))
        }
        ("DELETE", ["drive", "v2", "urls", token, "bookmark"]) => {
            let before = state.bookmarks.len();
            state.bookmarks.retain(|b| b["Token"]["Token"] != *token);
            if state.bookmarks.len() == before {
                Err(not_found())
            } else {
                Ok(ok(json!({})))
            }
        }
        _ => return None,
    };
    Some(result.unwrap_or_else(|reply| reply))
}

type Answer = Result<Reply, Reply>;

fn share(state: &State, id: &str) -> Option<Answer> {
    let own = state.shares.iter().find(|s| s.id == id).map(|s| &s.share);
    let received = || {
        let mut received = state.received.iter().filter(|r| r.invitation.is_none());
        received.find(|r| r.share_id() == id).map(|r| &r.share)
    };
    own.or_else(received).map(|share| Ok(ok(share.clone())))
}

fn answer_invitation(
    state: &mut State,
    req: &Req,
    method: &str,
    id: &str,
    rest: &[&str],
) -> Answer {
    let position = state
        .received
        .iter()
        .position(|r| {
            let invitation = r.invitation.as_ref();
            invitation.is_some_and(|i| i["Invitation"]["InvitationID"] == *id)
        })
        .ok_or_else(not_found)?;
    match (method, rest) {
        ("GET", []) => {
            let waiting = &state.received[position];
            let mut body = waiting.invitation.clone().expect("found by it");
            body["Share"] = json!({
                "VolumeID": waiting.volume, "ShareID": waiting.share_id(),
                "ShareKey": waiting.share["Key"], "Passphrase": waiting.share["Passphrase"],
                "CreatorEmail": waiting.share["Creator"],
            });
            let link = state.links.get(&waiting.root).ok_or_else(not_found)?;
            body["Link"] = json!({
                "LinkID": link.id, "Type": if link.is_folder { 1 } else { 2 },
                "MIMEType": link.mime_type, "Name": link.name,
            });
            Ok(ok(body))
        }
        ("POST", ["accept"]) => {
            string(req.json()?, "SessionKeySignature")?;
            state.received[position].invitation = None;
            Ok(ok(json!({})))
        }
        ("POST", ["reject"]) => {
            state.received.remove(position);
            Ok(ok(json!({})))
        }
        _ => Err(not_found()),
    }
}

fn create(state: &mut State, req: &Req) -> Answer {
    let body = req.json()?;
    let link = string(body, "RootLinkID")?;
    for field in [
        "AddressID",
        "Name",
        "ShareKey",
        "SharePassphrase",
        "SharePassphraseSignature",
        "PassphraseKeyPacket",
        "NameKeyPacket",
    ] {
        string(body, field)?;
    }
    if !state.links.contains_key(&link) {
        return Err(not_found());
    }
    if state.shares.iter().any(|s| s.link == link) {
        return Err(error(422, 2500, "The item is shared already"));
    }
    let share = json!({
        "VolumeID": state.volume_id, "LinkID": link, "Type": 2, "State": 1,
        "Creator": state.account.addresses[0]["Email"], "AddressID": body["AddressID"],
        "Key": body["ShareKey"], "Passphrase": body["SharePassphrase"],
        "PassphraseSignature": body["SharePassphraseSignature"], "Memberships": [],
    });
    let id = state.next_id("shared");
    let mut shared = Shared {
        id: id.clone(),
        link: link.clone(),
        share,
        ..Shared::default()
    };
    shared.share["ShareID"] = json!(id);
    state.shares.push(shared);
    state.push_event(3, &link);
    Ok(ok(json!({ "Share": { "ID": id } })))
}

fn delete(state: &mut State, req: &Req, id: &str) -> Answer {
    let position = state
        .shares
        .iter()
        .position(|s| s.id == id)
        .ok_or_else(not_found)?;
    let shared = &state.shares[position];
    let used = !(shared.members.is_empty()
        && shared.invitations.is_empty()
        && shared.external.is_empty()
        && shared.urls.is_empty());
    if used && req.query.get("Force").map(String::as_str) != Some("1") {
        return Err(error(422, 2005, "The share is still in use"));
    }
    let shared = state.shares.remove(position);
    state.push_event(3, &shared.link);
    Ok(ok(json!({})))
}

fn own<'a>(state: &'a mut State, id: &str) -> Result<&'a mut Shared, Reply> {
    let mut shares = state.shares.iter_mut();
    shares.find(|s| s.id == id).ok_or_else(not_found)
}

fn people(
    state: &mut State,
    req: &Req,
    method: &str,
    id: &str,
    kind: &str,
    rest: &[&str],
) -> Answer {
    // Leaving something another account shares: only one's own membership.
    if let ("DELETE", "members", [member]) = (method, kind, rest)
        && let Some(position) = state.received.iter().position(|r| r.share_id() == id)
    {
        if state.received[position].share["Memberships"][0]["MemberID"] != **member {
            return Err(error(422, 2011, "Not allowed"));
        }
        state.received.remove(position);
        return Ok(ok(json!({})));
    }
    let new_id = state.next_id(kind);
    let now = state.now;
    let inviter = state.account.addresses[0].clone();
    let shared = own(state, id)?;
    let (list, name, id_field) = match kind {
        "members" => (&mut shared.members, "Members", "MemberID"),
        "invitations" => (&mut shared.invitations, "Invitations", "InvitationID"),
        "external-invitations" => (
            &mut shared.external,
            "ExternalInvitations",
            "ExternalInvitationID",
        ),
        _ => return Err(not_found()),
    };
    let find = |list: &[Value], id: &str| {
        let position = list.iter().position(|item| item[id_field] == *id);
        position.ok_or_else(not_found)
    };
    match (method, rest) {
        ("GET", []) => Ok(ok(json!({ name: list }))),
        ("PUT", [id]) => {
            let position = find(list, id)?;
            list[position]["Permissions"] = role(req.json()?, &ROLES)?;
            Ok(ok(json!({})))
        }
        ("DELETE", [id]) => {
            let position = find(list, id)?;
            list.remove(position);
            Ok(ok(json!({})))
        }
        ("POST", [id, "sendemail"]) if kind != "members" => {
            find(list, id)?;
            Ok(ok(json!({})))
        }
        ("POST", []) if kind == "invitations" => {
            let body = &req.json()?["Invitation"];
            let replaces = body.get("ExternalInvitationID").cloned();
            let invitation = json!({
                "InvitationID": new_id, "CreateTime": now, "Permissions": role(body, &ROLES)?,
                "InviterEmail": string(body, "InviterEmail")?,
                "InviteeEmail": string(body, "InviteeEmail")?,
                "KeyPacket": string(body, "KeyPacket")?,
                "KeyPacketSignature": string(body, "KeyPacketSignature")?,
            });
            list.push(invitation.clone());
            if let Some(Value::String(replaces)) = replaces {
                shared
                    .external
                    .retain(|e| e["ExternalInvitationID"] != *replaces);
            }
            Ok(ok(json!({ "Invitation": invitation })))
        }
        ("POST", []) if kind == "external-invitations" => {
            let body = &req.json()?["ExternalInvitation"];
            if inviter["ID"] != *string(body, "InviterAddressID")? {
                return Err(error(422, 2001, "InviterAddressID isn't this account's"));
            }
            let invitation = json!({
                "ExternalInvitationID": new_id, "CreateTime": now, "State": 1,
                "Permissions": role(body, &ROLES)?,
                "InviterEmail": inviter["Email"],
                "InviteeEmail": string(body, "InviteeEmail")?,
                "ExternalInvitationSignature": string(body, "ExternalInvitationSignature")?,
            });
            list.push(invitation.clone());
            Ok(ok(json!({ "ExternalInvitation": invitation })))
        }
        _ => Err(not_found()),
    }
}

/// Checks a public link's fields and returns them.
fn link_fields(body: &Value) -> Result<Value, Reply> {
    role(body, &LINK_ROLES)?;
    for field in [
        "SharePasswordSalt",
        "SharePassphraseKeyPacket",
        "Password",
        "UrlPasswordSalt",
        "SRPVerifier",
        "SRPModulusID",
    ] {
        string(body, field)?;
    }
    if !matches!(body["Flags"].as_u64(), Some(2 | 3)) {
        return Err(error(422, 2001, "Flags must be 2 or 3"));
    }
    if !(body["ExpirationTime"].is_null() || body["ExpirationTime"].is_i64()) {
        return Err(error(422, 2001, "ExpirationTime must be a number or null"));
    }
    Ok(body.clone())
}

fn urls(state: &mut State, req: &Req, method: &str, id: &str, rest: &[&str]) -> Answer {
    let new_id = state.next_id("url");
    let shared = own(state, id)?;
    match (method, rest) {
        ("GET", []) => Ok(ok(json!({ "ShareURLs": shared.urls }))),
        ("POST", []) => {
            let mut link = link_fields(req.json()?)?;
            string(&link, "CreatorEmail")?;
            if !shared.urls.is_empty() {
                return Err(error(422, 2500, "The item has a link already"));
            }
            link["PublicUrl"] = json!(format!("https://drive.proton.me/urls/{new_id}"));
            link["ShareURLID"] = json!(new_id);
            link["NumAccesses"] = json!(0);
            shared.urls.push(link.clone());
            Ok(ok(json!({ "ShareURL": link })))
        }
        ("PUT", [url]) => {
            let changes = link_fields(req.json()?)?;
            let mut urls = shared.urls.iter_mut();
            let link = urls
                .find(|u| u["ShareURLID"] == **url)
                .ok_or_else(not_found)?;
            for (name, value) in changes.as_object().into_iter().flatten() {
                link[name] = value.clone();
            }
            Ok(ok(json!({ "ShareURL": link })))
        }
        ("DELETE", [url]) => {
            shared.urls.retain(|u| u["ShareURLID"] != **url);
            Ok(ok(json!({})))
        }
        _ => Err(not_found()),
    }
}
