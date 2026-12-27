//! What the app asks of a service, against the real Proton on the test account
//! (`docs/testing.md`).

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]
#![allow(
    clippy::too_many_lines,
    reason = "a mail takes a while to arrive, so each is used for several checks"
)]

mod common;

use common::{DOT, Live, file, live, note, soon};
use connectivity_mail::{
    Answer, Change, Condition, Kind, Look, Mail, MailService, NewFile, NewFilter, Person, Problem,
    Protection, Query, Role, Sender, Sending, Text, Then, Verdict, Where, desk,
};

/// What a mail says, as words.
async fn words(s: &Live, mail: &Mail) -> String {
    desk::in_words(&s.mail.read(&mail.id).await.expect("opens"))
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_draft_is_saved_changed_and_discarded() {
    live(async |s| {
        let mut draft = s.draft("Draft", "<p>Hei på <b>deg</b></p>");
        draft.html = true;
        draft.cc = vec![Person {
            name: "Ærlig Øre".to_owned(),
            email: s.plus(),
        }];
        draft.bcc = vec![s.me()];
        draft.ask_receipt = true;
        let id = s.save(&draft).await;
        assert!(s.now(&id).await.is_draft());
        // Read by another program, which has to open it.
        let fresh = s.fresh().await;
        let (read, files) = fresh.open_draft(&id).await.expect("opens");
        assert_eq!((&read.subject, &read.cc), (&draft.subject, &draft.cc));
        assert_eq!(read.bcc.len(), 1);
        assert!(read.text.contains("Hei på <b>deg</b>"), "the text changed");
        assert!(read.html && read.ask_receipt && files.is_empty());

        let added = s.mail.add_file(&id, file("a.txt", b"one")).await;
        let added = added.expect("adds a file");
        let more = s.mail.add_file(&id, file("æøå.txt", b"two")).await;
        more.expect("adds another");
        s.mail.remove_file(&id, &added.id).await.expect("removes");
        "Changed".clone_into(&mut draft.text);
        draft.html = false;
        let saved = s.mail.save_draft(Some(&id), &draft, None).await;
        let saved = saved.expect("saves again");
        assert_eq!(saved.id, id);
        let names: Vec<&str> = saved.files.iter().map(|one| &*one.name).collect();
        assert_eq!(names, ["æøå.txt"]);
        let content = fresh.file(&id, &saved.files[0].id).await;
        assert_eq!(&content.expect("downloads")[..], b"two");
        let (read, _) = fresh.open_draft(&id).await.expect("opens");
        assert_eq!((&*read.text, read.html), ("Changed", false));

        let mut nobody = draft.clone();
        (nobody.to, nobody.cc, nobody.bcc) = (Vec::new(), Vec::new(), Vec::new());
        let sent = s.mail.send(&id, &nobody, &Sending::default()).await;
        assert_eq!(sent.expect_err("is to nobody"), Problem::NoRecipient);
        assert!(s.now(&id).await.is_draft());
        s.mail.discard_draft(&id).await.expect("deletes it");
        let gone = s.mail.mail(&id).await;
        assert_eq!(gone.expect_err("is gone"), Problem::Gone);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_mail_goes_out_and_is_answered() {
    live(async |s| {
        let mut draft = s.draft("Trip", "");
        draft.text = "<p>See <img src=\"cid:dot\" alt=\"a dot\"> på fjellet</p>".to_owned();
        draft.html = true;
        draft.ask_receipt = true;
        draft.attach_key = true;
        let id = s.save(&draft).await;
        let picture = NewFile {
            content_id: Some("dot".to_owned()),
            ..file("dot.png", DOT)
        };
        s.mail.add_file(&id, picture).await.expect("adds a picture");
        let plan = file("plan.txt", b"the plan");
        s.mail.add_file(&id, plan).await.expect("adds a file");
        let sent = s.mail.send(&id, &draft, &Sending::default()).await;
        sent.expect("sends");

        let mail = s.arrived(&draft.subject).await;
        let open = s.mail.read(&mail.id).await.expect("opens");
        let Text::Html(text) = &open.text else {
            panic!("the mail is not HTML");
        };
        assert!(text.contains("på fjellet"));
        assert!(open.end_to_end, "it was not encrypted all the way");
        assert_eq!(open.sender, Sender::Verified);
        assert!(open.header.contains("Subject:"));
        for (name, content) in [("dot.png", DOT), ("plan.txt", &b"the plan"[..])] {
            let one = open.files.iter().find(|one| one.name == name);
            let one = one.unwrap_or_else(|| panic!("no {name}"));
            let read = s.mail.file(&mail.id, &one.id).await.expect("downloads");
            assert_eq!(&read[..], content, "{name}");
        }
        let keys = open.files.iter().filter(|one| one.name.contains("key"));
        assert_eq!(keys.count(), 1, "the public key goes along");
        let whole = s.mail.whole(&mail.id).await.expect("writes it all");
        assert!(whole.contains("plan.txt") && whole.contains("Subject:"));
        assert!(
            s.mail
                .web_page(&mail)
                .starts_with("https://mail.proton.me/")
        );
        // Proton's page offers no receipt for one's own mail either.
        assert!(!open.wants_receipt);
        let asks = open.header.contains("Disposition-Notification-To:");
        println!("ANSWER the header asks for a receipt: {asks}");
        let _ = note("a receipt to oneself", &s.mail.send_receipt(&mail.id).await);

        let id = &mail.id;
        let mut unmarked = Vec::new();
        for (how, says) in [
            (Answer::Reply, "Ja"),
            (Answer::ReplyAll, "Alle"),
            (Answer::Forward, "Se her"),
        ] {
            let (mut answer, origin) = desk::answer(&*s.mail, id, how, Some(false))
                .await
                .expect("starts an answer");
            answer.to = vec![s.me()];
            answer.cc = Vec::new();
            answer.text = format!("{says}\n{}", answer.text);
            let saved = s.mail.save_draft(None, &answer, Some(&origin)).await;
            let saved = saved.expect("saves the answer");
            let has_plan = saved.files.iter().any(|one| one.name == "plan.txt");
            assert_eq!(has_plan, how == Answer::Forward);
            let sent = s.mail.send(&saved.id, &answer, &Sending::default()).await;
            sent.expect("sends");
            // Found by its ID: both answers have the subject that Proton
            // expects of an answer. With another one, it marked nothing.
            soon("the answer arrives", async || {
                s.now(&saved.id).await.is_in(Role::Inbox)
            })
            .await;
            let arrived = s.now(&saved.id).await;
            let text = words(s, &arrived).await;
            assert!(text.contains(says) && text.contains("på fjellet"), "{text}");
            let mark = |mail: &Mail| match how {
                Answer::Forward => mail.forwarded,
                _ => mail.answered,
            };
            if !s.is_marked(id, &format!("{how:?}"), mark).await {
                unmarked.push(how);
            }
        }
        let together = s.mail.conversation(&mail.conversation).await;
        let together = together.expect("lists").len();
        println!("ANSWER the conversation has {together} of 4 mails");
        assert!(unmarked.is_empty(), "no mark after {unmarked:?}");
        assert!(together >= 3, "{together} mails in the conversation");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_mail_is_sorted_and_deleted() {
    live(async |s| {
        let mail = s.send("Sorting", "Sort me").await;
        for read in [true, false] {
            s.change(&mail, &Change::Read(read)).await;
            assert_eq!(s.now(&mail.id).await.unread, !read);
        }
        for star in [true, false] {
            s.change(&mail, &Change::Star(star)).await;
            assert_eq!(s.now(&mail.id).await.is_in(Role::Starred), star);
        }
        let folder = s.make(Kind::Folder, "Folder", None).await;
        let folder = folder.expect("makes a folder");
        let label = s.make(Kind::Label, "Label", None).await;
        let label = label.expect("makes a label");
        s.change(&mail, &Change::Move(Where::Folder(folder.clone())))
            .await;
        s.change(&mail, &Change::Label(label.clone(), true)).await;
        let now = s.now(&mail.id).await;
        assert!(now.folders.contains(&folder) && now.folders.contains(&label));
        assert!(!now.is_in(Role::Inbox));
        for place in [&folder, &label] {
            let there = s.mail.list(&Query::all(Where::Folder(place.clone()))).await;
            let there = there.expect("lists");
            assert_eq!((there.total, &there.mails[0].id), (1, &mail.id));
        }
        s.change(&mail, &Change::Label(label.clone(), false)).await;
        assert!(!s.now(&mail.id).await.folders.contains(&label));
        for role in [Role::Archive, Role::Spam, Role::Inbox] {
            s.change(&mail, &Change::Move(Where::Role(role))).await;
            assert!(s.now(&mail.id).await.is_in(role), "{role:?}");
        }

        let expires = Change::Expire(Some(mail.time + 7 * 24 * 60 * 60));
        let set = s.mail.change(std::slice::from_ref(&mail), &expires).await;
        if note("letting a mail delete itself", &set.and_then(desk::settle)) {
            assert!(s.now(&mail.id).await.expires.is_some());
            s.change(&mail, &Change::Expire(None)).await;
            assert_eq!(s.now(&mail.id).await.expires, None);
        }

        let here = s.now(&mail.id).await;
        let refused = s
            .mail
            .change(std::slice::from_ref(&here), &Change::DeleteForever)
            .await;
        let refused = desk::settle(refused.expect("answers"));
        assert_eq!(refused.expect_err("is refused"), Problem::NotInTrash);
        s.change(&mail, &Change::Move(Where::Role(Role::Trash)))
            .await;
        let there = s.now(&mail.id).await;
        assert!(there.is_in(Role::Trash));
        s.change(&there, &Change::DeleteForever).await;
        let gone = s.mail.mail(&mail.id).await;
        assert_eq!(gone.expect_err("is gone"), Problem::Gone);
        assert!(s.mail.read(&mail.id).await.is_err());

        // Proton's lists may have it a little longer, but the app doesn't show it.
        let word = Query {
            subject: Some(s.word.clone()),
            ..Query::role(Role::All)
        };
        for (what, query) in [("the trash", Query::role(Role::Trash)), ("a search", word)] {
            let since = std::time::Instant::now();
            soon("a deleted mail leaves the lists", async || {
                let here = s.mail.list(&query).await.expect("lists").mails;
                assert!(!here.iter().any(|one| one.id == mail.id), "{what}");
                let there = s.fresh().await.list(&query).await.expect("lists").mails;
                !there.iter().any(|one| one.id == mail.id)
            })
            .await;
            let seconds = since.elapsed().as_secs();
            println!("ANSWER {what} lists a deleted mail for {seconds} s more");
        }
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn sending_waits_and_can_be_undone() {
    live(async |s| {
        s.mail
            .change_setting("undo-send", "20")
            .await
            .expect("sets");
        let draft = s.draft("Undone", "Not yet");
        let id = s.save(&draft).await;
        let sent = s.mail.send(&id, &draft, &Sending::default()).await;
        let sent = sent.expect("sends");
        assert_eq!(sent.undo_seconds, 20);
        s.mail.undo_send(&sent.id).await.expect("is undone");
        assert!(s.now(&sent.id).await.is_draft());

        let later = s.now(&sent.id).await.time + 30 * 24 * 60 * 60;
        let sending = Sending {
            at: Some(later),
            ..Sending::default()
        };
        let planned = s.mail.send(&sent.id, &draft, &sending).await;
        if note("sending later", &planned) {
            let id = planned.expect("is planned").id;
            assert!(s.now(&id).await.is_in(Role::Scheduled));
            s.mail.undo_send(&id).await.expect("is undone");
            assert!(s.now(&id).await.is_draft());
        } else {
            assert!(s.now(&sent.id).await.is_draft());
        }

        s.mail.change_setting("undo-send", "0").await.expect("sets");
        let mail = s.send("Snooze", "Come back").await;
        let gone = s.mail.undo_send(&mail.id).await;
        assert!(!note("undoing what is delivered", &gone));
        let snoozed = s.mail.snooze(&mail.conversation, Some(later)).await;
        if note("snoozing", &snoozed) {
            assert!(s.now(&mail.id).await.snoozed.is_some());
            let back = s.mail.snooze(&mail.conversation, None).await;
            back.expect("comes back");
        }
        let draft = s.draft("Short life", "I go by myself");
        let id = s.save(&draft).await;
        let sending = Sending {
            expires_in: Some(24 * 60 * 60),
            ..Sending::default()
        };
        s.mail.send(&id, &draft, &sending).await.expect("sends");
        let mail = s.arrived(&draft.subject).await;
        assert!(mail.expires.is_some());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn folders_are_made_renamed_and_deleted() {
    live(async |s| {
        let outer = s.make(Kind::Folder, "Outer", None).await;
        let outer = outer.expect("makes a folder");
        let inner = s.make(Kind::Folder, "Inner", Some(&outer)).await;
        let inner = inner.expect("makes one in it");
        let taken = s.make(Kind::Folder, "Outer", None).await;
        assert!(!note("a folder with a taken name", &taken));
        let empty = s.mail.create_folder(Kind::Label, " ", None).await;
        assert_eq!(empty.expect_err("is refused"), Problem::NoName);
        let renamed = s.mail.rename_folder(&inner, &s.named("Ny æøå")).await;
        renamed.expect("renames");
        let folders = s.fresh().await.folders().await.expect("lists");
        let inside = folders.iter().find(|one| one.id == inner);
        let inside = inside.expect("is there");
        assert_eq!(inside.parent.as_ref(), Some(&outer));
        assert!(inside.name.ends_with(&s.named("Ny æøå")));
        s.mail.delete_folder(&inner).await.expect("deletes");
        s.mail.delete_folder(&outer).await.expect("deletes");
        let folders = s.mail.folders().await.expect("lists");
        assert!(!folders.iter().any(|one| one.name.contains(&s.word)));
        let gone = s.mail.rename_folder(&inner, "x").await;
        assert_eq!(gone.expect_err("is gone"), Problem::Gone);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn filters_and_rules_sort_new_mail() {
    live(async |s| {
        let label = s.named("Sorted");
        let id = s.mail.create_folder(Kind::Label, &label, None).await;
        let id = id.expect("makes a label");
        let filter = NewFilter {
            name: s.named("Filter"),
            conditions: vec![Condition {
                look: Look::Subject,
                exactly: false,
                text: s.word.clone(),
            }],
            all: true,
            then: Then {
                folder: None,
                labels: vec![label],
                read: false,
                star: true,
            },
        };
        s.mail.create_filter(&filter).await.expect("makes a filter");
        let ours = async || {
            let filters = s.mail.filters().await.expect("lists");
            filters.into_iter().find(|one| one.name == filter.name)
        };
        let made = ours().await.expect("is there");
        assert!(made.on);
        let mail = s.send("Filtered", "Sort me").await;
        println!(
            "ANSWER filters sort mail to oneself: {}",
            mail.folders.contains(&id) && mail.is_in(Role::Starred)
        );
        s.mail
            .switch_filter(&made.id, false)
            .await
            .expect("turns it off");
        assert!(!ours().await.expect("is there").on);
        s.mail.delete_filter(&made.id).await.expect("deletes it");
        assert_eq!(ours().await, None);
        let mut nothing = filter.clone();
        nothing.conditions.clear();
        assert!(s.mail.create_filter(&nothing).await.is_err());

        // Nobody can have this address.
        let sender = format!("{}@example.org", s.word);
        for verdict in [Verdict::Spam, Verdict::Allow, Verdict::Block] {
            s.mail.set_sender(&sender, verdict).await.expect("sets");
            let rules = s.mail.sender_rules().await.expect("lists");
            let ours: Vec<_> = rules.iter().filter(|one| one.sender == sender).collect();
            assert_eq!(ours.len(), 1);
            assert_eq!(ours[0].verdict, verdict);
        }
        let rules = s.mail.sender_rules().await.expect("lists");
        let rule = rules.into_iter().find(|one| one.sender == sender);
        let rule = rule.expect("is there").id;
        s.mail.forget_sender(&rule).await.expect("deletes it");
        let rules = s.mail.sender_rules().await.expect("lists");
        assert!(!rules.iter().any(|one| one.sender == sender));
        let wrong = s.mail.set_sender("nobody", Verdict::Spam).await;
        assert!(matches!(wrong, Err(Problem::BadEmail(_))));
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn contacts_are_saved_and_their_keys_trusted() {
    live(async |s| {
        let person = Person {
            name: s.named("Åse; Test, Jr."),
            email: format!("{}@example.org", s.word),
        };
        let before = s.mail.protection(&person.email, false).await;
        assert_eq!(before.expect("answers"), Protection::Open);
        let before = s.mail.protection(&person.email, true).await;
        assert_eq!(before.expect("answers"), Protection::Password);
        let own = s.mail.protection(&s.own.email, false).await;
        assert_eq!(own.expect("answers"), Protection::SameService);
        s.mail.save_contact(&person).await.expect("saves");
        let contacts = s.fresh().await.contacts().await.expect("lists");
        assert!(contacts.iter().any(|one| one.person == person));

        // The account's own key stands in for theirs.
        let mut draft = s.draft("Key", "My key");
        draft.attach_key = true;
        let mail = s.deliver(&draft).await;
        let files = s.mail.read(&mail.id).await.expect("opens").files;
        let key = files.iter().find(|one| connectivity_mail::mcp::is_key(one));
        let key = &key.expect("a key").id;
        let key = s.mail.file(&mail.id, key).await.expect("downloads");
        let key = String::from_utf8(key.to_vec()).expect("text");
        let print = s.mail.trust_key(&person, &key).await.expect("trusts it");
        assert_eq!(print.to_lowercase(), s.own.fingerprint.to_lowercase());
        let after = s.fresh().await.protection(&person.email, false).await;
        assert_eq!(after.expect("answers"), Protection::Pgp);
        assert!(s.mail.trust_key(&person, "no key").await.is_err());
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn every_setting_can_be_changed() {
    live(async |s| {
        // All are tried before the test fails, so that one run shows them all.
        let mut refused = Vec::new();
        for before in s.mail.settings().await.expect("lists") {
            for (value, _) in &before.values {
                let changed = s.mail.change_setting(before.id, value).await;
                if before.paid && !note(before.id, &changed) {
                    continue;
                }
                if let Err(problem) = changed {
                    refused.push(format!("{} to {value}: {problem}", before.id));
                    continue;
                }
                let now = s.fresh().await.settings().await.expect("lists");
                let now = now.into_iter().find(|now| now.id == before.id);
                let now = now.expect("is there").value;
                if now != *value {
                    refused.push(format!("{} to {value}: it is {now}", before.id));
                }
            }
            if !before.paid {
                let back = s.mail.change_setting(before.id, &before.value).await;
                back.expect("is as before");
            }
        }
        assert!(s.mail.change_setting("format", "nonsense").await.is_err());
        let name = s.named("Test Æ");
        let changed = s
            .mail
            .change_address(&s.own.id, &name, "<b>Hilsen</b> meg")
            .await;
        changed.expect("changes the address");
        let own = s.fresh().await.addresses().await.expect("lists");
        let own = own.iter().find(|own| own.id == s.own.id);
        let own = own.expect("is there");
        assert_eq!(own.name, name);
        assert!(own.signature.contains("<b>Hilsen</b>"));
        let draft = desk::new_draft(&*s.mail, None, Some(true)).await;
        assert!(draft.expect("starts").text.contains("Hilsen"));
        assert!(refused.is_empty(), "{refused:#?}");
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn mails_are_found_and_changes_are_seen() {
    live(async |s| {
        assert!(!s.mail.changed().await.expect("answers"));
        let mut draft = s.draft("Searched", "Find me");
        draft.to = vec![Person {
            name: String::new(),
            email: s.plus(),
        }];
        let id = s.save(&draft).await;
        s.mail
            .add_file(&id, file("a.txt", b"a"))
            .await
            .expect("adds");
        soon("the change is seen", async || {
            s.mail.changed().await.expect("answers")
        })
        .await;
        let sent = s.mail.send(&id, &draft, &Sending::default()).await;
        sent.expect("sends");
        let mail = s.arrived(&draft.subject).await;
        s.change(&mail, &Change::Star(true)).await;
        s.change(&mail, &Change::Read(false)).await;
        let day = 24 * 60 * 60;
        let word = || Some(s.word.clone());
        let all = Query::role(Role::All);
        let finds = async |what: &str, query: Query| {
            let found = s.mail.list(&query).await.expect("lists").mails;
            let found = found.iter().any(|one| one.id == mail.id);
            assert!(found, "not found by {what}");
        };
        let ours = Query {
            subject: word(),
            ..all.clone()
        };
        finds(
            "words",
            Query {
                words: word(),
                ..all.clone()
            },
        )
        .await;
        finds(
            "the recipient",
            Query {
                to: word(),
                ..all.clone()
            },
        )
        .await;
        let from = Some(s.own.email.clone());
        finds(
            "the sender",
            Query {
                from,
                ..ours.clone()
            },
        )
        .await;
        let begin = Some(mail.time - day);
        let end = Some(mail.time + day);
        finds(
            "time",
            Query {
                begin,
                end,
                ..ours.clone()
            },
        )
        .await;
        finds(
            "being unread",
            Query {
                unread: true,
                ..ours.clone()
            },
        )
        .await;
        finds(
            "its file",
            Query {
                files: true,
                ..ours.clone()
            },
        )
        .await;
        finds(
            "its star",
            Query {
                starred: true,
                ..ours.clone()
            },
        )
        .await;
        let address = Some(s.own.id.clone());
        finds(
            "the address",
            Query {
                address,
                ..ours.clone()
            },
        )
        .await;
        let oldest_first = true;
        finds(
            "the oldest first",
            Query {
                oldest_first,
                ..ours.clone()
            },
        )
        .await;
        let early = Query {
            end: begin,
            ..ours.clone()
        };
        assert_eq!(s.mail.list(&early).await.expect("lists").mails, []);
        let far = Query { page: 9, ..ours };
        assert_eq!(s.mail.list(&far).await.expect("lists").mails, []);
    })
    .await;
}

#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn pictures_come_through_proton() {
    live(async |s| {
        s.mail.newsletters().await.expect("lists the newsletters");
        let picture = "https://www.rust-lang.org/logos/rust-logo-32x32.png";
        let picture = s.mail.picture(picture).await.expect("gets a picture");
        assert!(picture.starts_with(b"\x89PNG"));
        let missing = "https://www.rust-lang.org/connectivity-test-nothing.png";
        let missing = s.mail.picture(missing).await;
        if note("a picture that isn't there", &missing) {
            // Then it is something else, which mails must not show.
            let instead = missing.expect("is something");
            let start = String::from_utf8_lossy(&instead[..instead.len().min(12)]);
            println!("ANSWER instead of it: {} bytes, {start:?}", instead.len());
            let shown = connectivity_mail::html::data_address(&instead);
            println!("ANSWER the app would show it: {}", shown.is_some());
        }
    })
    .await;
}
