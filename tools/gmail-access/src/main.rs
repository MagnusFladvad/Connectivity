//! Tests which ways into Gmail are open to our own code.
//!
//! Without arguments, it asks the servers what they offer and signs in
//! nowhere. With `sign-in`, it asks for an address and an app password in two
//! dialogs and tries them once. It only reads: folders are opened with
//! `EXAMINE`, and no mail is sent. It prints counts and Gmail's own folder
//! marks, never addresses, labels, subjects or text.

use std::error::Error;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use zeroize::Zeroizing;

const IMAP: &str = "imap.gmail.com";
const SMTP: &str = "smtp.gmail.com";
const WEB: &str = "mail.google.com";
const API: &str = "gmail.googleapis.com";

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Tls = BufReader<StreamOwned<ClientConnection, TcpStream>>;

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => {
            without_signing_in();
            Ok(())
        }
        Some("sign-in") => with_app_password(),
        Some(_) => Err("usage: gmail-access [sign-in]".into()),
    }
}

fn without_signing_in() {
    report("IMAP", imap_offers());
    report("SMTP", smtp_offers());
    report(
        "Feed of unread mail",
        web_answers(WEB, "/mail/feed/atom", None),
    );
    report(
        "Gmail API",
        web_answers(API, "/gmail/v1/users/me/profile", None),
    );
}

fn report(name: &str, outcome: Result<Vec<String>>) {
    println!("== {name}, not signed in");
    match outcome {
        Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
        Err(error) => println!("FAILED: {error}"),
    }
}

fn imap_offers() -> Result<Vec<String>> {
    let mut imap = Imap::connect()?;
    let offers = imap.ask("CAPABILITY")?.lines;
    imap.ask("LOGOUT")?;
    Ok(offers)
}

fn smtp_offers() -> Result<Vec<String>> {
    let mut smtp = connect(SMTP, 465)?;
    smtp_answer(&mut smtp)?;
    // The first line of the answer names our own network address.
    let offers = smtp_ask(&mut smtp, "EHLO localhost")?.split_off(1);
    smtp_ask(&mut smtp, "QUIT")?;
    Ok(offers)
}

fn with_app_password() -> Result<()> {
    let address = dialog("--inputbox", "Gmail address")?;
    let typed = dialog(
        "--password",
        "App password (16 letters, not your normal password)",
    )?;
    let password = Zeroizing::new(typed.split_whitespace().collect::<String>());
    if password.len() != 16 {
        return Err("that is not an app password: it has 16 letters. Nothing was sent".into());
    }
    let plain = Zeroizing::new(format!("\0{}\0{}", address.trim(), *password));
    let plain = Zeroizing::new(STANDARD.encode(plain.as_bytes()));

    println!("== IMAP, signed in");
    // A refusal ends everything, so that a wrong password is tried only once.
    let mut imap = Imap::connect()?;
    imap.sign_in(&plain)?;
    println!("sign-in: accepted");
    imap_reads(&mut imap)?;

    println!("== SMTP, signed in");
    let mut smtp = connect(SMTP, 465)?;
    smtp_answer(&mut smtp)?;
    smtp_ask(&mut smtp, "EHLO localhost")?;
    smtp_ask(&mut smtp, &format!("AUTH PLAIN {}", *plain))?;
    println!("sign-in: accepted, nothing sent");
    smtp_ask(&mut smtp, "QUIT")?;

    println!("== Feed of unread mail, signed in");
    let basic = Zeroizing::new(format!("{}:{}", address.trim(), *password));
    let basic = Zeroizing::new(STANDARD.encode(basic.as_bytes()));
    for line in web_answers(WEB, "/mail/feed/atom", Some(&basic))? {
        println!("{line}");
    }
    Ok(())
}

fn imap_reads(imap: &mut Imap) -> Result<()> {
    for line in imap.ask("CAPABILITY")?.lines {
        println!("{line}");
    }
    let folders = imap.ask("LIST \"\" \"*\"")?.lines;
    println!("folders and labels: {}", folders.len());
    let mut all_mail = None;
    for line in &folders {
        let marks = line.split(['(', ')']).nth(1).unwrap_or_default();
        for mark in [
            "\\All",
            "\\Drafts",
            "\\Flagged",
            "\\Important",
            "\\Junk",
            "\\Sent",
            "\\Trash",
        ] {
            if marks.split(' ').any(|one| one == mark) {
                println!("folder marked {mark}: yes");
                if mark == "\\All" {
                    all_mail = line.split("\"/\" ").nth(1).map(str::to_owned);
                }
            }
        }
    }
    let inbox = imap.ask("EXAMINE INBOX")?;
    println!(
        "inbox opened for reading only: {}",
        inbox.done.contains("READ-ONLY")
    );
    let inbox_has_mail = !inbox.lines.iter().any(|line| line == "* 0 EXISTS");
    println!("inbox has mail: {inbox_has_mail}");
    for (name, search) in [
        (
            "search by Gmail's own words",
            "UID SEARCH X-GM-RAW \"newer_than:30d\"",
        ),
        ("search for unread", "UID SEARCH UNSEEN"),
    ] {
        let lines = imap.ask(search)?.lines;
        let answered = lines.iter().any(|line| line.starts_with("* SEARCH"));
        println!("{name}: answered {answered}");
    }
    if inbox_has_mail {
        let item = imap
            .ask("FETCH * (FLAGS X-GM-MSGID X-GM-THRID X-GM-LABELS RFC822.SIZE)")?
            .lines
            .join(" ");
        for field in [
            "X-GM-MSGID",
            "X-GM-THRID",
            "X-GM-LABELS",
            "RFC822.SIZE",
            "FLAGS",
        ] {
            println!("newest mail has {field}: {}", item.contains(field));
        }
    }
    imap.idle()?;
    println!("live updates (IDLE): accepted");
    if let Some(name) = all_mail {
        let opened = imap.ask(&format!("EXAMINE {name}"))?;
        println!(
            "all mail opened for reading only: {}",
            opened.done.contains("READ-ONLY")
        );
    }
    imap.ask("LOGOUT")?;
    Ok(())
}

/// Asks the user in a window, so that nothing typed ends up in a terminal.
fn dialog(kind: &str, question: &str) -> Result<Zeroizing<String>> {
    let output = Command::new("kdialog")
        .args(["--title", "Connectivity: Gmail test", kind, question])
        .output()?;
    let text = Zeroizing::new(String::from_utf8(output.stdout)?);
    let text = Zeroizing::new(text.trim_end_matches('\n').to_owned());
    if !output.status.success() || text.is_empty() || text.contains(['\r', '\n', '\0']) {
        return Err("the dialog was closed or left empty. Nothing was sent".into());
    }
    Ok(text)
}

fn connect(host: &str, port: u16) -> Result<Tls> {
    let mut last = None;
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, Duration::from_secs(10)) {
            Ok(tcp) => {
                tcp.set_read_timeout(Some(Duration::from_secs(30)))?;
                tcp.set_write_timeout(Some(Duration::from_secs(30)))?;
                let roots = RootCertStore {
                    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
                };
                #[expect(deprecated, reason = "the workspace builds rustls with ring only")]
                let provider = Arc::new(rustls::crypto::ring::default_provider());
                let config = ClientConfig::builder_with_provider(provider)
                    .with_safe_default_protocol_versions()?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                let name = ServerName::try_from(host.to_owned())?;
                let tls = ClientConnection::new(Arc::new(config), name)?;
                return Ok(BufReader::new(StreamOwned::new(tls, tcp)));
            }
            Err(error) => last = Some(error),
        }
    }
    Err(last.map_or_else(|| format!("{host} has no address").into(), Into::into))
}

fn send(tls: &mut Tls, line: &str) -> Result<()> {
    let line = Zeroizing::new(format!("{line}\r\n"));
    tls.get_mut().write_all(line.as_bytes())?;
    tls.get_mut().flush()?;
    Ok(())
}

fn read_line(tls: &mut Tls) -> Result<String> {
    let mut line = Vec::new();
    if tls.read_until(b'\n', &mut line)? == 0 {
        return Err("the server closed the connection".into());
    }
    Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
}

struct Imap {
    tls: Tls,
    count: u32,
}

struct Answer {
    lines: Vec<String>,
    done: String,
}

impl Imap {
    fn connect() -> Result<Self> {
        let mut tls = connect(IMAP, 993)?;
        let greeting = read_line(&mut tls)?;
        if !greeting.starts_with("* OK") {
            return Err("no greeting".into());
        }
        Ok(Self { tls, count: 0 })
    }

    fn ask(&mut self, command: &str) -> Result<Answer> {
        let tag = self.start(command)?;
        let verb = command.split(' ').next().unwrap_or_default();
        self.finish(&tag, verb)
    }

    fn sign_in(&mut self, plain: &str) -> Result<()> {
        let tag = self.start("AUTHENTICATE PLAIN")?;
        self.wait_for_go()?;
        send(&mut self.tls, plain)?;
        self.finish(&tag, "AUTHENTICATE")?;
        Ok(())
    }

    fn idle(&mut self) -> Result<()> {
        let tag = self.start("IDLE")?;
        self.wait_for_go()?;
        send(&mut self.tls, "DONE")?;
        self.finish(&tag, "IDLE")?;
        Ok(())
    }

    fn start(&mut self, command: &str) -> Result<String> {
        self.count += 1;
        let tag = format!("a{}", self.count);
        send(&mut self.tls, &format!("{tag} {command}"))?;
        Ok(tag)
    }

    fn wait_for_go(&mut self) -> Result<()> {
        loop {
            let line = self.line()?;
            if line.starts_with('+') {
                return Ok(());
            }
            if !line.starts_with('*') {
                return Err(format!("refused: {}", without_addresses(&line)).into());
            }
        }
    }

    fn finish(&mut self, tag: &str, verb: &str) -> Result<Answer> {
        let mut lines = Vec::new();
        loop {
            let line = self.line()?;
            let Some(done) = line
                .strip_prefix(tag)
                .and_then(|rest| rest.strip_prefix(' '))
            else {
                lines.push(line);
                continue;
            };
            if done.starts_with("OK") {
                return Ok(Answer {
                    lines,
                    done: done.to_owned(),
                });
            }
            return Err(format!("{verb} refused: {}", without_addresses(done)).into());
        }
    }

    /// One line, with any counted text (`{12}`) joined into it.
    fn line(&mut self) -> Result<String> {
        let mut line = read_line(&mut self.tls)?;
        while let Some(length) = counted_text(&line) {
            let mut text = vec![0; length];
            self.tls.read_exact(&mut text)?;
            line.push_str(&String::from_utf8_lossy(&text));
            line.push_str(&read_line(&mut self.tls)?);
        }
        Ok(line)
    }
}

fn counted_text(line: &str) -> Option<usize> {
    let (_, length) = line.strip_suffix('}')?.rsplit_once('{')?;
    length.parse().ok().filter(|length| *length <= 1 << 20)
}

fn without_addresses(text: &str) -> String {
    let words = text.split(' ').map(|word| {
        if word.contains('@') {
            "{address}"
        } else {
            word
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

fn smtp_ask(tls: &mut Tls, command: &str) -> Result<Vec<String>> {
    send(tls, command)?;
    smtp_answer(tls)
}

fn smtp_answer(tls: &mut Tls) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    loop {
        let line = read_line(tls)?;
        let last = line.as_bytes().get(3) != Some(&b'-');
        lines.push(line);
        if last {
            break;
        }
    }
    if lines[0].starts_with(['4', '5']) {
        return Err(format!("refused: {}", without_addresses(&lines.join(" "))).into());
    }
    Ok(lines)
}

/// The status and how the server wants a sign-in, nothing of the content.
fn web_answers(host: &str, path: &str, basic: Option<&str>) -> Result<Vec<String>> {
    let mut tls = connect(host, 443)?;
    let sign_in = basic.map(|basic| Zeroizing::new(format!("Authorization: Basic {basic}\r\n")));
    let sign_in = sign_in.as_ref().map_or("", |line| line.as_str());
    let request = Zeroizing::new(format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Connectivity\r\n{sign_in}Connection: close\r\n"
    ));
    send(&mut tls, &request)?;
    let mut answer = vec![read_line(&mut tls)?];
    loop {
        let line = read_line(&mut tls)?;
        let Some((name, value)) = line.split_once(':') else {
            return Ok(answer);
        };
        if name.eq_ignore_ascii_case("www-authenticate")
            || name.eq_ignore_ascii_case("content-type")
        {
            answer.push(format!("{name}:{value}"));
        } else if name.eq_ignore_ascii_case("location") {
            // What follows "?" can name the account.
            answer.push(format!(
                "{name}:{}",
                value.split('?').next().unwrap_or_default()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counted_text_is_found_only_at_the_end() {
        assert_eq!(counted_text("* LIST () \"/\" {12}"), Some(12));
        assert_eq!(counted_text("* LIST () \"/\" \"{12} a\""), None);
        assert_eq!(counted_text("{99999999999}"), None);
    }

    #[test]
    fn addresses_are_not_shown() {
        assert_eq!(
            without_addresses("NO for someone@example.com (Failure)"),
            "NO for {address} (Failure)"
        );
    }
}
