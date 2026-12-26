# Mail

`connectivity-mail` shows the mail of every account in one place, whatever service it is at. So far, Proton is the only service that is connected. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md#read-and-sort-mail).

**It is still being tested with a real account**, so there is no package yet. [What is tested](testing.md).

## What it does

- **Several accounts:** all inboxes, starred mails, drafts, sent mails, newsletters and searches of all accounts together, or one account alone. Each mail shows its account by address and service, such as "ada@example.org (Proton)". When one account fails, the others go on.
- **Read:** safe HTML, conversations, files, headers, print, and save as `.eml`. It says whether a mail was end-to-end encrypted and whether the sender is certain.
- **Sort:** mark, star, archive, move, label, snooze, delete, delete by itself, filters, and rules for senders. Also for several mails at once.
- **Write:** formatted or plain text, answers and forwards, files and pictures, suggestions from your contacts and groups. Drafts save themselves.
- **Send:** now or later, with undo, a password for readers of other services, a time to live, a read receipt or your public key. Before you send, it says for each reader whether the mail is end-to-end encrypted.
- **Newsletters:** unsubscribe, or move, archive or delete all mails of one.
- **Settings** that the account's service has, its addresses and signatures, folders and labels.

## What differs between services

The app is the same for every service. It shows only what the account's service has: an account without labels has no "Labels" in its menus. What costs money there says "Paid". When mails of several accounts are selected, you see only what all of them have. If you change the sender of a draft to an account that lacks something the draft uses, the app asks first.

| At Proton | |
| --- | --- |
| Needs a paid plan | Snoozing or sending later at a time of your own instead of the usual ones, emptying spam and trash after 30 days, and turning off the Proton footer |
| Not in Mail | Searching in the text of mails. Proton can't read them, so it searches only subjects, names and addresses |
| Needs | A [sign-in with the password](connectivity.md#signing-in) |

What each service offers is in the [feature list](sketches/features.md#mail). In the code, `services.rs` is the one place that knows which services there are, and a test fails if any other part names one.

## How it protects you

- Pictures from elsewhere are not loaded until you ask, and then through the service, so the sender does not see you. Pictures that only count readers are never loaded.
- Scripts, forms and styles that reach out of a mail are removed. They are also removed from the mail before when you answer or forward it.
- A link shows where it goes before it opens. You can turn this off in the settings.
- Reporting phishing, trusting a key and deleting for good ask first.

## What it does not do

- Move mails between accounts.
- Show contacts or a calendar beside the mail.
- Answer invitations. It links to the service's page.
- Show the exact layout of newsletters that depend on style sheets. Use "Open in browser".
- Settings for keys, domains, forwarding and automatic replies. They open on the service's page.

## Four ways to use it

| Way | How |
| --- | --- |
| Window | Open Connectivity Mail from the application launcher |
| Terminal | `connectivity-mail --help` lists the commands |
| Browser | `connectivity-mail web` prints a link. [How the link works](connectivity.md#in-a-browser-or-on-your-own-server) |
| AI assistant (MCP) | Let the assistant run `connectivity-mail mcp` |

In the terminal and for an assistant, a mail is written as `id:…`, which listings show. A draft is written, changed and sent in separate steps, so that you can look at it first.

An assistant can do what you can, except sign in and resume a paused account. Sending, deleting for good, reporting, trusting a key and unsubscribing are marked, so that an assistant asks you first. Whether it does is up to the assistant. Mails are written by others and may try to give an assistant orders.

An account that was signed in before Mail existed is off for Mail. Turn it on in Connectivity.

## Where things are kept

Mails stay at the service. In `~/.local/share/connectivity/mail`, readable only by you:

| What | Where |
| --- | --- |
| The key of the web page | `web-key` |
| Copies of files you open and files on their way to a draft. They are **not encrypted**. Copies older than a day are deleted when Mail starts | `opened`, `received` |
