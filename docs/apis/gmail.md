# Gmail

Marks are explained in the [README](README.md). Observed on 2026-12-24 in the Gmail web app with a personal account, only looking. Calendar and Drive are in [Google Calendar and Drive](google.md).

## Two ways in

| | IMAP and SMTP (Read) | Web app calls (Observed) |
| --- | --- | --- |
| Documented | Yes, open standards | No |
| Turned on | [Always, for personal accounts](https://support.google.com/mail/answer/7126229) | |
| Sign-in without registering an app | [App password](https://support.google.com/accounts/answer/185833). Needs 2-Step Verification, and Google does not recommend it | Reuse of the browser's session |
| Can be revoked by itself | Yes. Also revoked when the account password changes | No |
| Risk | Low | The format has no names and can change at any time |

**Recommendation:** IMAP and SMTP with an app password. It is the only documented way found that avoids registering an app. "Sign in with Google" needs a registered app.

## What the servers offer without a sign-in (Tested)

Asked by [`gmail-access`](../testing.md#against-gmail) on 2027-01-01, from a home connection. Nothing was signed in.

| Way in | Answer | Sign-ins it offers |
| --- | --- | --- |
| IMAP, `imap.gmail.com:993` | Ready | `PLAIN`, `PLAIN-CLIENTTOKEN`, `XOAUTH2`, `OAUTHBEARER` |
| SMTP, `smtp.gmail.com:465` | Ready | `LOGIN`, `PLAIN`, `PLAIN-CLIENTTOKEN`, `XOAUTH`, `XOAUTH2`, `OAUTHBEARER` |
| Feed of unread mail, `mail.google.com/mail/feed/atom` | `401` | `Basic`, a name and a password |
| Gmail API, `gmail.googleapis.com` | `401` | `Bearer`, a token. That needs a registered app |

- **IMAP** also offers `IDLE` (live updates) and `X-GM-EXT-1` ([Gmail's own additions](https://developers.google.com/workspace/gmail/imap/imap-extensions): labels, conversations and Gmail's search). It did not list `MOVE`, `UIDPLUS` or `CONDSTORE`. Servers can list more after the sign-in.
- **SMTP** takes at most 35,882,577 bytes per mail, 100 recipients per mail and 1,000 mails per connection.

### Not tested

- **Signing in with an app password**, and everything behind it: folders, labels, search, live updates, the feed. An offer of `PLAIN` does not prove that a password is accepted. The test for it is written but has not run.
- **The web app's calls from our own code.** They need a copy of the browser's login. Chrome on Windows can [bind a login to the computer](https://blog.google/security/protecting-cookies-with-device-bound-session-credentials/), so that a copy stops working, and macOS is to follow. Google's text does not mention Linux (Read).
- **Changing or sending anything.**

An app password [can't be made](https://support.google.com/accounts/answer/185833) for accounts with Advanced Protection, accounts whose 2-Step Verification uses only security keys, and work or school accounts (Read).

## Web app calls (Observed)

Everything about mail goes through three addresses, all POST, under `mail.google.com/sync/u/{n}/i/`. `{n}` is the number of the signed-in account in that browser.

| Address | Seen when | Our reading of it |
| --- | --- | --- |
| `bv` | Opening Sent, searching | List of conversations for a search. A folder is also a search: Sent showed `in:sent` in the search box |
| `fd` | After a list, and when opening a message | Full content for a batch of conversations |
| `s` | After opening a message | Sync: exchanges what changed on both sides |

- **Header names:** `X-Gmail-BTAI`, `X-Google-BTD`, `X-Gmail-Storage-Request`, `X-Framework-Xsrf-Token`, `Content-Type`. The first three were not found described anywhere.
- **Bodies:** JSON arrays without key names. A value's position is its meaning, so a client has to be corrected by hand whenever Google moves something.
- **Live updates:** nothing was asked for during 30 idle seconds. The page has a connection for updates at `signaler-pa.clients6.google.com/punctual/multi-watch/channel`.
- **Search suggestions:** `mail.google.com/cloudsearch/request`.

Changing mail was not tested.

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [KartikTalwar/gmail.js](https://github.com/KartikTalwar/gmail.js) | JavaScript | MIT | Runs inside the Gmail page and reads `s`, `fd` and `bv`. The best key to the positions in the arrays |
| [pimalaya/himalaya](https://github.com/pimalaya/himalaya) | Rust | MIT or Apache-2.0 | Command-line mail client over IMAP and SMTP |
