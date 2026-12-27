//! Mails with everything in one piece (MIME), as people outside Proton send and
//! get them.

use bytes::Bytes;
use mail_builder::headers::content_type::ContentType;
use mail_builder::mime::{BodyPart, MimePart};
use mail_parser::{MessageParser, MimeHeaders, PartType};

/// A file in a mail that has everything in one piece.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub name: String,
    pub mime_type: String,
    pub content_id: Option<String>,
    pub content: Bytes,
}

/// Such a mail, taken apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Parts {
    pub html: Option<String>,
    pub text: Option<String>,
    /// The real subject, if the one outside only stands in for it.
    pub subject: Option<String>,
    pub files: Vec<Part>,
}

/// Takes a mail apart.
pub(crate) fn parse(raw: &[u8]) -> Option<Parts> {
    let mail = MessageParser::default().parse(raw)?;
    // `body_html` makes HTML of plain text; only what was HTML counts.
    let mut html = mail.html_bodies().filter_map(|part| match &part.body {
        PartType::Html(html) => Some(html.to_string()),
        _ => None,
    });
    let text = mail.text_bodies().filter_map(|part| match &part.body {
        PartType::Text(text) => Some(text.to_string()),
        _ => None,
    });
    let text: Vec<String> = text.collect();
    let files = mail.attachments().map(|part| {
        let kind = part.content_type().map(|kind| match kind.subtype() {
            Some(sub) => format!("{}/{sub}", kind.ctype()),
            None => kind.ctype().to_owned(),
        });
        Part {
            name: part.attachment_name().unwrap_or("file").to_owned(),
            mime_type: kind.unwrap_or_else(|| "application/octet-stream".to_owned()),
            content_id: part.content_id().map(str::to_owned),
            content: Bytes::copy_from_slice(part.contents()),
        }
    });
    Some(Parts {
        subject: mail.subject().map(str::to_owned),
        files: files.collect(),
        html: html.next(),
        text: (!text.is_empty()).then(|| text.join("\n")),
    })
}

/// What a mail in HTML says, as plain text. Quotes get a `>` in front.
#[must_use]
pub fn plain(html: &str) -> String {
    // What is left is well-formed, and only `<`, `>`, `&` and the like are
    // written in another way.
    let clean = ammonia::Builder::default()
        .url_relative(ammonia::UrlRelative::Deny)
        .generic_attributes(std::collections::HashSet::new())
        .tag_attributes(std::collections::HashMap::new())
        .clean(html)
        .to_string();
    let (mut lines, mut line) = (Vec::new(), String::new());
    let (mut quotes, mut exact) = (0_usize, false);
    let mut end = |line: &mut String, quotes: usize| {
        let text = std::mem::take(line);
        let shown = format!("{}{text}", "> ".repeat(quotes));
        lines.push(shown.trim_end().to_owned());
    };
    let mut rest = &*clean;
    while !rest.is_empty() {
        if let Some(tag) = rest.strip_prefix('<') {
            let (tag, after) = tag.split_once('>').unwrap_or((tag, ""));
            rest = after;
            let closes = tag.starts_with('/');
            let name = tag.trim_start_matches('/');
            let name = name.split([' ', '/']).next().unwrap_or_default();
            let block = matches!(
                name,
                "p" | "div"
                    | "blockquote"
                    | "ul"
                    | "ol"
                    | "li"
                    | "tr"
                    | "table"
                    | "pre"
                    | "hr"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
            );
            if name == "br" || (block && !line.trim().is_empty()) {
                end(&mut line, quotes);
            }
            match (name, closes) {
                ("blockquote", false) => quotes += 1,
                ("blockquote", true) => quotes = quotes.saturating_sub(1),
                ("pre", _) => exact = !closes,
                ("li", false) => line.push_str("- "),
                ("td" | "th", true) => line.push(' '),
                ("p", true) => end(&mut line, quotes),
                _ => {}
            }
        } else {
            let at = rest.find('<').unwrap_or(rest.len());
            let (text, after) = rest.split_at(at);
            rest = after;
            for letter in unescaped(text).chars() {
                match letter {
                    '\n' if exact => end(&mut line, quotes),
                    // Any space is one space, and none starts a line.
                    ' ' | '\t' | '\r' | '\n' if !exact => {
                        if !line.is_empty() && !line.ends_with(' ') {
                            line.push(' ');
                        }
                    }
                    '\u{a0}' => line.push(' '),
                    letter => line.push(letter),
                }
            }
        }
    }
    end(&mut line, quotes);
    lines.join("\n").trim().to_owned()
}

fn unescaped(text: &str) -> String {
    let text = text.replace("&nbsp;", "\u{a0}").replace("&lt;", "<");
    let text = text.replace("&gt;", ">").replace("&quot;", "\"");
    // Last, so that nothing is read twice.
    text.replace("&amp;", "&")
}

/// Puts a mail together: `text`, `html` if it has any, and the files.
pub(crate) fn build(html: Option<&str>, text: &str, files: &[Part]) -> String {
    let (inline, attached): (Vec<&Part>, Vec<&Part>) = files
        .iter()
        .partition(|file| html.is_some() && file.content_id.is_some());
    let text = MimePart::new("text/plain; charset=utf-8", text.to_owned());
    let body = match html {
        None => text,
        Some(html) => {
            let html = MimePart::new("text/html; charset=utf-8", html.to_owned());
            let html = if inline.is_empty() {
                html
            } else {
                let parts = std::iter::once(html).chain(inline.into_iter().map(file_part));
                MimePart::new("multipart/related", BodyPart::Multipart(parts.collect()))
            };
            MimePart::new(
                "multipart/alternative",
                BodyPart::Multipart(vec![text, html]),
            )
        }
    };
    let parts = std::iter::once(body).chain(attached.into_iter().map(file_part));
    let whole = MimePart::new("multipart/mixed", BodyPart::Multipart(parts.collect()));
    let mut out = Vec::new();
    whole
        .write_part(&mut out)
        .expect("writing to memory can't fail");
    // Outlook adds this line if it isn't there, which would break the signature.
    out.extend_from_slice(b"\r\n");
    String::from_utf8(out).expect("MIME is ASCII")
}

fn file_part(file: &Part) -> MimePart<'static> {
    let kind = ContentType::new(file.mime_type.clone()).attribute("name", file.name.clone());
    let part = MimePart::new(kind, BodyPart::Binary(file.content.to_vec().into()));
    match &file.content_id {
        Some(id) => {
            let mut part = part.inline().cid(id.clone());
            // `inline` leaves the name out; it is in the content type.
            part = part.transfer_encoding("base64");
            part.contents = BodyPart::Text(wrapped(&file.content).into());
            part
        }
        None => part.attachment(file.name.clone()),
    }
}

/// Base64 in lines of 76, as MIME wants it.
fn wrapped(content: &[u8]) -> String {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(content);
    let mut out = String::with_capacity(encoded.len() + encoded.len() / 38);
    for line in encoded.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push_str("\r\n");
    }
    out
}

/// The whole mail as a file (`.eml`): its headers as they came, without those
/// about its form, and the content.
pub(crate) fn whole(header: &str, body: &str) -> String {
    let mut kept = String::with_capacity(header.len() + body.len() + 32);
    let mut keep = true;
    for line in header.lines().filter(|line| !line.is_empty()) {
        if !line.starts_with([' ', '\t']) {
            let name = line.split(':').next().unwrap_or_default().to_lowercase();
            keep = !matches!(
                &*name,
                "content-type"
                    | "content-transfer-encoding"
                    | "content-disposition"
                    | "content-id"
                    | "mime-version"
            );
        }
        if keep {
            kept.push_str(line);
            kept.push_str("\r\n");
        }
    }
    kept.push_str("MIME-Version: 1.0\r\n");
    // `body` starts with its own headers.
    kept.push_str(body);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, id: Option<&str>) -> Part {
        Part {
            name: name.to_owned(),
            mime_type: "image/png".to_owned(),
            content_id: id.map(str::to_owned),
            content: Bytes::from(vec![0, 159, 146, 150, 13, 10, 0]),
        }
    }

    #[test]
    fn what_is_put_together_comes_apart_again() {
        let html = "<p>Blåbær 👋 <img src=\"cid:pic@x\"></p>";
        let files = [file("dot.png", Some("pic@x")), file("Årsmøte.png", None)];
        let mail = build(Some(html), "Blåbær 👋", &files);
        assert!(mail.is_ascii(), "it goes through every mail server: {mail}");
        let parts = parse(mail.as_bytes()).expect("a mail");
        assert_eq!(parts.html.as_deref().map(str::trim), Some(html));
        assert_eq!(parts.text.as_deref().map(str::trim), Some("Blåbær 👋"));
        assert_eq!(parts.files, files);
    }

    #[test]
    fn a_plain_mail_stays_plain() {
        let mail = build(None, "Hello\nthere", &[]);
        let parts = parse(mail.as_bytes()).expect("a mail");
        assert_eq!(parts.html, None);
        let text = parts.text.expect("text").replace("\r\n", "\n");
        assert_eq!(text.trim(), "Hello\nthere");
    }

    #[test]
    fn a_mail_as_a_file_keeps_its_own_headers() {
        let header = "Subject: Hello\r\nReceived: from a\r\n\tby b\r\n\
                      Content-Type: multipart/encrypted;\r\n boundary=x\r\nTo: c\r\n";
        let mail = whole(header, &build(None, "Text", &[]));
        assert!(mail.starts_with(
            "Subject: Hello\r\nReceived: from a\r\n\tby b\r\nTo: c\r\nMIME-Version: 1.0\r\n"
        ));
        assert!(!mail.contains("multipart/encrypted") && !mail.contains("boundary=x"));
        let parts = parse(mail.as_bytes()).expect("a mail");
        assert_eq!(parts.subject.as_deref(), Some("Hello"));
        assert_eq!(parts.text.as_deref().map(str::trim), Some("Text"));
    }

    #[test]
    fn html_becomes_text() {
        assert_eq!(
            plain("<p>One</p><p>Two &amp; three</p>"),
            "One\n\nTwo & three"
        );
    }

    #[test]
    fn html_reads_well_as_text() {
        let html = "<style>p { color: red }</style><p>The <b>plan</b> is\n here.</p>\
                    <div>One<br>two &amp;amp; &lt;b&gt;</div><div><br></div><ul><li>a</li>\
                    <li>b</li></ul><blockquote>Before<br>that<blockquote>Long ago\
                    </blockquote></blockquote>Bye<script>alert(1)</script>";
        assert_eq!(
            plain(html),
            "The plan is here.\n\nOne\ntwo &amp; <b>\n\n- a\n- b\n> Before\n> that\n\
             > > Long ago\nBye"
        );
        assert_eq!(plain("just text"), "just text");
        assert_eq!(plain(""), "");
        assert_eq!(plain("<pre>a\n  b</pre>"), "a\n  b");
    }
}
