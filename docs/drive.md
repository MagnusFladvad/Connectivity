# Drive

`connectivity-drive` shows the files of every account in one place. So far it has Proton Drive. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md).

**It is new.** It has been tested on the real Proton with one test account, and with a second one that only received. Download rules and mounting haven't been tried on it yet. [What is tested](testing.md).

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

Drive does not sync a folder on this computer; see [Download rules](#download-rules) and [Mounting](#mounting). How long versions are kept, emails about shared files and imports from other services open on Proton's page. So do Proton documents, because they exist only there.

### Opening a file

A press on a file in the window opens it in your default program for it. While Drive fetches it, the row shows how far it is, and "Stop". Then the row says "On this computer".

- **The copy can only be read,** because changes to it would not be uploaded.
- **It is deleted when the program closes.** Some programs, such as Kate, keep running with other files open. Then the copy stays until that program quits.
- If Drive itself stops first, the copy is deleted the next time it starts.

### Adding files

Press "Upload" and choose them. If you drag more in while it asks, they are added to the list.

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

Other programs get a place in memory from which they read the file. It has a name that can't be guessed and shows no list, and a file is fetched only when it is read.

### Download rules

A rule says what stays on this computer. Every file, folder and account can have one, and "/" always has one, which is "Free up after use" until you change it. The nearest rule on the way up counts.

| Rule | What happens to the copy |
| --- | --- |
| Always keep | Fetched now and kept up to date |
| Keep after use | Stays after you have opened it |
| Free up after use | Deleted when the program closes |

Set rules from a file's or folder's menu, or in Settings, where all of them are listed.

### Mounting

"/", an account, a folder or a file can be mounted at a place on this computer, so that other programs can read, add, change and delete files there. Set it from the menu or in Settings.

**Mounts work only while Drive runs,** as a window or for an assistant. The same goes for keeping files up to date.

Where a mount differs from an ordinary folder:

- Temporary files such as `*.part` and `*.swp` stay on this computer and are gone when it is unmounted, also your own.
- Deleting a file whose changes haven't been sent yet puts only the older version in Drive's trash.
- A power cut can lose what was just written, unless the program made sure it was saved.
- A file that a program replaces long after writing the new one can turn into a new item in Drive, and the old one goes to the trash.
- A file left half written by a program that was stopped is sent as it is.
- An upload you stop is sent again with the next change, or the next time Drive starts.
- Names that appear twice, or that this computer can't use, can only be read.
- A folder with online documents in it can't be deleted.

### Columns

In Settings, choose which columns the list of files shows and in what order.

## Two ways to use it

| Way | How |
| --- | --- |
| Window | Open Connectivity Drive from the application launcher |
| AI assistant (MCP) | Let the assistant run `connectivity-drive mcp` |

An assistant writes an item in one of three ways:

| Written as | Means |
| --- | --- |
| `/Letters/a.txt` | In My files of the first account |
| `Work:/Letters/a.txt` | In the account with that name or address |
| `id:…` | Any item, also shared, deleted or on a computer. Listings show it |

### With an AI assistant

The assistant can do what you can, except sign in, resume a paused account and choose columns. Deleting for good, inviting, making links and answering invitations are marked, so that an assistant asks you first. Whether it does is up to the assistant.

## Where things are kept

Everything is in `~/.local/share/connectivity/drive`, readable only by you:

| What | Where |
| --- | --- |
| What search uses. Names are stored as Proton encrypted them | `index-….json` |
| A number that marks this computer's unfinished uploads | `install-id` |
| That you have been told once that copies are deleted | `told-of-closing` |
| Rules, mounts and columns | `settings.json` |

Files that are open are in `/run/user/…/connectivity/drive-open`, which is in memory.
