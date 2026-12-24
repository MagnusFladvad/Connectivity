//! Drafts, blocks, commits, small uploads, downloads and the storage server.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rand::RngCore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::multipart;
use crate::request::{
    Reply, Req, boolean, error, error_with, nullable_string, ok, optional_string, string,
};
use crate::routes_drive::check_new_node;
use crate::state::{Block, Link, Revision, State};

/// Largest encrypted block a small upload may carry (128 KiB plus `OpenPGP` overhead).
const SMALL_BLOCK_MAX: usize = 132 * 1024;
/// Most blocks per `drive/blocks` request.
const BLOCKS_MAX: usize = 15;

/// Routes for uploads and downloads; `None` if the path isn't one of them.
pub(crate) fn dispatch(state: &mut State, req: &Req, method: &str, path: &[&str]) -> Option<Reply> {
    if let ["drive", "v2", "volumes", vol, ..] = path
        && !state.has_volume(vol)
    {
        return None;
    }
    Some(match (method, path) {
        ("POST", ["drive", "v2", "volumes", _, "files"]) => create_draft(state, req),
        ("POST", ["drive", "v2", "volumes", _, "files", "small"]) => small_file(state, req),
        ("POST", ["drive", "v2", "volumes", _, "files", link, "revisions"]) => {
            create_revision(state, req, link)
        }
        (
            "POST",
            [
                "drive",
                "v2",
                "volumes",
                _,
                "files",
                link,
                "revisions",
                "small",
            ],
        ) => small_revision(state, req, link),
        (
            "GET",
            [
                "drive",
                "v2",
                "volumes",
                _,
                "links",
                link,
                "revisions",
                rev,
                "verification",
            ],
        ) => verification(state, link, rev),
        ("POST", ["drive", "blocks"]) => request_blocks(state, req),
        ("PUT", ["drive", "v2", "volumes", _, "files", link, "revisions", rev]) => {
            commit(state, req, link, rev)
        }
        ("GET", ["drive", "v2", "volumes", _, "files", link, "revisions"]) => {
            revisions(state, link)
        }
        (
            "POST",
            [
                "drive",
                "v2",
                "volumes",
                _,
                "files",
                link,
                "revisions",
                rev,
                "restore",
            ],
        ) => restore_revision(state, link, rev),
        ("DELETE", ["drive", "v2", "volumes", _, "files", link, "revisions", rev]) => {
            delete_revision(state, link, rev)
        }
        ("GET", ["drive", "v2", "volumes", _, "files", link, "revisions", rev]) => {
            revision_blocks(state, req, link, rev)
        }
        _ => return None,
    })
}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    rand::rng().fill_bytes(&mut buf);
    buf
}

pub(crate) fn random_token() -> String {
    crate::routes_account::hex(&random_bytes(16))
}

/// Verification token the client must send: code XOR the block's first bytes,
/// zero-padded (Proton's SDK, `VerificationToken.Create`).
fn expected_token(code: &[u8], block: &[u8]) -> Vec<u8> {
    code.iter()
        .enumerate()
        .map(|(i, c)| c ^ block.get(i).copied().unwrap_or(0))
        .collect()
}

fn decode_b64(value: &str, field: &str) -> Result<Vec<u8>, Reply> {
    BASE64
        .decode(value)
        .map_err(|_| error(422, 2001, &format!("{field} must be base64")))
}

/// Intended size must be rounded to 100 000 bytes or null.
fn check_intended_size(body: &Value) -> Result<(), Reply> {
    match body.get("IntendedUploadSize") {
        Some(Value::Null) => Ok(()),
        Some(Value::Number(n)) if n.as_u64().is_some_and(|v| v % 100_000 == 0) => Ok(()),
        Some(_) => Err(error(
            422,
            2001,
            "IntendedUploadSize must be rounded to 100000 or null",
        )),
        None => Err(error(422, 2001, "IntendedUploadSize is required")),
    }
}

fn create_draft(state: &mut State, req: &Req) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let checked = check_new_node(state, &body, "Hash").and_then(|parent| {
        let mime = string(&body, "MIMEType")?;
        let packet = string(&body, "ContentKeyPacket")?;
        decode_b64(&packet, "ContentKeyPacket")?;
        let packet_signature = nullable_string(&body, "ContentKeyPacketSignature")?;
        let signature_address = nullable_string(&body, "SignatureAddress")?;
        let client_uid = nullable_string(&body, "ClientUID")?;
        check_intended_size(&body)?;
        Ok((
            parent,
            mime,
            packet,
            packet_signature,
            signature_address,
            client_uid,
        ))
    });
    let (parent, mime, packet, packet_signature, signature_address, client_uid) = match checked {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let id = state.next_id("file");
    let revision_id = state.next_id("rev");
    let mut link = Link::new(id.clone(), Some(parent), false, state.now);
    link.state = 0;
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
    link.signature_email = signature_address.clone();
    link.name_signature_email = signature_address;
    link.mime_type = Some(mime);
    link.content_key_packet = Some(packet);
    link.content_key_packet_signature = packet_signature;
    link.revisions.push(Revision {
        id: revision_id.clone(),
        state: 0,
        create_time: state.now,
        verification_code: random_bytes(32),
        client_uid: client_uid.clone(),
        ..Revision::default()
    });
    state.links.insert(id.clone(), link);
    ok(json!({ "File": { "ID": id, "RevisionID": revision_id, "ClientUID": client_uid } }))
}

fn create_revision(state: &mut State, req: &Req, link_id: &str) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let checked = (|| {
        let current = nullable_string(&body, "CurrentRevisionID")?;
        let client_uid = nullable_string(&body, "ClientUID")?;
        check_intended_size(&body)?;
        Ok((current, client_uid))
    })();
    let (current, client_uid) = match checked {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let revision_id = state.next_id("rev");
    let now = state.now;
    let Some(link) = state
        .links
        .get_mut(link_id)
        .filter(|l| !l.is_folder && l.state == 1)
    else {
        return error(422, 2501, "File not found");
    };
    if current.as_deref() != link.active_revision().map(|r| r.id.as_str()) {
        return error(422, 2000, "CurrentRevisionID is not the active revision");
    }
    if let Some(reply) = draft_conflict(link_id, link) {
        return reply;
    }
    link.revisions.push(Revision {
        id: revision_id.clone(),
        state: 0,
        create_time: now,
        verification_code: random_bytes(32),
        client_uid,
        ..Revision::default()
    });
    ok(json!({ "Revision": { "ID": revision_id } }))
}

/// A new version is refused while another one is being uploaded, as Proton
/// does: code 2500, with the draft and the install that made it.
fn draft_conflict(link_id: &str, link: &Link) -> Option<Reply> {
    let draft = link.revisions.iter().find(|r| r.state == 0)?;
    Some(error_with(
        422,
        2500,
        "A new revision is already being uploaded",
        json!({
            "ConflictLinkID": link_id,
            "ConflictRevisionID": link.active_revision().map(|r| r.id.clone()),
            "ConflictDraftRevisionID": draft.id,
            "ConflictDraftClientUID": draft.client_uid,
        }),
    ))
}

fn draft_revision<'a>(
    state: &'a mut State,
    link: &str,
    rev: &str,
) -> Result<&'a mut Revision, Reply> {
    state
        .links
        .get_mut(link)
        .and_then(|l| l.revisions.iter_mut().find(|r| r.id == rev))
        .filter(|r| r.state == 0)
        .ok_or_else(|| error(422, 2501, "Draft revision not found"))
}

fn verification(state: &mut State, link_id: &str, rev: &str) -> Reply {
    let packet = state
        .links
        .get(link_id)
        .and_then(|l| l.content_key_packet.clone());
    match draft_revision(state, link_id, rev) {
        Ok(revision) => ok(json!({
            "VerificationCode": BASE64.encode(&revision.verification_code),
            "ContentKeyPacket": packet,
        })),
        Err(reply) => reply,
    }
}

fn request_blocks(state: &mut State, req: &Req) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let ids = (|| {
        Ok::<_, Reply>((
            string(&body, "AddressID")?,
            string(&body, "VolumeID")?,
            string(&body, "LinkID")?,
            string(&body, "RevisionID")?,
        ))
    })();
    let (_address, volume, link_id, rev) = match ids {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    if !state.has_volume(&volume) {
        return error(422, 2501, "Volume not found");
    }
    let Some(Value::Array(blocks)) = body.get("BlockList") else {
        return error(422, 2001, "BlockList must be an array");
    };
    if !matches!(body.get("ThumbnailList"), Some(Value::Array(_))) {
        return error(422, 2001, "ThumbnailList must be an array");
    }
    if blocks.len() > BLOCKS_MAX {
        return error(422, 2001, "Too many blocks");
    }
    let base = state.base_url.clone();
    let mut parsed = Vec::new();
    for block in blocks {
        let Some(index) = block.get("Index").and_then(Value::as_u64) else {
            return error(422, 2001, "Index must be a number");
        };
        let enc_signature = match string(block, "EncSignature") {
            Ok(s) => s,
            Err(reply) => return reply,
        };
        let token = match block.get("Verifier").map(|v| string(v, "Token")) {
            Some(Ok(token)) => token,
            Some(Err(reply)) => return reply,
            None => return error(422, 2001, "Verifier is required"),
        };
        let verifier = match decode_b64(&token, "Verifier.Token") {
            Ok(v) => v,
            Err(reply) => return reply,
        };
        parsed.push((
            u32::try_from(index).unwrap_or(u32::MAX),
            enc_signature,
            verifier,
        ));
    }
    let mut links = Vec::new();
    let mut tokens = Vec::new();
    {
        let revision = match draft_revision(state, &link_id, &rev) {
            Ok(r) => r,
            Err(reply) => return reply,
        };
        for (index, enc_signature, verifier) in parsed {
            let upload_token = random_token();
            revision.blocks.insert(
                index,
                Block {
                    data: None,
                    hash: String::new(),
                    enc_signature,
                    expected_verifier: verifier,
                    download_token: random_token(),
                },
            );
            let url = format!("{base}storage/{upload_token}");
            links
                .push(json!({ "Index": index, "BareURL": url, "URL": url, "Token": upload_token }));
            tokens.push((upload_token, index));
        }
    }
    for (token, index) in tokens {
        state
            .storage
            .insert(token, (link_id.clone(), rev.clone(), index));
    }
    ok(json!({ "UploadLinks": links, "ThumbnailLinks": [] }))
}

/// Storage server: `POST /storage/{token}` stores a block, `GET` returns one.
pub(crate) fn storage(state: &mut State, req: &Req, token: &str) -> Reply {
    if req.header("pm-storage-token") != Some(token) {
        return error(401, 401, "pm-storage-token header doesn't match");
    }
    if req.method == "GET"
        && let Some(data) = state.thumbnails.get(token)
    {
        return Reply::Bytes {
            status: 200,
            body: data.clone(),
        };
    }
    let Some((link_id, rev, index)) = state.storage.get(token).cloned() else {
        return error(404, 2501, "Unknown storage token");
    };
    let Some(link) = state.links.get_mut(&link_id) else {
        return error(404, 2501, "Block's file is gone");
    };
    let Some(revision) = link.revisions.iter_mut().find(|r| r.id == rev) else {
        return error(404, 2501, "Block's revision is gone");
    };
    let code = revision.verification_code.clone();
    let Some(block) = revision.blocks.get_mut(&index) else {
        return error(404, 2501, "Unknown block");
    };
    match req.method.as_str() {
        "POST" => {
            let parts = req
                .header("content-type")
                .and_then(|ct| multipart::parse(ct, &req.body))
                .unwrap_or_default();
            let Some(part) = parts.into_iter().find(|p| p.name == "Block") else {
                return error(422, 2001, "multipart field Block is required");
            };
            if expected_token(&code, &part.data) != block.expected_verifier {
                return error(422, 200_501, "Block verification failed");
            }
            block.hash = BASE64.encode(Sha256::digest(&part.data));
            block.data = Some(part.data);
            ok(json!({}))
        }
        "GET" => match &block.data {
            Some(data) if block.download_token == token => Reply::Bytes {
                status: 200,
                body: data.clone(),
            },
            _ => error(404, 2501, "Block not available"),
        },
        _ => error(405, 2001, "Method not allowed"),
    }
}

fn commit(state: &mut State, req: &Req, link_id: &str, rev: &str) -> Reply {
    let body = match req.json() {
        Ok(body) => body.clone(),
        Err(reply) => return reply,
    };
    let checked = (|| {
        let manifest = string(&body, "ManifestSignature")?;
        let address = nullable_string(&body, "SignatureAddress")?;
        let xattr = optional_string(&body, "XAttr")?;
        if !boolean(&body, "ChecksumVerified")? {
            return Err(error(422, 2001, "Connectivity always verifies the SHA1"));
        }
        if !matches!(body.get("Photo"), Some(Value::Null)) {
            return Err(error(422, 2001, "Photo must be null"));
        }
        Ok((manifest, address, xattr))
    })();
    let (manifest, address, xattr) = match checked {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let size = {
        let revision = match draft_revision(state, link_id, rev) {
            Ok(r) => r,
            Err(reply) => return reply,
        };
        if revision.blocks.values().any(|b| b.data.is_none()) {
            return error(422, 2001, "Not all blocks were uploaded");
        }
        revision.state = 1;
        revision.manifest_signature = Some(manifest);
        revision.xattr = xattr;
        revision.signature_email = address;
        revision
            .blocks
            .values()
            .map(|b| b.data.as_ref().map_or(0, Vec::len))
            .sum::<usize>()
    };
    let link = state.links.get_mut(link_id).expect("revision found above");
    for other in link
        .revisions
        .iter_mut()
        .filter(|r| r.id != rev && r.state == 1)
    {
        other.state = 2;
    }
    let was_draft = link.state == 0;
    link.state = 1;
    state.used_space += size as u64;
    state.push_event(if was_draft { 1 } else { 2 }, link_id);
    ok(json!({}))
}

/// Every version of a file, unfinished ones included, newest first.
fn revisions(state: &State, link_id: &str) -> Reply {
    let Some(link) = state.links.get(link_id).filter(|l| !l.is_folder) else {
        return error(422, 2501, "File or folder not found");
    };
    let listed: Vec<Value> = link
        .revisions
        .iter()
        .rev()
        .map(|revision| {
            let size: usize = revision
                .blocks
                .values()
                .map(|b| b.data.as_ref().map_or(0, Vec::len))
                .sum();
            json!({
                "ID": revision.id, "State": revision.state, "Size": size,
                "CreateTime": revision.create_time,
                "ManifestSignature": revision.manifest_signature,
                "XAttr": revision.xattr,
                "SignatureEmail": revision.signature_email,
                "SignatureAddress": revision.signature_email,
                "Thumbnails": revision.thumbnails_json(), "ChecksumVerified": true,
                "IsImported": false, "ThirdParty": false, "Sdk": false,
            })
        })
        .collect();
    ok(json!({ "Revisions": listed }))
}

/// Makes an older version the current one. Answers as Proton's SDK expects it
/// to: accepted (HTTP 202, code 1002), as the work may go on after.
fn restore_revision(state: &mut State, link_id: &str, rev: &str) -> Reply {
    let Some(link) = state.links.get_mut(link_id) else {
        return error(422, 2501, "File or folder not found");
    };
    if !link.revisions.iter().any(|r| r.id == rev && r.state == 2) {
        return error(422, 2501, "Revision not found");
    }
    for revision in link.revisions.iter_mut().filter(|r| r.state != 0) {
        revision.state = if revision.id == rev { 1 } else { 2 };
    }
    state.push_event(2, link_id);
    Reply::Json {
        status: 202,
        body: json!({ "Code": 1002 }),
        headers: Vec::new(),
    }
}

fn delete_revision(state: &mut State, link_id: &str, rev: &str) -> Reply {
    if let Err(reply) = draft_revision(state, link_id, rev) {
        return reply;
    }
    let link = state.links.get_mut(link_id).expect("revision found above");
    link.revisions.retain(|r| r.id != rev);
    ok(json!({}))
}

fn revision_blocks(state: &mut State, req: &Req, link_id: &str, rev: &str) -> Reply {
    let page: usize = req
        .query
        .get("PageSize")
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    let from: u32 = req
        .query
        .get("FromBlockIndex")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let base = state.base_url.clone();
    let Some(revision) = state
        .links
        .get(link_id)
        .and_then(|l| l.revisions.iter().find(|r| r.id == rev))
        .cloned()
    else {
        return error(422, 2501, "Revision not found");
    };
    let blocks: Vec<Value> = revision
        .blocks
        .range(from..)
        .take(page)
        .map(|(index, block)| {
            json!({
                "Index": index,
                "Hash": block.hash,
                "BareURL": format!("{base}storage/{}", block.download_token),
                "URL": format!("{base}storage/{}", block.download_token),
                "Token": block.download_token,
                "EncSignature": block.enc_signature,
                "SignatureEmail": revision.signature_email,
            })
        })
        .collect();
    let tokens: Vec<(String, u32)> = revision
        .blocks
        .iter()
        .map(|(i, b)| (b.download_token.clone(), *i))
        .collect();
    for (token, index) in tokens {
        state
            .storage
            .insert(token, (link_id.to_owned(), rev.to_owned(), index));
    }
    let size: usize = revision
        .blocks
        .values()
        .map(|b| b.data.as_ref().map_or(0, Vec::len))
        .sum();
    ok(json!({
        "Revision": {
            "ID": revision.id,
            "Blocks": blocks,
            "ManifestSignature": revision.manifest_signature,
            "Size": size,
            "State": revision.state,
            "XAttr": revision.xattr,
            "Thumbnail": 0, "ThumbnailSize": 0, "Thumbnails": revision.thumbnails_json(),
            "ChecksumVerified": true, "IsImported": false, "ThirdParty": false, "Sdk": false,
            "CreateTime": revision.create_time,
            "SignatureEmail": revision.signature_email,
            "SignatureAddress": revision.signature_email,
            "Photo": null,
        }
    }))
}

/// Parses a small upload: its `Metadata` JSON and optional `ContentBlock`.
fn small_parts(req: &Req) -> Result<(Value, Option<Vec<u8>>), Reply> {
    let parts = req
        .header("content-type")
        .filter(|ct| ct.starts_with("multipart/form-data"))
        .and_then(|ct| multipart::parse(ct, &req.body))
        .ok_or_else(|| error(422, 2001, "small uploads must be multipart/form-data"))?;
    let mut metadata = None;
    let mut block = None;
    for part in parts {
        match part.name.as_str() {
            "Metadata" => metadata = serde_json::from_slice(&part.data).ok(),
            "ContentBlock" => block = Some(part.data),
            other => return Err(error(422, 2001, &format!("unexpected part {other}"))),
        }
    }
    let metadata = metadata.ok_or_else(|| error(422, 2001, "Metadata part must be JSON"))?;
    if block.as_ref().is_some_and(|b| b.len() > SMALL_BLOCK_MAX) {
        return Err(error(
            422,
            2001,
            "ContentBlock is too large for a small upload",
        ));
    }
    Ok((metadata, block))
}

/// Checks the block fields of a small upload against the content key packet:
/// the verification code is the packet's last 32 bytes.
fn check_small_block(metadata: &Value, block: Option<&[u8]>, packet: &str) -> Result<(), Reply> {
    let token = nullable_string(metadata, "ContentBlockVerificationToken")?;
    let enc_signature = nullable_string(metadata, "ContentBlockEncSignature")?;
    match (block, token, enc_signature) {
        (None, None, None) => Ok(()),
        (Some(block), Some(token), Some(_)) => {
            let packet = decode_b64(packet, "ContentKeyPacket")?;
            let code = &packet[packet.len().saturating_sub(32)..];
            if decode_b64(&token, "ContentBlockVerificationToken")? == expected_token(code, block) {
                Ok(())
            } else {
                Err(error(422, 200_501, "Block verification failed"))
            }
        }
        _ => Err(error(
            422,
            2001,
            "ContentBlock, its verification token and its signature go together",
        )),
    }
}

fn single_block_revision(
    id: String,
    now: i64,
    metadata: &Value,
    block: Option<Vec<u8>>,
) -> Revision {
    let mut blocks = BTreeMap::new();
    if let Some(data) = block {
        blocks.insert(
            1,
            Block {
                hash: BASE64.encode(Sha256::digest(&data)),
                data: Some(data),
                enc_signature: metadata["ContentBlockEncSignature"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                expected_verifier: Vec::new(),
                download_token: random_token(),
            },
        );
    }
    Revision {
        id,
        state: 1,
        create_time: now,
        blocks,
        manifest_signature: metadata["ManifestSignature"].as_str().map(str::to_owned),
        xattr: metadata["XAttr"].as_str().map(str::to_owned),
        signature_email: metadata["SignatureEmail"].as_str().map(str::to_owned),
        ..Revision::default()
    }
}

fn small_file(state: &mut State, req: &Req) -> Reply {
    let (metadata, block) = match small_parts(req) {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let checked = check_new_node(state, &metadata, "NameHash").and_then(|parent| {
        string(&metadata, "MIMEType")?;
        string(&metadata, "ManifestSignature")?;
        let packet = string(&metadata, "ContentKeyPacket")?;
        nullable_string(&metadata, "ContentKeyPacketSignature")?;
        nullable_string(&metadata, "SignatureEmail")?;
        nullable_string(&metadata, "XAttr")?;
        if !boolean(&metadata, "ChecksumVerified")? {
            return Err(error(422, 2001, "Connectivity always verifies the SHA1"));
        }
        if !matches!(metadata.get("Photo"), Some(Value::Null)) {
            return Err(error(422, 2001, "Photo must be null"));
        }
        check_small_block(&metadata, block.as_deref(), &packet)?;
        Ok((parent, packet))
    });
    let (parent, packet) = match checked {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let id = state.next_id("file");
    let revision_id = state.next_id("rev");
    let mut link = Link::new(id.clone(), Some(parent), false, state.now);
    link.name = metadata["Name"].as_str().unwrap_or_default().to_owned();
    link.hash = metadata["NameHash"].as_str().unwrap_or_default().to_owned();
    link.node_key = metadata["NodeKey"].as_str().unwrap_or_default().to_owned();
    link.node_passphrase = metadata["NodePassphrase"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    link.node_passphrase_signature = metadata["NodePassphraseSignature"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    link.signature_email = metadata["SignatureEmail"].as_str().map(str::to_owned);
    link.name_signature_email = link.signature_email.clone();
    link.mime_type = metadata["MIMEType"].as_str().map(str::to_owned);
    link.content_key_packet = Some(packet);
    link.content_key_packet_signature = metadata["ContentKeyPacketSignature"]
        .as_str()
        .map(str::to_owned);
    let size = block.as_ref().map_or(0, Vec::len);
    link.revisions.push(single_block_revision(
        revision_id.clone(),
        state.now,
        &metadata,
        block,
    ));
    state.links.insert(id.clone(), link);
    state.used_space += size as u64;
    state.push_event(1, &id);
    ok(json!({ "LinkID": id, "RevisionID": revision_id }))
}

fn small_revision(state: &mut State, req: &Req, link_id: &str) -> Reply {
    let (metadata, block) = match small_parts(req) {
        Ok(v) => v,
        Err(reply) => return reply,
    };
    let Some(link) = state
        .links
        .get(link_id)
        .filter(|l| !l.is_folder && l.state == 1)
    else {
        return error(422, 2501, "File not found");
    };
    if let Some(reply) = draft_conflict(link_id, link) {
        return reply;
    }
    let active = link.active_revision().map(|r| r.id.clone());
    let packet = link.content_key_packet.clone().unwrap_or_default();
    let checked = (|| {
        let current = string(&metadata, "CurrentRevisionID")?;
        if Some(&current) != active.as_ref() {
            return Err(error(
                422,
                2000,
                "CurrentRevisionID is not the active revision",
            ));
        }
        string(&metadata, "ManifestSignature")?;
        nullable_string(&metadata, "SignatureEmail")?;
        nullable_string(&metadata, "XAttr")?;
        if !boolean(&metadata, "ChecksumVerified")? {
            return Err(error(422, 2001, "Connectivity always verifies the SHA1"));
        }
        check_small_block(&metadata, block.as_deref(), &packet)
    })();
    if let Err(reply) = checked {
        return reply;
    }
    let revision_id = state.next_id("rev");
    let now = state.now;
    let size = block.as_ref().map_or(0, Vec::len);
    let link = state.links.get_mut(link_id).expect("checked above");
    for old in link.revisions.iter_mut().filter(|r| r.state == 1) {
        old.state = 2;
    }
    link.revisions.push(single_block_revision(
        revision_id.clone(),
        now,
        &metadata,
        block,
    ));
    state.used_space += size as u64;
    state.push_event(2, link_id);
    ok(json!({ "LinkID": link_id, "RevisionID": revision_id }))
}
