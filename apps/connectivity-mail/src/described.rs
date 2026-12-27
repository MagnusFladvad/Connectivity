//! What Mail knows as JSON, for scripts and assistants alike.

use accounts_client::{AccountInfo, App};
use chrono::{DateTime, SecondsFormat};
use serde_json::{Value, json};

use crate::services::{self, Extra};
use crate::{
    Address, Contact, Filter, Folder, Kind, Mail, MailFile, Mails, Newsletter, OpenMail, Person,
    SenderRule, Setting, desk, written,
};

fn time(unix: i64) -> Option<String> {
    let time = DateTime::from_timestamp(unix, 0)?;
    Some(time.to_rfc3339_opts(SecondsFormat::Secs, true))
}

fn people(people: &[Person]) -> Vec<String> {
    people.iter().map(ToString::to_string).collect()
}

/// An account.
#[must_use]
pub fn account(account: &AccountInfo) -> Value {
    json!({
        "id": account.id,
        "name": account.name,
        "address": account.email,
        "service": account.service.name(),
        "usable": account.state == account_guard::State::Active,
        "default": account.is_default(App::Mail),
        "in_combined_views": account.in_combined,
        "searches_text": services::has(account.service, Extra::SearchText).shown(),
    })
}

/// An address of the account.
#[must_use]
pub fn address(address: &Address) -> Value {
    json!({
        "id": address.id,
        "address": address.email,
        "name": address.name,
        "signature": address.signature,
        "can_send": address.can_send,
        "key_fingerprint": address.fingerprint,
    })
}

/// A folder or label.
#[must_use]
pub fn folder(folder: &Folder) -> Value {
    json!({
        "id": folder.id,
        "name": folder.name,
        "kind": match folder.kind {
            Kind::Fixed(_) => "fixed",
            Kind::Category => "category",
            Kind::Folder => "folder",
            Kind::Label => "label",
        },
        "total": folder.total,
        "unread": folder.unread,
    })
}

/// A mail without its text.
#[must_use]
pub fn mail(account: &AccountInfo, mail: &Mail) -> Value {
    let roles: Vec<&str> = mail.roles.iter().map(|role| role.name()).collect();
    json!({
        "id": written(&account.id, &mail.id),
        "account": account.title(),
        "subject": mail.subject,
        "from": mail.from.to_string(),
        "to": people(&mail.to),
        "cc": people(&mail.cc),
        "bcc": people(&mail.bcc),
        "time": time(mail.time),
        "unread": mail.unread,
        "answered": mail.answered,
        "forwarded": mail.forwarded,
        "files": mail.files,
        "size": mail.size,
        "in": roles,
        "folder_ids": mail.folders,
        "deletes_itself": mail.expires.and_then(time),
        "snoozed_until": mail.snoozed.and_then(time),
        "warning": mail.warning.map(crate::Warning::text),
    })
}

/// Mails of several accounts, with the accounts that couldn't answer.
#[must_use]
pub fn mails(mails: &Mails) -> Value {
    let listed = mails.found.iter();
    let listed: Vec<Value> = listed.map(|(of, one)| mail(of, one)).collect();
    json!({
        "mails": listed,
        "total": mails.total,
        "more": mails.more,
        "failed": failed(&mails.failed),
    })
}

/// The accounts that couldn't answer.
#[must_use]
pub fn failed(failed: &[(AccountInfo, crate::Problem)]) -> Value {
    let failed = failed.iter().map(
        |(account, problem)| json!({ "account": account.title(), "problem": problem.to_string() }),
    );
    Value::Array(failed.collect())
}

/// A file of a mail.
#[must_use]
pub fn file(file: &MailFile) -> Value {
    json!({
        "id": file.id,
        "name": file.name,
        "size": file.size,
        "media_type": file.media_type,
    })
}

/// An open mail, as plain text.
#[must_use]
pub fn open(account: &AccountInfo, open: &OpenMail) -> Value {
    let mut answer = mail(account, &open.mail);
    let files: Vec<Value> = open.files.iter().map(file).collect();
    answer["text"] = json!(desk::in_words(open));
    answer["files"] = json!(files);
    answer["protection"] = json!(open.protection());
    answer["reply_to"] = json!(people(&open.reply_to));
    answer["wants_receipt"] = json!(open.wants_receipt);
    answer["mailing_list"] = json!(open.unsubscribing.is_some());
    answer
}

/// Someone in the contacts.
#[must_use]
pub fn contact(contact: &Contact) -> Value {
    json!({
        "name": contact.person.name,
        "address": contact.person.email,
        "groups": contact.groups,
    })
}

/// A newsletter.
#[must_use]
pub fn newsletter(account: &AccountInfo, one: &Newsletter) -> Value {
    json!({
        "id": one.id,
        "account": account.title(),
        "name": one.name,
        "sender": one.sender,
        "mails": one.mails,
        "unread": one.unread,
        "last": one.last,
        "unsubscribed": one.unsubscribed,
    })
}

/// A filter.
#[must_use]
pub fn filter(filter: &Filter) -> Value {
    json!({ "id": filter.id, "name": filter.name, "on": filter.on })
}

/// A rule for a sender.
#[must_use]
pub fn sender_rule(rule: &SenderRule) -> Value {
    json!({ "id": rule.id, "sender": rule.sender, "what": rule.verdict.name() })
}

/// A setting.
#[must_use]
pub fn setting(setting: &Setting) -> Value {
    let values: Vec<&str> = setting.values.iter().map(|(value, _)| *value).collect();
    json!({
        "id": setting.id,
        "name": setting.name,
        "value": setting.value,
        "values": values,
        "needs_paid_plan": setting.paid,
    })
}
