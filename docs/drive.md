# Drive

`connectivity-drive` shows the files of every account in one place. So far it has Proton Drive. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md).

**It is new.** It has been tested on the real Proton with one test account, and with a second one that only received. [What is tested](testing.md).

## What it does

- **Files:** open them in your own programs, add new ones, make folders, rename, move, copy, and see checksums.
- **Several accounts:** "All files" lists the accounts. Search, recent, shared and deleted files show all of them together. Copy or move to another account; Drive says first what stays behind. When one account fails, the others go on. An account whose drive was never opened at the service has none yet, and Drive says so.
- **Search and Recent:** the first time, Drive reads the name of everything in the account, because the service can't search encrypted names. That took about a minute on a small account, and takes longer with more folders. The page shows how far it is, and it goes on while you do something else. After that, only what changed is read.
- **Share:** invite people to view or edit, make a link with a password and an end date, answer invitations, and leave what others share. Proton does not tell you when someone declines: they stay "invited" until you remove them.
- **Older versions:** see, open and restore them. How long Proton keeps them depends on the plan.
- **Trash:** put back or delete for good.
- **Computers:** open, rename or remove the computers that Proton's own app syncs.
- **Moving files** between Drive and your file explorer, by dragging or with the keyboard. [How](#moving-files)
- **Transfers:** see what is on its way, and stop it or try again. If a name is taken, you choose what happens; nothing is replaced without asking.

Drive does not sync a folder on this computer. How long versions are kept, emails about shared files and imports from other services open on Proton's page. So do Proton documents, because they exist only there.

### Opening a file

A press on a file in the window opens it in your default program for it. While Drive fetches it, the row shows how far it is, and "Stop". Then the row says "On this computer".

- **The copy can only be read,** because changes to it would not be uploaded.
- **It is deleted when the program closes.** Some programs, such as Kate, keep running with other files open. Then the copy stays until that program quits.
- If Drive itself stops first, the copy is deleted the next time it starts.

### Adding files

Press "Upload" and choose them. If you drag more in while it asks, they are added to the list.

The web page also has "Download", because a browser can't open files in your own programs.

### Moving files

Drag files and folders between Drive and your file explorer, in either direction, or onto folders and accounts inside Drive. On pages without one folder, such as "All files", Drive asks where.

**Dragging moves. Hold Ctrl to copy.** The original goes only after everything has arrived. An original in Drive goes to Drive's trash, so you can put it back. One on your computer is deleted.

| To | Do this |
| --- | --- |
| Select several | Ctrl+click or Shift+click, or Ctrl+A for all |
| Cut, copy and paste, also to and from the file explorer | Ctrl+X, Ctrl+C, Ctrl+V |
| Rename, delete | F2, Delete |
| Undo a delete or a move inside an account | Ctrl+Z, while Drive shows "Undo" |
| Take back a cut | Esc |

- **If a name is taken,** you choose: skip, keep both, or a new version ("Replace" on your computer). One answer can be for all of them. A folder is put together with the one that is there.
- **What others share with you** is copied, not moved.
- **Online documents,** such as Proton Docs, stay where they are.
- **On Wayland,** hold Ctrl before the pointer leaves Drive's window. After that, Drive isn't told of the key.
- **GNOME Files copies** what is dragged to it, and the original stays in Drive. Cut and paste moves there too.
- **The web page** takes files that are dragged in, and copies them. A browser can't move files out.

Other programs get a place in memory from which they read the file. It has a name that can't be guessed and shows no list, and a file is fetched only when it is read.

## Approved, and not built yet

The [sketch](sketches/README.md) shows both.

- **Download rules.** A file or folder can have one: always keep it on this computer, keep it after use, or free it up after use. What is in a folder follows the folder's rule unless it has its own.
- **Folders on the computer.** A folder can be mounted, so that other programs see it as a folder on the computer, and can add, move and delete files there. What an [earlier try](nice-to-have.md#accounts-as-folders-in-the-file-explorer) taught is written down.

## Four ways to use it

The terminal and the browser are [going away](architecture.md#how-an-app-is-used). The window and the assistant stay.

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
