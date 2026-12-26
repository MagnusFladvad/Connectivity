//! Filters in Sieve (RFC 5228), the language that Proton runs them in.

/// What a condition looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The sender's address.
    Sender,
    /// The addresses it is to.
    Recipient,
    /// The subject.
    Subject,
}

/// What a filter looks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    /// Where.
    pub look: Look,
    /// Whether it must be exactly the text, or only contain it.
    pub exactly: bool,
    /// The text. Capitals don't matter.
    pub text: String,
}

/// What it does with a mail that fits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Then {
    /// Moves it to this folder: its path, or `inbox`, `archive`, `spam` or
    /// `trash`.
    pub folder: Option<String>,
    /// Adds these labels, by name.
    pub labels: Vec<String>,
    /// Marks it as read.
    pub read: bool,
    /// Stars it.
    pub star: bool,
}

fn quoted(text: &str) -> String {
    // A line break can't be in any of these headers or names.
    let text = text.replace(['\r', '\n'], " ");
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Writes a filter. All conditions must fit, or any of them.
#[must_use]
pub fn write(conditions: &[Condition], all: bool, then: &Then) -> String {
    let mut needs = vec!["fileinto"];
    if then.read || then.star {
        needs.push("imap4flags");
    }
    let needs: Vec<String> = needs.into_iter().map(quoted).collect();
    let tests: Vec<String> = conditions
        .iter()
        .map(|condition| {
            let how = if condition.exactly {
                ":is"
            } else {
                ":contains"
            };
            let text = quoted(&condition.text);
            match condition.look {
                Look::Sender => format!("address :all {how} \"From\" {text}"),
                Look::Recipient => {
                    format!("address :all {how} [\"To\", \"Cc\", \"Bcc\"] {text}")
                }
                Look::Subject => format!("header {how} \"Subject\" {text}"),
            }
        })
        .collect();
    let mut actions = Vec::new();
    // Before the mail is put anywhere, or the marks don't count.
    if then.read {
        actions.push("addflag \"\\\\Seen\";".to_owned());
    }
    if then.star {
        actions.push("addflag \"\\\\Flagged\";".to_owned());
    }
    for label in &then.labels {
        actions.push(format!("fileinto {};", quoted(label)));
    }
    match then.folder.as_deref() {
        Some(folder) => actions.push(format!("fileinto {};", quoted(folder))),
        None => actions.push("keep;".to_owned()),
    }
    let how = if all { "allof" } else { "anyof" };
    format!(
        "require [{}];\n\nif {how} ({}) {{\n    {}\n}}\n",
        needs.join(", "),
        tests.join(", "),
        actions.join("\n    ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_says_what_the_user_chose() {
        let from = Condition {
            look: Look::Sender,
            exactly: true,
            text: "news@example.org".to_owned(),
        };
        let about = Condition {
            look: Look::Subject,
            exactly: false,
            text: "50 \"off\"\nnow".to_owned(),
        };
        let then = Then {
            folder: Some("Shops/Sale".to_owned()),
            labels: vec!["Ads".to_owned()],
            read: true,
            star: false,
        };
        assert_eq!(
            write(&[from.clone(), about], true, &then),
            "require [\"fileinto\", \"imap4flags\"];\n\n\
             if allof (address :all :is \"From\" \"news@example.org\", \
             header :contains \"Subject\" \"50 \\\"off\\\" now\") {\n    \
             addflag \"\\\\Seen\";\n    fileinto \"Ads\";\n    fileinto \"Shops/Sale\";\n}\n"
        );
        let star = Then {
            star: true,
            ..Then::default()
        };
        assert!(write(&[from], false, &star).ends_with("\"\\\\Flagged\";\n    keep;\n}\n"));
    }
}
