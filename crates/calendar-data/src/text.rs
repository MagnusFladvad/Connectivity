//! The text of calendar files: lines, properties and components.

use std::fmt::{self, Write};

use crate::DataError;

/// Longest line, in bytes, before it is folded.
const LINE: usize = 75;

/// A line of a calendar file: `NAME;PARAMETER=…:VALUE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// Its name, in capitals.
    pub name: String,
    /// Its parameters, names in capitals.
    pub parameters: Vec<(String, String)>,
    /// Its value as written, escapes included.
    pub value: String,
}

impl Property {
    /// A property whose value needs no escaping.
    #[must_use]
    pub fn new(name: &str, value: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            parameters: Vec::new(),
            value: value.into(),
        }
    }

    /// A property that holds a text.
    #[must_use]
    pub fn text(name: &str, value: &str) -> Self {
        Self::new(name, escaped(value))
    }

    /// Adds a parameter.
    #[must_use]
    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.parameters.push((name.to_owned(), value.into()));
        self
    }

    /// A parameter's value.
    #[must_use]
    pub fn parameter(&self, name: &str) -> Option<&str> {
        let found = self.parameters.iter().find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }

    fn parse(line: &str) -> Option<Self> {
        let mut quoted = false;
        let mut cuts = Vec::new();
        let mut colon = None;
        for (at, letter) in line.char_indices() {
            match letter {
                '"' => quoted = !quoted,
                ';' if !quoted => cuts.push(at),
                ':' if !quoted => {
                    colon = Some(at);
                    break;
                }
                _ => {}
            }
        }
        let colon = colon?;
        cuts.push(colon);
        let name = line.get(..*cuts.first()?)?.trim().to_uppercase();
        if name.is_empty() {
            return None;
        }
        let parameters = cuts.windows(2).filter_map(|pair| {
            let (name, value) = line.get(pair[0] + 1..pair[1])?.split_once('=')?;
            Some((name.trim().to_uppercase(), value.replace('"', "")))
        });
        Some(Self {
            name,
            parameters: parameters.collect(),
            value: line.get(colon + 1..)?.to_owned(),
        })
    }
}

impl fmt::Display for Property {
    /// The line, folded, without a line end.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut line = self.name.clone();
        for (name, value) in &self.parameters {
            // Neither can be written, not even in quotes.
            let value: String = value
                .chars()
                .filter(|c| *c != '"' && !c.is_control())
                .collect();
            if value.contains([':', ';', ',']) {
                write!(line, ";{name}=\"{value}\"")?;
            } else {
                write!(line, ";{name}={value}")?;
            }
        }
        write!(line, ":{}", self.value)?;
        let mut width = 0;
        for letter in line.chars().filter(|c| *c != '\r' && *c != '\n') {
            if width + letter.len_utf8() > LINE {
                f.write_str("\r\n ")?;
                width = 1;
            }
            f.write_char(letter)?;
            width += letter.len_utf8();
        }
        Ok(())
    }
}

/// A block of a calendar file, from `BEGIN:` to `END:`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Component {
    /// Its name, such as `VEVENT`.
    pub name: String,
    /// Its lines.
    pub properties: Vec<Property>,
    /// The blocks in it.
    pub components: Vec<Self>,
}

impl Component {
    /// An empty block.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// The first property with this name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == name)
    }

    /// Reads the first block of a text. Lines that make no sense are left out.
    pub fn parse(text: &str) -> Result<Self, DataError> {
        let mut open: Vec<Self> = Vec::new();
        for line in unfolded(text) {
            let Some(property) = Property::parse(&line) else {
                continue;
            };
            match property.name.as_str() {
                "BEGIN" => open.push(Self::new(&property.value.trim().to_uppercase())),
                "END" => {
                    let done = open.pop().ok_or(DataError::NotACalendar)?;
                    match open.last_mut() {
                        Some(outer) => outer.components.push(done),
                        None => return Ok(done),
                    }
                }
                _ => {
                    if let Some(inner) = open.last_mut() {
                        inner.properties.push(property);
                    }
                }
            }
        }
        Err(DataError::NotACalendar)
    }
}

impl fmt::Display for Component {
    /// The block, without a line end after it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BEGIN:{}\r\n", self.name)?;
        for property in &self.properties {
            write!(f, "{property}\r\n")?;
        }
        for component in &self.components {
            write!(f, "{component}\r\n")?;
        }
        write!(f, "END:{}", self.name)
    }
}

/// The lines of a text, with folded ones put together.
fn unfolded(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

/// A text as a value.
#[must_use]
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.replace("\r\n", "\n").chars() {
        match letter {
            '\\' | ';' | ',' => {
                out.push('\\');
                out.push(letter);
            }
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(letter),
        }
    }
    out
}

/// The text of a value.
#[must_use]
pub fn unescaped(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            out.push(letter);
            continue;
        }
        match letters.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_survives_being_written_and_read() {
        let hard =
            "Møte; kl. 10, \"rom\" 5\\6:\nå ta med 🎁 og alt annet som trengs til den lange dagen";
        let mut event = Component::new("VEVENT");
        event.properties.push(Property::text("SUMMARY", hard));
        event.properties.push(
            Property::new("ATTENDEE", "mailto:a@example.com").with("CN", "Berg, Kari: \"K\""),
        );
        let written = event.to_string();
        assert!(written.split("\r\n").all(|line| line.len() <= LINE));
        let read = Component::parse(&written).expect("works");
        assert_eq!(unescaped(&read.get("SUMMARY").expect("works").value), hard);
        let person = read.get("ATTENDEE").expect("works");
        assert_eq!(person.parameter("CN"), Some("Berg, Kari: K"));
        assert_eq!(person.value, "mailto:a@example.com");
    }

    #[test]
    fn damaged_text_gives_an_error() {
        for bad in [
            "",
            "hello",
            "BEGIN:VCALENDAR",
            "END:VCALENDAR",
            "BEGIN:A\nEND",
        ] {
            assert_eq!(Component::parse(bad), Err(DataError::NotACalendar), "{bad}");
        }
    }

    #[test]
    fn a_value_cannot_start_a_line_of_its_own() {
        let sly = Property::new("X-A", "one\r\nATTENDEE:two").with("P", "a\r\nb");
        assert_eq!(sly.to_string(), "X-A;P=ab:oneATTENDEE:two");
    }
}
