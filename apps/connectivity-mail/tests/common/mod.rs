//! Mail with the installed Connectivity app, on the Proton test account
//! (`docs/testing.md`). Each test has a word of its own. Everything it makes
//! has that word in its name or subject, and only that is deleted afterwards.
//! It writes to nobody but the test account itself.

// Each test program uses its own part of this.
#![allow(dead_code)]

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use accounts_client::{AccountInfo, App};
use app_mcp::Tools;
use app_testkit::Site;
use bytes::Bytes;
use connectivity_mail::mcp::MailTools;
use connectivity_mail::{
    Address, Change, Draft, FolderId, Hub, Kind, Mail, MailId, MailService, NewFile, Person,
    Problem, Proton, Query, Role, Sending, Where, desk, written,
};
use futures_util::FutureExt;
use proton_testkit::TestAccount;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

/// A picture of one pixel.
pub const DOT: &[u8] = include_bytes!("../../../connectivity-drive/tests/common/dot.png");

/// The test's own places: one at Proton, one on this computer.
pub struct Live {
    pub hub: Arc<Hub>,
    pub account: AccountInfo,
    pub mail: Arc<dyn MailService>,
    /// The address that tests write from and to.
    pub own: Address,
    /// The test's word.
    pub word: String,
    /// A folder on this computer.
    pub local: tempfile::TempDir,
    /// Whether the account was in its own contacts before the test.
    knows_itself: bool,
}

/// Runs a test. Afterwards, also when it fails, what it made is deleted, and
/// the settings are what they were.
pub async fn live(test: impl AsyncFnOnce(&Live)) {
    let TestAccount { accounts, info } = TestAccount::alone(App::Mail).await;
    let local = tempfile::tempdir().expect("a folder");
    let hub = Arc::new(Hub::new(accounts, local.path().join("hub")));
    let mail = hub.mail(&info.id).await.expect("the mail opens");
    let own = mail.addresses().await.expect("lists the addresses");
    let settings = mail.settings().await.expect("lists the settings");
    let contacts = mail.contacts().await.expect("lists the contacts");
    let sends = desk::sender(&own, None).expect("an address that can send");
    let live = Live {
        hub,
        account: info,
        mail,
        knows_itself: contacts.iter().any(|one| one.person.email == sends.email),
        own: sends,
        word: format!("w{:08x}", rand::random::<u32>()),
        local,
    };
    let outcome = AssertUnwindSafe(test(&live)).catch_unwind().await;

    // Asked anew: programs that the test ran may have changed something.
    let fresh = live.fresh().await;
    let mut left = Vec::new();
    for before in settings {
        let now = fresh.settings().await.expect("lists the settings");
        let now = now.into_iter().find(|now| now.id == before.id);
        if now.is_some_and(|now| now.value != before.value)
            && let Err(problem) = fresh.change_setting(before.id, &before.value).await
        {
            left.push(format!("the setting {}: {problem}", before.id));
        }
    }
    let now = fresh.addresses().await.expect("lists the addresses");
    for before in own {
        let same = |now: &Address| now.name == before.name && now.signature == before.signature;
        if !now.iter().any(|now| now.id == before.id && same(now))
            && let Err(problem) = fresh
                .change_address(&before.id, &before.name, &before.signature)
                .await
        {
            left.push(format!("the name or signature of an address: {problem}"));
        }
    }
    if let Err(problem) = live.sweep(&fresh).await {
        left.push(format!("things named {}: {problem}", live.word));
    }
    for one in &left {
        eprintln!("Still in the test account: {one}");
    }
    if let Err(panic) = outcome {
        resume_unwind(panic);
    }
    assert!(left.is_empty(), "the test left something behind");
}

impl Live {
    /// The account's mail as another program sees it, which knows nothing of
    /// what the test did.
    pub async fn fresh(&self) -> Proton {
        let opened = self.hub.accounts_client().proton(&self.account.id).await;
        let (api, keys) = opened.expect("the test account can be used");
        Proton::new(api, keys)
    }

    /// Deletes what has the test's word in it, one by one by ID.
    async fn sweep(&self, mail: &Proton) -> Result<(), Problem> {
        for one in mail.filters().await? {
            if one.name.contains(&self.word) {
                mail.delete_filter(&one.id).await?;
            }
        }
        for one in mail.sender_rules().await? {
            if one.sender.contains(&self.word) {
                mail.forget_sender(&one.id).await?;
            }
        }
        // Folders in folders go first. Their names have the outer one's too.
        let mut folders = mail.folders().await?;
        folders.retain(|one| one.name.contains(&self.word));
        folders.sort_by_key(|one| std::cmp::Reverse(one.name.len()));
        for one in folders {
            mail.delete_folder(&one.id).await?;
        }
        let opened = self.hub.accounts_client().proton(&self.account.id).await;
        let (api, _) = opened.expect("the test account can be used");
        for one in api.contact_emails().await? {
            let itself = !self.knows_itself && one.email == self.own.email;
            if itself || one.email.contains(&self.word) {
                api.delete_contact(&one.contact_id).await?;
            }
        }
        // A mail may still be on its way, so it takes two looks without any.
        let mut empty = 0;
        for _ in 0..20 {
            // Proton's search lists a deleted mail a little longer. Asked by
            // its ID, Proton knows, and says where the others are now.
            let mut found = Vec::new();
            for listed in self.all(mail).await? {
                match mail.mail(&listed.id).await {
                    Ok(now) => found.push(now),
                    Err(Problem::Gone) => {}
                    Err(problem) => return Err(problem),
                }
            }
            if found.is_empty() {
                empty += 1;
                if empty == 2 {
                    return Ok(());
                }
            } else {
                empty = 0;
                Self::delete(mail, found).await?;
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        Err(Problem::Other("they didn't all go".to_owned()))
    }

    /// Every mail with the test's word in its subject. Proton's search may be
    /// generous, so each one is looked at.
    async fn all(&self, mail: &dyn connectivity_mail::MailService) -> Result<Vec<Mail>, Problem> {
        let query = Query {
            subject: Some(self.word.clone()),
            ..Query::role(Role::All)
        };
        let mut found = mail.list(&query).await?.mails;
        found.retain(|one| one.subject.contains(&self.word));
        Ok(found)
    }

    async fn delete(mail: &Proton, found: Vec<Mail>) -> Result<(), Problem> {
        let (waiting, found): (Vec<Mail>, Vec<Mail>) = found
            .into_iter()
            .partition(|one| one.is_in(Role::Scheduled));
        for one in waiting {
            mail.undo_send(&one.id).await?;
        }
        let (ready, others): (Vec<Mail>, Vec<Mail>) = found
            .into_iter()
            .partition(|one| one.roles.iter().any(|role| role.deletes_for_good()));
        for (mails, change) in [
            (others, Change::Move(Where::Role(Role::Trash))),
            (ready, Change::DeleteForever),
        ] {
            if !mails.is_empty() {
                desk::settle(mail.change(&mails, &change).await?)?;
            }
        }
        Ok(())
    }

    /// A subject or name with the test's word.
    pub fn named(&self, name: &str) -> String {
        format!("{name} {}", self.word)
    }

    /// The account's own address.
    pub fn me(&self) -> Person {
        Person {
            name: String::new(),
            email: self.own.email.clone(),
        }
    }

    /// The account's own address with the test's word in it. What is sent there
    /// comes to the account too.
    pub fn plus(&self) -> String {
        let (name, domain) = self.own.email.split_once('@').expect("an address");
        format!("{name}+{}@{domain}", self.word)
    }

    /// A plain draft to the account itself, not saved yet.
    pub fn draft(&self, subject: &str, text: &str) -> Draft {
        Draft {
            from: self.own.id.clone(),
            to: vec![self.me()],
            subject: self.named(subject),
            text: text.to_owned(),
            ..Draft::default()
        }
    }

    /// Saves a new draft.
    pub async fn save(&self, draft: &Draft) -> MailId {
        let saved = self.mail.save_draft(None, draft, None).await;
        saved.expect("saves the draft").id
    }

    /// Sends a plain mail to the account itself, and waits until it is there.
    pub async fn send(&self, subject: &str, text: &str) -> Mail {
        self.deliver(&self.draft(subject, text)).await
    }

    /// Sends a draft to the account itself, and waits until it is there.
    pub async fn deliver(&self, draft: &Draft) -> Mail {
        let id = self.save(draft).await;
        let sent = self.mail.send(&id, draft, &Sending::default()).await;
        sent.expect("sends");
        self.arrived(&draft.subject).await
    }

    /// Waits for a mail with exactly this subject in the inbox. It can take as
    /// long as sending can be undone, and a little more.
    pub async fn arrived(&self, subject: &str) -> Mail {
        soon("the mail arrives", async || {
            self.find(Role::Inbox, subject).await.is_some()
        })
        .await;
        let found = self.find(Role::Inbox, subject).await;
        found.expect("is there")
    }

    /// The mail with exactly this subject in a folder.
    pub async fn find(&self, role: Role, subject: &str) -> Option<Mail> {
        let query = Query {
            subject: Some(self.word.clone()),
            ..Query::role(role)
        };
        let found = self.mail.list(&query).await.expect("lists");
        found.mails.into_iter().find(|one| one.subject == subject)
    }

    /// Makes a folder or label with the test's word.
    pub async fn make(
        &self,
        kind: Kind,
        name: &str,
        parent: Option<&FolderId>,
    ) -> Result<FolderId, Problem> {
        self.mail
            .create_folder(kind, &self.named(name), parent)
            .await
    }

    /// A mail as it is now.
    pub async fn now(&self, id: &MailId) -> Mail {
        self.mail.mail(id).await.expect("is there")
    }

    /// Waits for a mark that Proton itself puts on a mail. Without it, this
    /// prints which marks Proton has, and says no.
    pub async fn is_marked(&self, id: &MailId, what: &str, mark: impl Fn(&Mail) -> bool) -> bool {
        for tries in 0..10 {
            if mark(&self.now(id).await) {
                println!("ANSWER {what}: marked after {} s", tries * 3);
                return true;
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        let opened = self.hub.accounts_client().proton(&self.account.id).await;
        let (api, _) = opened.expect("the test account can be used");
        let whole = api.read_raw(&format!("mail/v4/messages/{}", id.0)).await;
        let whole = &whole.expect("is there")["Message"];
        for name in ["Flags", "IsReplied", "IsRepliedAll", "IsForwarded"] {
            println!("ANSWER {what}: not marked, {name} is {}", whole[name]);
        }
        false
    }

    /// Does something with one mail.
    pub async fn change(&self, mail: &Mail, change: &Change) {
        let results = self.mail.change(std::slice::from_ref(mail), change).await;
        let result = desk::settle(results.expect("answers"));
        if let Err(problem) = &result {
            // Says enough to find out why: what is there, now and a bit later.
            for seconds in [0, 5] {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                let now = self.mail.mail(&mail.id).await.map(|now| now.roles);
                println!("ANSWER {change:?}: {problem}; by its ID after {seconds} s: {now:?}");
                for one in self.all(&*self.mail).await.expect("lists") {
                    let same = one.id == mail.id;
                    println!("ANSWER listed: the same one: {same}, in {:?}", one.roles);
                }
            }
        }
        result.expect("changes it");
    }

    /// A mail, as listings write it.
    pub fn id(&self, id: &MailId) -> String {
        written(&self.account.id, id)
    }

    /// Runs the program as in a terminal. `typed` is its standard input.
    pub async fn output(&self, words: &[&str], typed: &str) -> std::process::Output {
        let mut program = tokio::process::Command::new(env!("CARGO_BIN_EXE_connectivity-mail"))
            .args(words)
            .current_dir(self.local.path())
            .env("XDG_DATA_HOME", self.local.path().join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("starts");
        let mut input = program.stdin.take().expect("is open");
        // A program that reads nothing may be gone already.
        let _ = input.write_all(typed.as_bytes()).await;
        drop(input);
        program.wait_with_output().await.expect("ends")
    }

    /// What a command that works prints.
    pub async fn says(&self, words: &[&str]) -> String {
        let output = self.output(words, "").await;
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{}: {errors}", words[0]);
        String::from_utf8(output.stdout).expect("text")
    }

    /// What a command answers a script.
    pub async fn json(&self, words: &[&str]) -> Value {
        let text = self.says(&[&["--json"], words].concat()).await;
        serde_json::from_str(&text).expect("JSON")
    }

    /// Why a command doesn't work.
    pub async fn refuses(&self, words: &[&str]) -> String {
        let output = self.output(words, "").await;
        assert!(!output.status.success(), "{} worked", words[0]);
        String::from_utf8(output.stderr).expect("text")
    }

    /// The web page's program.
    pub async fn site(&self) -> Site {
        Site::start(
            tokio::process::Command::new(env!("CARGO_BIN_EXE_connectivity-mail"))
                .args(["web", "--address", "127.0.0.1:0"])
                .env("XDG_DATA_HOME", self.local.path().join("web")),
        )
        .await
    }

    /// Writes a file on this computer.
    pub fn write(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.local.path().join(name);
        std::fs::write(&path, content).expect("writes");
        path
    }
}

/// A file for a draft.
pub fn file(name: &str, content: &'static [u8]) -> NewFile {
    NewFile {
        name: name.to_owned(),
        media_type: desk::media_type(name).to_owned(),
        content_id: None,
        content: Bytes::from_static(content),
    }
}

/// Says what Proton answered where either answer is right, because it depends
/// on the plan or isn't known.
pub fn note<T>(what: &str, answer: &Result<T, Problem>) -> bool {
    match answer {
        Ok(_) => println!("ANSWER {what}: works"),
        Err(problem) => println!("ANSWER {what}: {problem}"),
    }
    answer.is_ok()
}

/// Calls a tool as an assistant does, through the protocol.
pub async fn ask(tools: &MailTools, tool: &str, arguments: Value) -> Result<Value, String> {
    let line = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments },
    });
    let answer = app_mcp::answer(tools as &dyn Tools, &line.to_string()).await;
    let answer = answer.expect("answers");
    let result = &answer["result"];
    let text = result["content"][0]["text"].as_str().expect("text");
    if result["isError"] == true {
        return Err(text.to_owned());
    }
    Ok(serde_json::from_str(text).expect("JSON"))
}

/// What a tool that works answers.
pub async fn does(tools: &MailTools, tool: &str, arguments: Value) -> Value {
    let answer = ask(tools, tool, arguments).await;
    answer.unwrap_or_else(|problem| panic!("{tool}: {problem}"))
}

/// Waits for something that happens a little later.
pub async fn soon(what: &str, is_so: impl AsyncFn() -> bool) {
    for _ in 0..30 {
        if is_so().await {
            return;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    panic!("not in time: {what}");
}
