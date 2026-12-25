//! Just enough of vCard 4 (RFC 6350) to read and add what mail needs, and to
//! leave everything else as it is.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;

/// One line of a card, such as `item1.EMAIL;PREF=1:a@example.org`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub group: Option<String>,
    /// In capitals.
    pub name: String,
    /// With the `;` in front, or empty.
    parameters: String,
    /// As written, with its escapes.
    value: String,
}

impl Line {
    pub fn new(group: Option<&str>, name: &str, parameters: &str, value: &str) -> Self {
        Self {
            group: group.map(str::to_owned),
            name: name.to_owned(),
            parameters: parameters.to_owned(),
            value: value.to_owned(),
        }
    }

    /// Its text, without the escapes.
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut letters = self.value.chars();
        while let Some(letter) = letters.next() {
            match (letter, letter == '\\') {
                (_, true) => match letters.next() {
                    Some('n' | 'N') => text.push('\n'),
                    Some(other) => text.push(other),
                    None => {}
                },
                (letter, false) => text.push(letter),
            }
        }
        text
    }

    /// The bytes in it, if it is a `data:` address.
    pub fn data(&self) -> Option<Vec<u8>> {
        let (_, encoded) = self.value.split_once(";base64,")?;
        BASE64.decode(encoded.trim()).ok()
    }
}

/// A card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Card(pub Vec<Line>);

/// A text as a value.
pub(crate) fn escaped(text: &str) -> String {
    let mut value = String::new();
    for letter in text.chars() {
        match letter {
            '\n' => value.push_str("\\n"),
            '\r' => {}
            ',' | ';' | '\\' => {
                value.push('\\');
                value.push(letter);
            }
            letter => value.push(letter),
        }
    }
    value
}

impl Card {
    pub fn parse(text: &str) -> Self {
        // A long line goes on in the next, after a space.
        let text = text.replace("\r\n", "\n");
        let text = text.replace("\n ", "").replace("\n\t", "");
        let lines = text.lines().filter_map(|line| {
            // The value starts at the first colon outside quotes.
            let mut quoted = false;
            let at = line.find(|letter| {
                quoted ^= letter == '"';
                letter == ':' && !quoted
            })?;
            let (key, value) = (&line[..at], &line[at + 1..]);
            let split = key.find(';').unwrap_or(key.len());
            let (name, parameters) = key.split_at(split);
            let (group, name) = match name.split_once('.') {
                Some((group, name)) => (Some(group), name),
                None => (None, name),
            };
            let name = name.to_uppercase();
            if matches!(&*name, "BEGIN" | "END" | "VERSION") {
                return None;
            }
            Some(Line::new(group, &name, parameters, value))
        });
        Self(lines.collect())
    }

    pub fn write(&self) -> String {
        let mut text = String::from("BEGIN:VCARD\r\nVERSION:4.0\r\n");
        for line in &self.0 {
            let group = line.group.as_ref().map(|group| format!("{group}."));
            let whole = format!(
                "{}{}{}:{}",
                group.unwrap_or_default(),
                line.name,
                line.parameters,
                line.value
            );
            fold(&whole, &mut text);
        }
        text.push_str("END:VCARD");
        text
    }

    /// The group of an address.
    pub fn group_of(&self, email: &str) -> Option<&str> {
        let line = self
            .0
            .iter()
            .find(|line| line.name == "EMAIL" && line.text().trim().eq_ignore_ascii_case(email))?;
        line.group.as_deref()
    }

    /// The lines with this name in a group.
    pub fn in_group<'a>(&'a self, group: &str, name: &str) -> impl Iterator<Item = &'a Line> {
        let of = move |line: &&Line| {
            line.name == name
                && line
                    .group
                    .as_deref()
                    .is_some_and(|is| is.eq_ignore_ascii_case(group))
        };
        self.0.iter().filter(of)
    }
}

/// Writes a line in pieces of at most 75 bytes.
fn fold(line: &str, out: &mut String) {
    let mut length = 0;
    for letter in line.chars() {
        if length + letter.len_utf8() > 75 {
            out.push_str("\r\n ");
            length = 1;
        }
        out.push(letter);
        length += letter.len_utf8();
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_read_and_written_as_it_was() {
        let text = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN;PREF=1:Åse\\, Jr\r\n\
                    item1.EMAIL;TYPE=\"a:b\":a@example.org\r\n\
                    item1.KEY;PREF=1:data:application/pgp-keys;base64,YWJj\r\nEND:VCARD";
        let card = Card::parse(text);
        assert_eq!(card.write(), text);
        assert_eq!(card.0[0].text(), "Åse, Jr");
        assert_eq!(card.group_of("A@example.org"), Some("item1"));
        let key = card.in_group("ITEM1", "KEY").next().expect("a key");
        assert_eq!(key.data().as_deref(), Some(&b"abc"[..]));
    }

    #[test]
    fn long_lines_are_folded_and_unfolded() {
        let long = "æ".repeat(100);
        let card = Card(vec![Line::new(None, "NOTE", "", &escaped(&long))]);
        let text = card.write();
        assert!(text.lines().all(|line| line.len() <= 76), "{text}");
        assert_eq!(Card::parse(&text), card);
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(escaped("a,b;c\\d\ne"), "a\\,b\\;c\\\\d\\ne");
        let line = Line::new(None, "NOTE", "", &escaped("a,b;c\\d\ne"));
        assert_eq!(line.text(), "a,b;c\\d\ne");
    }
}
