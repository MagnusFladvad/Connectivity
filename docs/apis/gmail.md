# Gmail

Marks are explained in the [README](README.md). Observed on 2026-12-24 in the Gmail web app with a personal account, only looking. Other Google services have not been looked at.

## Two ways in

| | IMAP and SMTP (Read) | Web app calls (Observed) |
| --- | --- | --- |
| Documented | Yes, open standards | No |
| Turned on | [Always, for personal accounts](https://support.google.com/mail/answer/7126229) | |
| Sign-in without registering an app | [App password](https://support.google.com/accounts/answer/185833). Needs 2-Step Verification, and Google does not recommend it | Reuse of the browser's session |
| Can be revoked by itself | Yes. Also revoked when the account password changes | No |
| Risk | Low | The format has no names and can change at any time |

**Recommendation:** IMAP and SMTP with an app password. It is the only documented way found that avoids registering an app. "Sign in with Google" needs a registered app.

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
