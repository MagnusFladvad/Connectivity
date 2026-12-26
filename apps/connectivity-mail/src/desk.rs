//! What the window, the command line and assistants do in the same way.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use app_ui::files::{free_path, local_name};
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use futures_util::StreamExt;

use crate::html::{self, Cleaned};
use crate::{
    Address, Answer, Draft, Each, Folder, Kind, MailFile, MailId, MailService, NewFile, OpenMail,
    Origin, Problem, Role, Setting, Text, Where, letter,
};

/// The most pictures that are fetched for one mail.
const MOST_PICTURES: usize = 100;
/// How many of them at a time.
const PICTURES_AT_ONCE: usize = 4;

/// Whether a setting of the account is on; `false` if the service lacks it.
#[must_use]
pub fn is_on(settings: &[Setting], id: &str) -> bool {
    let found = settings.iter().find(|setting| setting.id == id);
    found.is_some_and(Setting::is_on)
}

/// Whether the user writes with formatting.
#[must_use]
pub fn writes_html(settings: &[Setting]) -> bool {
    let format = settings.iter().find(|setting| setting.id == "format");
    format.is_none_or(|format| format.value != "plain")
}

/// The address to write from: the one asked for, by ID or in words, else the
/// first that can send.
pub fn sender(own: &[Address], wanted: Option<&str>) -> Result<Address, Problem> {
    let mut usable = own.iter().filter(|address| address.can_send);
    let found = match wanted {
        Some(wanted) => usable
            .find(|own| own.id.0 == wanted || own.email.eq_ignore_ascii_case(wanted))
            .ok_or_else(|| Problem::Other(format!("The account can't send from {wanted}."))),
        None => usable
            .next()
            .ok_or_else(|| Problem::Other("The account has no address that can send.".to_owned())),
    };
    found.cloned()
}

/// The start of a new mail.
pub async fn new_draft(
    mail: &dyn MailService,
    from: Option<&str>,
    html: Option<bool>,
) -> Result<Draft, Problem> {
    let (own, settings) = futures_util::try_join!(mail.addresses(), mail.settings())?;
    let html = html.unwrap_or_else(|| writes_html(&settings));
    let mut draft = letter::new(&sender(&own, from)?, html);
    draft.attach_key = is_on(&settings, "attach-key");
    let direction = settings.iter().find(|setting| setting.id == "direction");
    draft.right_to_left = direction.is_some_and(|direction| direction.value == "rtl");
    Ok(draft)
}

/// The start of an answer to a mail, from the address that got it.
pub async fn answer(
    mail: &dyn MailService,
    id: &MailId,
    how: Answer,
    html: Option<bool>,
) -> Result<(Draft, Origin), Problem> {
    let (open, own, settings) =
        futures_util::try_join!(mail.read(id), mail.addresses(), mail.settings())?;
    let html = html.unwrap_or_else(|| writes_html(&settings));
    let from = sender(&own, Some(&open.mail.address.0)).or_else(|_| sender(&own, None))?;
    let mut draft = letter::answer(&open, how, &own, &from, html);
    draft.attach_key = is_on(&settings, "attach-key");
    // A forwarded mail has all its files. An answer only has the pictures that
    // its quote shows.
    let shown = |file: &&MailFile| {
        let id = file.content_id.as_ref();
        how == Answer::Forward
            || (html && id.is_some_and(|id| draft.text.contains(&format!("cid:{id}"))))
    };
    let files = open.files.iter().filter(shown);
    let origin = Origin {
        mail: id.clone(),
        how,
        files: files.map(|file| file.id.clone()).collect(),
    };
    Ok((draft, origin))
}

/// Pictures that a mail may show, by their address.
pub type Pictures = HashMap<String, String>;

/// Gets the pictures that a mail has with it and its text refers to.
pub async fn own_pictures(
    mail: &dyn MailService,
    id: &MailId,
    files: &[MailFile],
    missing: &[String],
) -> Pictures {
    let mut pictures = Pictures::new();
    for address in missing.iter().take(MOST_PICTURES) {
        let name = address.trim_start_matches("cid:");
        let file = files
            .iter()
            .find(|file| file.content_id.as_deref() == Some(name));
        let Some(file) = file else { continue };
        match mail.file(id, &file.id).await {
            Ok(content) => {
                if let Some(shown) = html::data_address(&content) {
                    pictures.insert(address.clone(), shown);
                }
            }
            Err(problem) => tracing::debug!(%problem, "can't show a picture"),
        }
    }
    pictures
}

/// Gets pictures from elsewhere, through the service. Those that can't be had
/// are left out.
pub async fn remote_pictures(mail: &dyn MailService, addresses: &[String]) -> Pictures {
    let get = |address: String| async move {
        match mail.picture(&address).await {
            Ok(content) => Some((address, html::data_address(&content)?)),
            Err(problem) => {
                tracing::debug!(%problem, "can't load a picture");
                None
            }
        }
    };
    let wanted: Vec<String> = addresses.iter().take(MOST_PICTURES).cloned().collect();
    futures_util::stream::iter(wanted)
        .map(get)
        .buffered(PICTURES_AT_ONCE)
        .filter_map(std::future::ready)
        .collect()
        .await
}

/// The text of a mail, safe to show.
#[must_use]
pub fn shown(mail: &OpenMail, pictures: &Pictures) -> Cleaned {
    let mut shown = match &mail.text {
        Text::Html(text) => html::clean(text, pictures),
        Text::Plain(text) => html::clean(&linked(&html::from_text(text)), pictures),
        Text::Locked(_) => Cleaned::default(),
    };
    shown.html = html::with_lower_headings(&html::with_descriptions(&shown.html));
    shown
}

/// Makes links of the addresses in plain text that is HTML already.
fn linked(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find("https://").or_else(|| rest.find("http://")) {
        let (before, link) = rest.split_at(at);
        out.push_str(before);
        let end = link
            .find(|c: char| c.is_whitespace() || c == '<')
            .into_iter()
            .chain(
                ["&gt;", "&lt;", "&quot;"]
                    .iter()
                    .filter_map(|end| link.find(end)),
            )
            .min();
        let (link, after) = link.split_at(end.unwrap_or(link.len()));
        let address = link.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        let end = &link[address.len()..];
        let _ = write!(out, "<a href=\"{address}\">{address}</a>{end}");
        rest = after;
    }
    out.push_str(rest);
    out
}

/// A mail as plain text.
#[must_use]
pub fn in_words(mail: &OpenMail) -> String {
    match &mail.text {
        Text::Html(text) => html::to_text(text),
        Text::Plain(text) => text.clone(),
        Text::Locked(why) => why.clone(),
    }
}

/// The folder with this name or ID. The ones that every account has go by
/// their English names.
pub fn find_folder(folders: &[Folder], given: &str) -> Result<Where, Problem> {
    let wanted = given.trim().to_lowercase();
    if let Some((role, _)) = Role::ALL
        .iter()
        .find(|(_, name)| name.to_lowercase() == wanted)
    {
        return Ok(Where::Role(*role));
    }
    let mut fitting = folders
        .iter()
        .filter(|folder| folder.id.0 == given || folder.name.to_lowercase() == wanted);
    match (fitting.next(), fitting.next()) {
        (Some(folder), None) => Ok(Where::Folder(folder.id.clone())),
        (Some(_), Some(_)) => Err(Problem::Other(format!(
            "Several folders or labels are called {given}. Use the ID."
        ))),
        (None, _) => Err(Problem::Other(format!(
            "There is no folder or label {given}."
        ))),
    }
}

/// The folders and labels of the user, which can be renamed and deleted.
pub fn made_by_user(folders: &[Folder]) -> impl Iterator<Item = &Folder> {
    let own = |folder: &&Folder| matches!(folder.kind, Kind::Folder | Kind::Label);
    folders.iter().filter(own)
}

/// Reads a time in the user's time zone: `2026-12-31 08:00`, or a day, which
/// means its start or its end.
pub fn time(text: &str, end_of_day: bool) -> Result<i64, Problem> {
    let text = text.trim();
    let time = NaiveDateTime::parse_from_str(&text.replace('T', " "), "%Y-%m-%d %H:%M");
    let time = time.ok().or_else(|| {
        let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
        if end_of_day {
            day.and_hms_opt(23, 59, 59)
        } else {
            day.and_hms_opt(0, 0, 0)
        }
    });
    let time = time.and_then(|time| Local.from_local_datetime(&time).earliest());
    time.map(|time| time.timestamp()).ok_or_else(|| {
        Problem::Other(format!(
            "{text} is not a time such as 2026-12-31 or 2026-12-31 08:00."
        ))
    })
}

/// A time that is still to come.
pub fn later(text: &str) -> Result<i64, Problem> {
    let time = time(text, false)?;
    if time <= Local::now().timestamp() {
        return Err(Problem::Other(format!("{} is over already.", text.trim())));
    }
    Ok(time)
}

/// The kind of content that a file name promises.
#[must_use]
pub fn media_type(name: &str) -> &'static str {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    match &*ending.unwrap_or_default().to_lowercase() {
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "md" => "text/markdown",
        "html" | "htm" => "text/html",
        "ics" => "text/calendar",
        "vcf" => "text/vcard",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "json" => "application/json",
        "asc" => "application/pgp-keys",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        _ => "application/octet-stream",
    }
}

/// Reads a file on this computer for a draft, if it has at most `largest`
/// bytes.
pub async fn local_file(path: &Path, largest: u64) -> Result<NewFile, Problem> {
    let size = tokio::fs::metadata(path).await?.len();
    if size > largest {
        return Err(Problem::TooLarge);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(NewFile {
        media_type: media_type(&name).to_owned(),
        name: name.into_owned(),
        content_id: None,
        content: tokio::fs::read(path).await?.into(),
    })
}

/// Writes something into a folder of the user, next to what is there. The name
/// may come from someone else.
pub async fn save(folder: &Path, name: &str, content: &[u8]) -> Result<PathBuf, Problem> {
    tokio::fs::create_dir_all(folder).await?;
    let path = free_path(folder, &local_name(name));
    let mut file = tokio::fs::File::create_new(&path).await?;
    tokio::io::AsyncWriteExt::write_all(&mut file, content).await?;
    file.sync_all().await?;
    Ok(path)
}

/// The name of a mail as a file.
#[must_use]
pub fn file_name(mail: &OpenMail, ending: &str) -> String {
    let subject = mail.mail.subject.trim();
    let subject = if subject.is_empty() { "mail" } else { subject };
    local_name(&format!("{subject}.{ending}"))
}

/// The user's folder for downloads.
#[must_use]
pub fn downloads() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| ".".into())
}

/// One answer for what happened to several mails.
pub fn settle(each: Each) -> Result<(), Problem> {
    let all = each.len();
    let mut problems: Vec<Problem> = each.into_iter().filter_map(|(_, r)| r.err()).collect();
    match problems.len() {
        0 => Ok(()),
        1 if all == 1 => Err(problems.remove(0)),
        failed => Err(Problem::Other(format!(
            "{failed} of {all} did not work. The first: {}",
            problems[0]
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{address, open_mail};
    use crate::{FolderId, Mail};

    #[test]
    fn folders_are_found_by_name() {
        let folder = |id: &str, name: &str| Folder {
            id: FolderId(id.to_owned()),
            name: name.to_owned(),
            kind: Kind::Folder,
            color: None,
            parent: None,
            total: 0,
            unread: 0,
        };
        let all = [
            folder("a==", "Travel"),
            folder("b==", "Twice"),
            folder("c==", "twice"),
        ];
        let found = |given| find_folder(&all, given);
        assert_eq!(found("INBOX"), Ok(Where::Role(Role::Inbox)));
        let travel = Where::Folder(FolderId("a==".to_owned()));
        assert_eq!(found("travel"), Ok(travel.clone()));
        assert_eq!(found("a=="), Ok(travel));
        assert!(found("Twice").is_err() && found("b==").is_ok());
        assert!(found("none").is_err());
    }

    #[test]
    fn times_are_read_in_the_users_zone() {
        let shown = |text, end| app_ui::words::time(time(text, end).expect("a time"));
        assert_eq!(shown("2026-12-31 08:15", false), "2026-12-31 08:15");
        assert_eq!(shown("2026-12-31T08:15", true), "2026-12-31 08:15");
        assert_eq!(shown("2026-12-31", true), "2026-12-31 23:59");
        assert_eq!(shown("2026-12-31", false), "2026-12-31 00:00");
        for bad in ["", "soon", "2026-02-30", "31.12.2026"] {
            assert!(time(bad, false).is_err(), "{bad}");
        }
        assert!(later("2020-01-01").is_err());
    }

    #[test]
    fn plain_text_gets_links_and_nothing_else() {
        let mail = open_mail(
            Mail::default(),
            Text::Plain("See https://example.org/a?b=1&c=2. <script>x</script>".to_owned()),
        );
        let html = shown(&mail, &Pictures::new()).html;
        assert!(
            html.contains("href=\"https://example.org/a?b=1&amp;c=2\""),
            "{html}"
        );
        assert!(
            html.contains("</a>. &lt;script&gt;x&lt;/script&gt;"),
            "{html}"
        );
    }

    #[test]
    fn a_mail_goes_only_from_an_address_that_can_send() {
        let mut old = address("old");
        old.can_send = false;
        let own = [old, address("me")];
        assert_eq!(sender(&own, None).map(|a| a.name), Ok("me".to_owned()));
        assert!(sender(&own, Some("old@example.org")).is_err());
        assert!(sender(&own, Some("ME@example.org")).is_ok());
        assert!(sender(&[], None).is_err());
    }

    #[tokio::test]
    async fn what_is_saved_replaces_nothing_and_stays_in_the_folder() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = save(folder.path(), "../a.txt", b"1").await.expect("saves");
        let second = save(folder.path(), "../a.txt", b"2").await.expect("saves");
        assert_ne!(first, second);
        assert_eq!(first.parent(), Some(folder.path()));
        assert_eq!(std::fs::read(first).expect("reads"), b"1");
    }
}
