# Drive

`connectivity-drive` shows the files of every account in one place. So far it has Proton Drive. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md).

**It is new.** It has been tested on the real Proton with one test account, and with a second one that only received. [What is tested](testing.md).

## What it does

- **Files:** open them in your own programs, add new ones, make folders, rename, move, copy, and see checksums.
- **Several accounts:** "All files" lists the accounts. Search, recent, shared and deleted files show all of them together. Copy or move to another account; Drive says first what stays behind. When one account fails, the others go on.
- **Search and Recent:** the first time, Drive reads the name of everything in the account, because the service can't search encrypted names. That took about a minute on a small account, and takes longer with more folders. The page shows how far it is, and it goes on while you do something else. After that, only what changed is read.
- **Share:** invite people to view or edit, make a link with a password and an end date, answer invitations, and leave what others share. Proton does not tell you when someone declines: they stay "invited" until you remove them.
- **Older versions:** see, open and restore them. How long Proton keeps them depends on the plan.
- **Trash:** put back or delete for good.
- **Computers:** open, rename or remove the computers that Proton's own app syncs.
- **Transfers:** see what is on its way, and stop it or try again. If a name is taken, you choose what happens; nothing is replaced without asking.

Drive does not sync a folder on this computer. How long versions are kept, emails about shared files and imports from other services open on Proton's page. So do Proton documents, because they exist only there.

### Opening a file

A press on a file in the window opens it in your default program for it. While Drive fetches it, the row shows how far it is, and "Stop". Then the row says "On this computer".

- **The copy can only be read,** because changes to it would not be uploaded.
- **It is deleted when the program closes.** Some programs, such as Kate, keep running with other files open. Then the copy stays until that program quits.
- If Drive itself stops first, the copy is deleted the next time it starts.

### Adding files

Drag files or folders into the window or the web page. If a folder is open, they go there. On other pages, such as "All files", Drive asks where.

Or press "Upload" and choose them. If you drag more in while it asks, they are added to the list.

The web page also has "Download", because a browser can't open files in your own programs.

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
| `/Letters/a.txt` | In My files of the first account |
| `Work:/Letters/a.txt` | In the account with that name or address |
| `id:…` | Any item, also shared, deleted or on a computer. Listings show it |

### With an AI assistant

The assistant can do what you can, except sign in and resume a paused account. Deleting for good, inviting, making links and answering invitations are marked, so that an assistant asks you first. Whether it does is up to the assistant.

## Where things are kept

Everything is in `~/.local/share/connectivity/drive`, readable only by you:

| What | Where |
| --- | --- |
| What search uses. Names are stored as Proton encrypted them | `index-….json` |
| A number that marks this computer's unfinished uploads | `install-id` |
| The key of the web page | `web-key` |
| That you have been told once that copies are deleted | `told-of-closing` |
| Files on their way to or from a browser. They are **not encrypted**. Copies older than a day are deleted when Drive starts | `received`, `packed` |

Files that are open are in `/run/user/…/connectivity/drive-open`, which is in memory.
