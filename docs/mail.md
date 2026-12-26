# Mail

`connectivity-mail` shows the mail of every account in one place. So far it has Proton Mail. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md#read-and-sort-mail).

**It has not been tried with a real account yet**, so there is no package. It needs a [sign-in with the password](connectivity.md#two-ways-to-sign-in) in Connectivity. [What is tested](testing.md).

## What it does

- **Several accounts:** all inboxes, starred mails, drafts, sent mails, newsletters and searches of all accounts together, or one account alone. Each mail shows its account. When one account fails, the others go on.
- **Read:** safe HTML, conversations, files, headers, print, and save as `.eml`. It says whether a mail was end-to-end encrypted and whether the sender is certain.
- **Sort:** mark, star, archive, move, label, snooze, delete, delete by itself, filters, and rules for senders. Also for several mails at once.
- **Write:** formatted or plain text, answers and forwards, files and pictures, suggestions from your contacts and groups. Drafts save themselves.
- **Send:** now or later, with undo, a password for readers of other services, a time to live, a read receipt or your public key. Before you send, it says for each reader whether the mail is end-to-end encrypted.
- **Newsletters:** unsubscribe, or move, archive or delete all mails of one.
- **Settings** of the account, its addresses and signatures, folders and labels.

## How it protects you

- Pictures from elsewhere are not loaded until you ask, and then through Proton, so the sender does not see you. Pictures that only count readers are never loaded.
- Scripts, forms and styles that reach out of a mail are removed. They are also removed from the mail before when you answer or forward it.
- A link shows where it goes before it opens. You can turn this off in the settings.
- Reporting phishing, trusting a key and deleting for good ask first.

## What it does not do

- Move mails between accounts.
- Show contacts or a calendar beside the mail.
- Answer invitations. It links to Proton's page.
- Show the exact layout of newsletters that depend on style sheets. Use "Open in browser".
- Search in the text of mails. Proton can't read them, so it searches only subjects, names and addresses.
- Settings for keys, domains, forwarding and automatic replies. They open on Proton's page.

Proton needs a paid plan for snoozing, sending later, emptying spam and trash after 30 days, and turning off the Proton footer.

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

Mails stay at Proton. In `~/.local/share/connectivity/mail`, readable only by you:

| What | Where |
| --- | --- |
| The key of the web page | `web-key` |
| Copies of files you open and files on their way to a draft. They are **not encrypted**. Copies older than a day are deleted when Mail starts | `opened`, `received` |
