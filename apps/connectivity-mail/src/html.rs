//! HTML that others wrote, made safe to show: no scripts, forms, styles that
//! reach outside the mail, or anything loaded from elsewhere without asking.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;

/// The largest picture that is shown in a mail.
const LARGEST_PICTURE: usize = 10_000_000;

/// Style properties that change only how the mail's own text looks.
const STYLES: &[&str] = &[
    "background-color",
    "border",
    "border-bottom",
    "border-bottom-color",
    "border-bottom-style",
    "border-bottom-width",
    "border-collapse",
    "border-color",
    "border-left",
    "border-radius",
    "border-right",
    "border-spacing",
    "border-style",
    "border-top",
    "border-width",
    "color",
    "direction",
    "display",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "list-style-type",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-width",
    "min-width",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "text-align",
    "text-decoration",
    "text-indent",
    "text-transform",
    "unicode-bidi",
    "vertical-align",
    "white-space",
    "width",
    "word-break",
];

/// Functions that a style may use. None of them loads anything.
const FUNCTIONS: &[&str] = &["rgb", "rgba", "hsl", "hsla"];

/// A mail that is safe to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    /// The HTML.
    pub html: String,
    /// The addresses of pictures from elsewhere that aren't shown.
    pub blocked: Vec<String>,
    /// How many more there were that are too small to see: they only tell the
    /// sender that the mail was read, so they are never loaded.
    pub trackers: usize,
    /// The pictures of the mail itself that the text refers to and that weren't
    /// given.
    pub missing: Vec<String>,
}

/// The kind of a picture, from its first bytes. Others, such as SVG, can hold
/// more than a picture and aren't shown.
#[must_use]
pub fn picture_type(content: &[u8]) -> Option<&'static str> {
    match content {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

/// A picture as an address that holds it.
#[must_use]
pub fn data_address(content: &[u8]) -> Option<String> {
    let kind = picture_type(content).filter(|_| content.len() <= LARGEST_PICTURE)?;
    Some(format!("data:{kind};base64,{}", BASE64.encode(content)))
}

fn is_own_picture(address: &str) -> bool {
    let kinds = ["png", "jpeg", "jpg", "gif", "webp"];
    let kind = address.strip_prefix("data:image/");
    kind.is_some_and(|rest| {
        kinds
            .iter()
            .any(|kind| rest.starts_with(&format!("{kind};")))
    })
}

/// The declarations that can't do harm.
fn clean_style(style: &str) -> Option<String> {
    let safe = |declaration: &&str| {
        let Some((name, value)) = declaration.split_once(':') else {
            return false;
        };
        let name = name.trim().to_ascii_lowercase();
        // With a backslash a word can be written so that it isn't seen here.
        if !STYLES.contains(&&*name) || value.contains(['\\', '@', '<', '/']) {
            return false;
        }
        let mut before = value.split('(');
        let _ = before.next_back();
        before.all(|text| {
            let function = text
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .next();
            function.is_some_and(|name| FUNCTIONS.contains(&&*name.to_ascii_lowercase()))
        })
    };
    let kept: Vec<&str> = style.split(';').filter(safe).map(str::trim).collect();
    (!kept.is_empty()).then(|| kept.join(";"))
}

/// Whether someone would see a picture of this size.
fn is_tracker(html: &str, address: &str) -> bool {
    // Only the tag that it is in matters.
    let Some(at) = html.find(address) else {
        return false;
    };
    let start = html[..at].rfind('<').unwrap_or(at);
    let end = html[at..].find('>').map_or(html.len(), |end| at + end);
    let tag = html[start..end].to_ascii_lowercase();
    let small = |side: &str| {
        ["0", "1"].iter().any(|size| {
            tag.contains(&format!("{side}=\"{size}\""))
                || tag.contains(&format!("{side}='{size}'"))
                || tag.contains(&format!(" {side}={size} "))
                || tag.contains(&format!("{side}:{size}px"))
                || tag.contains(&format!("{side}: {size}px"))
        })
    };
    small("width") || small("height")
}

fn unescaped(address: &str) -> String {
    address.replace("&amp;", "&")
}

/// Makes a mail safe. `pictures` are what [`data_address`] made of pictures
/// that may be shown, by their address (`https:…`) or the mail's own name for
/// them (`cid:…`).
#[must_use]
#[expect(clippy::implicit_hasher, reason = "one kind of map is enough here")]
pub fn clean(html: &str, pictures: &HashMap<String, String>) -> Cleaned {
    /// The addresses of the pictures left out.
    type Noted = Arc<Mutex<Vec<String>>>;
    fn note(noted: &Noted, address: &str) {
        let mut noted = noted.lock().unwrap_or_else(PoisonError::into_inner);
        if !noted.iter().any(|known| known == address) {
            noted.push(address.to_owned());
        }
    }
    let (blocked, missing) = (Noted::default(), Noted::default());
    // The cleaner keeps the filter, so it gets its own.
    let (pictures, out_blocked, out_missing) =
        (pictures.clone(), Arc::clone(&blocked), Arc::clone(&missing));
    let filter = move |element: &str, attribute: &str, value: &str| -> Option<String> {
        match (element, attribute) {
            ("img", "src") => {
                if let Some(shown) = pictures.get(value) {
                    return Some(shown.clone());
                }
                if is_own_picture(value) {
                    return Some(value.to_owned());
                }
                if value.starts_with("cid:") {
                    note(&out_missing, value);
                } else if value.starts_with("https:") || value.starts_with("http:") {
                    note(&out_blocked, value);
                }
                None
            }
            ("a", "href") => {
                let known = ["https:", "http:", "mailto:"];
                let safe = known.iter().any(|scheme| {
                    let start = value.get(..scheme.len());
                    start.is_some_and(|start| start.eq_ignore_ascii_case(scheme))
                });
                safe.then(|| value.to_owned())
            }
            (_, "style") => clean_style(value),
            _ => Some(value.to_owned()),
        }
    };
    let mut cleaner = ammonia::Builder::default();
    cleaner
        .add_tags(["center", "font", "u", "s", "strike", "big"])
        .add_generic_attributes(["style", "dir", "align", "valign", "bgcolor"])
        .add_tag_attributes("font", ["color", "face", "size"])
        .add_tag_attributes("table", ["width", "border", "cellpadding", "cellspacing"])
        .add_tag_attributes("td", ["width", "height"])
        .add_tag_attributes("th", ["width", "height"])
        .url_schemes(HashSet::from(["http", "https", "mailto", "cid", "data"]))
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .set_tag_attribute_value("a", "target", "_blank")
        .attribute_filter(move |element, attribute, value| {
            filter(element, attribute, value).map(Cow::Owned)
        });
    let safe = cleaner.clean(html).to_string();
    let noted = |noted: &Noted| noted.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let source = unescaped(html);
    let blocked = noted(&blocked).into_iter();
    let (trackers, blocked): (Vec<String>, Vec<String>) =
        blocked.partition(|address| is_tracker(&source, address));
    Cleaned {
        html: safe,
        trackers: trackers.len(),
        blocked,
        missing: noted(&missing),
    }
}

/// Makes a mail safe to send on, as the mail before under an answer. Its
/// pictures stay addresses, but those that only count readers go.
#[must_use]
pub fn to_quote(html: &str) -> String {
    let first = clean(html, &HashMap::new());
    let kept = first.blocked.into_iter().chain(first.missing);
    clean(
        html,
        &kept.map(|address| (address.clone(), address)).collect(),
    )
    .html
}

/// Puts the headings of a mail below those of the page, for screen readers.
/// They keep their size through a class. `html` is what [`clean`] made.
#[must_use]
pub fn with_lower_headings(html: &str) -> String {
    let mut html = html.to_owned();
    // From the last on, so that none is moved twice.
    for level in (1..=6).rev() {
        let lower = (level + 2).min(6);
        let start = format!("<h{lower} class=\"as-h{level}\"");
        html = html
            .replace(&format!("</h{level}>"), &format!("</h{lower}>"))
            .replace(&format!("<h{level} "), &format!("{start} "))
            .replace(&format!("<h{level}>"), &format!("{start}>"));
    }
    html
}

/// Gives pictures without a description one that says so, for screen readers.
/// `html` is what [`clean`] made.
#[must_use]
pub fn with_descriptions(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find("<img") {
        let (before, tag) = rest.split_at(at);
        out.push_str(before);
        // A value in quotes may have a ">" too.
        let mut quoted = false;
        let end = tag.find(|c| {
            quoted ^= c == '"';
            c == '>' && !quoted
        });
        let (tag, after) = tag.split_at(end.unwrap_or(tag.len()));
        out.push_str(tag);
        if !tag.contains(" alt=\"") {
            // One that nobody could see is not worth a word.
            let small = ["width=\"1\"", "height=\"1\"", "width=\"0\"", "height=\"0\""];
            let hidden = small.iter().any(|size| tag.contains(size));
            let text = if hidden {
                ""
            } else {
                "Image without a description"
            };
            out.push_str(" alt=\"");
            out.push_str(text);
            out.push('"');
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Text as HTML.
#[must_use]
pub fn from_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace("\r\n", "\n")
        .replace('\n', "<br>")
}

/// The words of HTML, as plain text.
#[must_use]
pub fn to_text(html: &str) -> String {
    proton_mail::plain(html)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(html: &str) -> Cleaned {
        clean(html, &HashMap::new())
    }

    #[test]
    fn nothing_that_runs_stays() {
        for bad in [
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<a href=\"javascript:alert(1)\">x</a>",
            "<a href=\" JaVaScRiPt:alert(1)\">x</a>",
            "<a href=\"data:text/html,<script>alert(1)</script>\">x</a>",
            "<svg onload=alert(1)><script>alert(1)</script></svg>",
            "<iframe src=\"https://example.org\"></iframe>",
            "<form action=\"https://example.org\"><input name=password></form>",
            "<style>body { display: none }</style>",
            "<link rel=stylesheet href=\"https://example.org/a.css\">",
            "<meta http-equiv=refresh content=\"0;url=https://example.org\">",
            "<object data=\"https://example.org\"></object>",
            "<base href=\"https://example.org\">",
        ] {
            let html = cleaned(bad).html.to_ascii_lowercase();
            for word in [
                "script",
                "alert",
                "onerror",
                "onload",
                "iframe",
                "form",
                "input",
                "style",
                "example.org",
                "meta",
                "object",
                "base",
                "data:",
            ] {
                assert!(!html.contains(word), "{bad} became {html}");
            }
        }
    }

    #[test]
    fn what_is_sent_on_is_safe_and_keeps_its_pictures() {
        let mail = "<script>x</script></blockquote></div>Hi\
                    <img src=\"cid:a\"><img src=\"https://example.org/a.png\">\
                    <img src=\"https://example.org/t.gif\" width=\"1\" height=\"1\">";
        let quote = to_quote(mail);
        assert!(quote.starts_with("Hi<img"), "{quote}");
        assert!(
            quote.contains("cid:a") && quote.contains("a.png"),
            "{quote}"
        );
        assert!(!quote.contains("t.gif"), "{quote}");
    }

    #[test]
    fn headings_go_below_those_of_the_page() {
        assert_eq!(
            with_lower_headings("<h1>a</h1><h3 dir=\"rtl\">b</h3><h6>c</h6>"),
            "<h3 class=\"as-h1\">a</h3><h5 class=\"as-h3\" dir=\"rtl\">b</h5>\
             <h6 class=\"as-h6\">c</h6>"
        );
    }

    #[test]
    fn every_picture_has_a_description() {
        let html = "<img alt=\"a > b\"><b>x</b><img title=\"1 > 0\">y<img alt=\"\">";
        assert_eq!(
            with_descriptions(html),
            "<img alt=\"a > b\"><b>x</b>\
             <img title=\"1 > 0\" alt=\"Image without a description\">y<img alt=\"\">"
        );
    }

    #[test]
    fn nothing_is_loaded_without_asking() {
        let mail = "<img src=\"https://example.org/a.png?x=1&amp;y=2\" width=\"600\">\
                    <img src=\"https://example.org/t.gif\" width=\"1\" height=\"1\">\
                    <img src=\"cid:logo\"><img src=\"/there.png\">\
                    <div style=\"background: url(https://example.org/b.png)\" \
                    background=\"https://example.org/c.png\">x</div>";
        let shown = cleaned(mail);
        assert!(!shown.html.contains("example.org"), "{}", shown.html);
        assert_eq!(shown.blocked, ["https://example.org/a.png?x=1&y=2"]);
        assert_eq!(shown.trackers, 1);
        assert_eq!(shown.missing, ["cid:logo"]);
        let png = data_address(b"\x89PNG....").expect("a picture");
        let pictures = HashMap::from([
            ("cid:logo".to_owned(), png.clone()),
            (shown.blocked[0].clone(), png.clone()),
        ]);
        let shown = clean(mail, &pictures);
        assert_eq!(shown.html.matches(&png).count(), 2);
        assert_eq!((shown.blocked.len(), shown.missing.len()), (0, 0));
    }

    #[test]
    fn a_mail_cannot_draw_over_the_app() {
        assert_eq!(
            clean_style("position: fixed; color: red; top: 0; z-index: 9"),
            Some("color: red".to_owned())
        );
        for bad in [
            "color: url(https://example.org)",
            "color: u\\72l(https://example.org)",
            "background-color: image-set('x' 1x)",
            "width: expression(alert(1))",
            "position: absolute",
            "@import 'x'",
            "",
        ] {
            assert_eq!(clean_style(bad), None, "{bad}");
        }
        assert_eq!(
            clean_style("color:rgb(1, 2, 3);margin:0 auto"),
            Some("color:rgb(1, 2, 3);margin:0 auto".to_owned())
        );
    }

    #[test]
    fn links_open_outside_and_say_nothing_about_the_reader() {
        let html = cleaned("<a href=\"https://example.org\">x</a>").html;
        assert!(html.contains("target=\"_blank\"") && html.contains("noreferrer"));
    }

    #[test]
    fn only_pictures_are_pictures() {
        assert_eq!(picture_type(b"<svg xmlns='x'>"), None);
        assert_eq!(picture_type(b"\xFF\xD8\xFF\xE0"), Some("image/jpeg"));
        assert_eq!(data_address(&[0; 9]), None);
    }

    #[test]
    fn plain_text_stays_text() {
        assert_eq!(from_text("a <b>\nc"), "a &lt;b&gt;<br>c");
    }
}
