//! What a new mail starts with: the signature, and for an answer the people,
//! the subject and the mail before.

use std::fmt::Write;

use app_ui::words;

use crate::html::{from_text, to_text};
use crate::{Address, Answer, Draft, OpenMail, Person, Problem, Text};

/// Words that say that a file comes along.
const FILE_WORDS: [&str; 6] = [
    "attached",
    "attachment",
    "attaching",
    "enclosed",
    "vedlagt",
    "vedlegg",
];

/// The start of a new mail.
#[must_use]
pub fn new(from: &Address, html: bool) -> Draft {
    let mut draft = Draft {
        from: from.id.clone(),
        html,
        ..Draft::default()
    };
    draft.text = signed(from, html);
    draft
}

/// How the mail before starts in HTML. Proton's own apps look for the same, so
/// a draft can be finished in either.
const QUOTE: &str = "<div class=\"protonmail_quote\">";

/// The part of a draft that the user writes, and the mail before under it.
#[must_use]
pub fn split_quote(html: &str) -> (&str, &str) {
    html.find(QUOTE).map_or((html, ""), |at| html.split_at(at))
}

/// Room to write, and the signature.
fn signed(from: &Address, html: bool) -> String {
    let parts = [&from.signature, &from.footer];
    let parts = parts.into_iter().filter(|part| !part.trim().is_empty());
    if html {
        let mut text = "<div><br></div>".to_owned();
        for part in parts {
            let _ = write!(text, "<div><br></div><div>{part}</div>");
        }
        text
    } else {
        parts.fold("\n".to_owned(), |text, part| {
            format!("{text}\n{}\n", to_text(part).trim())
        })
    }
}

/// "Re: …" or "Fw: …", but only once.
fn subject(prefix: &str, subject: &str) -> String {
    let start = subject.get(..prefix.len());
    if start.is_some_and(|start| start.eq_ignore_ascii_case(prefix)) {
        subject.to_owned()
    } else {
        format!("{prefix} {subject}")
    }
}

/// The start of an answer. `own` are the account's addresses, and `from` the
/// one it goes from.
#[must_use]
pub fn answer(mail: &OpenMail, how: Answer, own: &[Address], from: &Address, html: bool) -> Draft {
    let mut draft = new(from, html);
    let about = &mail.mail;
    draft.subject = match how {
        Answer::Forward => subject("Fw:", &about.subject),
        Answer::Reply | Answer::ReplyAll => subject("Re:", &about.subject),
    };
    let is_own = |person: &Person| {
        let mut own = own.iter();
        own.any(|address| address.email.eq_ignore_ascii_case(&person.email))
    };
    if how != Answer::Forward {
        // An answer to one's own mail goes to the same people again.
        draft.to = if about.own {
            about.to.clone()
        } else if mail.reply_to.is_empty() {
            vec![about.from.clone()]
        } else {
            mail.reply_to.clone()
        };
    }
    if how == Answer::ReplyAll {
        let others = if about.own {
            about.cc.clone()
        } else {
            about.to.iter().chain(&about.cc).cloned().collect()
        };
        for person in others {
            let there = draft.to.iter().chain(&draft.cc);
            let mut there = there.map(|known| known.email.to_lowercase());
            if !is_own(&person) && !there.any(|known| known == person.email.to_lowercase()) {
                draft.cc.push(person);
            }
        }
    }
    draft.right_to_left = mail.right_to_left;
    draft.text.push_str(&quoted(mail, how, html));
    draft
}

/// The mail before, under the new text.
fn quoted(mail: &OpenMail, how: Answer, html: bool) -> String {
    let about = &mail.mail;
    let people = |list: &[Person]| {
        let list: Vec<String> = list.iter().map(ToString::to_string).collect();
        list.join(", ")
    };
    let head = if how == Answer::Forward {
        let mut head = format!(
            "------- Forwarded Message -------\nFrom: {}\nDate: {}\nSubject: {}\nTo: {}\n",
            about.from,
            words::time(about.time),
            about.subject,
            people(&about.to)
        );
        if !about.cc.is_empty() {
            let _ = writeln!(head, "Cc: {}", people(&about.cc));
        }
        head
    } else {
        format!("On {}, {} wrote:\n", words::time(about.time), about.from)
    };
    if html {
        let body = match &mail.text {
            // The reader's app cleans it again. Pictures from elsewhere stay
            // addresses, and nothing here loads them.
            Text::Html(text) => text.clone(),
            Text::Plain(text) => from_text(text),
            Text::Locked(_) => String::new(),
        };
        format!(
            "<div><br></div>{QUOTE}{}<blockquote type=\"cite\">{body}</blockquote></div>",
            from_text(&head)
        )
    } else {
        let body = match &mail.text {
            Text::Html(text) => to_text(text),
            Text::Plain(text) => text.clone(),
            Text::Locked(_) => String::new(),
        };
        let mut quoted = format!("\n{head}\n");
        for line in body.lines() {
            quoted.push_str("> ");
            quoted.push_str(line);
            quoted.push('\n');
        }
        quoted
    }
}

/// Reads people as they are typed: `a@example.org, Bob <b@example.org>`. A
/// comma or semicolon in quotes or in `<…>` belongs to the name.
pub fn people(typed: &str) -> Result<Vec<Person>, Problem> {
    let mut people = Vec::new();
    let (mut one, mut quoted, mut inside) = (String::new(), false, false);
    for letter in typed.chars().chain([',']) {
        match letter {
            '"' => quoted = !quoted,
            '<' if !quoted => inside = true,
            '>' if !quoted => inside = false,
            _ => {}
        }
        if matches!(letter, ',' | ';' | '\n') && !quoted && !inside {
            if !one.trim().is_empty() {
                people.push(person(one.trim())?);
            }
            one.clear();
        } else {
            one.push(letter);
        }
    }
    if !one.trim().is_empty() {
        return Err(Problem::BadEmail(
            one.trim().trim_end_matches(',').to_owned(),
        ));
    }
    Ok(people)
}

fn person(text: &str) -> Result<Person, Problem> {
    let (name, email) = match text
        .strip_suffix('>')
        .and_then(|text| text.rsplit_once('<'))
    {
        Some((name, email)) => (name.trim().trim_matches('"').trim(), email.trim()),
        None => ("", text),
    };
    let fits = email.rsplit_once('@').is_some_and(|(local, domain)| {
        !local.is_empty() && domain.contains('.') && !domain.ends_with('.')
    });
    if !fits || email.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Problem::BadEmail(text.to_owned()));
    }
    Ok(Person {
        name: name.to_owned(),
        email: email.to_owned(),
    })
}

/// People, as [`people`] reads them.
#[must_use]
pub fn typed(people: &[Person]) -> String {
    let one = |person: &Person| {
        if person.name.contains([',', ';', '<', '>']) {
            format!("\"{}\" <{}>", person.name.replace('"', ""), person.email)
        } else {
            person.to_string()
        }
    };
    people.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Whether the user wrote about a file. Only their own words count, not the
/// mail they answer.
#[must_use]
pub fn speaks_of_a_file(draft: &Draft) -> bool {
    let own = if draft.html {
        let (own, _) = split_quote(&draft.text);
        to_text(own.split("<blockquote").next().unwrap_or_default())
    } else {
        let lines = draft.text.lines();
        lines
            .filter(|line| !line.starts_with('>'))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let words = format!("{} {own}", draft.subject).to_lowercase();
    words
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| FILE_WORDS.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{address, open_mail};
    use crate::{Mail, MailId};

    fn someone(name: &str) -> Person {
        Person {
            name: name.to_owned(),
            email: format!("{name}@example.org"),
        }
    }

    fn received() -> OpenMail {
        let mail = Mail {
            id: MailId("1".to_owned()),
            subject: "Trip".to_owned(),
            from: someone("anna"),
            to: vec![someone("me"), someone("bo")],
            cc: vec![someone("Anna"), someone("cy")],
            ..Mail::default()
        };
        open_mail(mail, Text::Plain("Hello\nyou".to_owned()))
    }

    #[test]
    fn an_answer_goes_to_the_right_people() {
        let (own, mail) = ([address("me")], received());
        let start = |how| answer(&mail, how, &own, &own[0], false);
        let reply = start(Answer::Reply);
        assert_eq!(reply.to, [someone("anna")]);
        assert_eq!((reply.cc.len(), &*reply.subject), (0, "Re: Trip"));
        let all = start(Answer::ReplyAll);
        assert_eq!(all.to, [someone("anna")]);
        assert_eq!(all.cc, [someone("bo"), someone("cy")]);
        let forward = start(Answer::Forward);
        assert_eq!((forward.to.len(), &*forward.subject), (0, "Fw: Trip"));
        assert!(forward.text.contains("Forwarded Message"));
    }

    #[test]
    fn an_answer_to_oneself_goes_to_the_same_people() {
        let mut mail = received();
        mail.mail.own = true;
        mail.mail.from = someone("me");
        mail.mail.to = vec![someone("bo")];
        let own = [address("me")];
        let reply = answer(&mail, Answer::Reply, &own, &own[0], true);
        assert_eq!(reply.to, [someone("bo")]);
    }

    #[test]
    fn the_mail_before_is_quoted() {
        let (own, mail) = ([address("me")], received());
        let plain = answer(&mail, Answer::Reply, &own, &own[0], false);
        assert!(plain.text.ends_with("> Hello\n> you\n"), "{}", plain.text);
        assert!(plain.text.contains("anna <anna@example.org> wrote:"));
        let rich = answer(&mail, Answer::Reply, &own, &own[0], true);
        assert!(rich.text.contains(">Hello<br>you</blockquote>"));
        assert!(rich.text.contains("anna &lt;anna@example.org&gt;"));
        let (own_part, quote) = split_quote(&rich.text);
        assert!(!own_part.contains("Hello") && quote.contains("Hello"));
        let again = subject("Re:", &rich.subject);
        assert_eq!(again, rich.subject);
    }

    #[test]
    fn people_are_read_as_they_are_typed() {
        let read = people(" a@example.org; \"Doe, Jo\" <jo@example.org>,").expect("reads");
        assert_eq!(read.len(), 2);
        assert_eq!(read[1].name, "Doe, Jo");
        assert_eq!(people(&typed(&read)).expect("reads"), read);
        assert_eq!(people(" , ").expect("reads"), []);
        for bad in [
            "a",
            "a@b",
            "a b@example.org",
            "Jo <jo",
            "\"Jo, a@example.org",
        ] {
            assert!(matches!(people(bad), Err(Problem::BadEmail(_))), "{bad}");
        }
    }

    #[test]
    fn a_forgotten_file_is_noticed() {
        let write = |text: &str, html| Draft {
            text: text.to_owned(),
            html,
            ..Draft::default()
        };
        assert!(speaks_of_a_file(&write("The plan is Attached.", false)));
        assert!(speaks_of_a_file(&write("<b>Vedlagt</b> er planen", true)));
        assert!(!speaks_of_a_file(&write("Thanks\n> it is attached", false)));
        let answer = "Thanks<blockquote>it is attached</blockquote>";
        assert!(!speaks_of_a_file(&write(answer, true)));
        assert!(!speaks_of_a_file(&write("unattachedness", false)));
    }
}
