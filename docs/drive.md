# Drive

`connectivity-drive` shows the files of every account in one place. So far it has Proton Drive. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md).

**It is new.** It has been tested on the real Proton with one test account, and with a second one that only received. [What is tested](testing.md).

## What it does

- **Files:** open, preview, upload and download files and folders, make folders, rename, move, copy, and see checksums.
- **Several accounts:** search, recent, shared and deleted files of all accounts together. Copy or move to another account; Drive says first what stays behind. When one account fails, the others go on.
- **Share:** invite people to view or edit, make a link with a password and an end date, answer invitations, and leave what others share. Proton does not tell you when someone declines: they stay "invited" until you remove them.
- **Older versions:** see, download and restore them. How long Proton keeps them depends on the plan.
- **Trash:** put back or delete for good. "Empty the trash" deletes only the items it showed you.
- **Computers:** open, rename or remove the computers that Proton's own app syncs.
- **Transfers:** pause, cancel and try again. If a name is taken, you choose what happens; nothing is replaced without asking.

- **In the file manager:** Drive's settings have a switch for each account, "Show in the file manager". It is off from the start. [How it works](#in-the-file-manager).

Drive does not sync a folder on this computer. New documents and spreadsheets, how long versions are kept, emails about shared files and imports from other services open on Proton's page. So do Proton documents, because they exist only there.

"Open" in the window opens a copy that can only be read, because changes to it would not be uploaded.

## Four ways to use it

| Way | How |
| --- | --- |
| Window | Open Connectivity Drive from the application launcher |
| Terminal | `connectivity-drive --help` lists the commands |
| Browser | `connectivity-drive web` prints a link. [How the link works](connectivity.md#in-a-browser-or-on-your-own-server) |
| AI assistant (MCP) | Let the assistant run `connectivity-drive mcp` |

In the terminal and for an assistant, an item is written in one of three ways:

| Written as | Means |
| --- | --- |
| `/Letters/a.txt` | In My files of the default account |
| `Work:/Letters/a.txt` | In the account with that name or address |
| `id:…` | Any item, also shared, deleted or on a computer. Listings show it |

### In the file manager

An account that is switched on in Drive's settings is a folder under "Remote" in Dolphin, named after its service and address. It works the same for every service.

- **Read only.** Change files in Drive itself.
- **Nothing is saved on the computer.** The folder and what is read are kept in memory only. A program reads just the parts of a file that it needs, so a large video starts without waiting for all of it.
- **Every program you run can read it,** until you switch it off.
- **No previews and no search index.** Programs that make them would save copies on the computer, so they get no content.
- **What is new appears** when you open the folder again or refresh it.
- Documents that exist only at the service are listed, but open only in the browser.
- It is there again when you sign in to the computer.

The folder is in `/run/user/…/connectivity/drive`. The system lists its kind as `sshfs`, because KDE knows only a few kinds of online folders. A small program in the background, `connectivity-drive folders`, shows it and runs only while an account is switched on.

### With an AI assistant

The assistant can do what you can, except sign in and resume a paused account. Deleting for good, inviting, making links and answering invitations are marked, so that an assistant asks you first. Whether it does is up to the assistant.

## Where things are kept

Everything is in `~/.local/share/connectivity/drive`, readable only by you:

| What | Where |
| --- | --- |
| What search uses. Names are stored as Proton encrypted them | `index-….json` |
| A number that marks this computer's unfinished uploads | `install-id` |
| The key of the web page | `web-key` |
| Which accounts the file manager shows | `folders.json` |
| Copies made by "Open" and files on their way to or from a browser. They are **not encrypted**. Copies older than a day are deleted when Drive starts | `opened`, `received`, `packed` |
