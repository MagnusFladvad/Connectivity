# Calendar

`connectivity-calendar` shows the calendars of every account in one place. It is made for any service. So far it can connect to Proton Calendar. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md#calendar).

**It has no package yet**, because it hasn't been tested with Proton. [What is tested](testing.md). Calendar needs the sign-in [with your password](connectivity.md#signing-in): the one on Proton's page is only for Drive.

## What it does

- **See:** a month, a week, the work week, three days or one, with the calendars of all accounts together. Hide a calendar, or fold an account's calendars away. When one account fails, the others go on.
- **Time zones:** see your day as it is somewhere else (in Settings), put a second clock beside the hours, and give an event a time zone of its own.
- **Events:** add, change, duplicate and delete them, also repeating ones: this one, this and later ones, or all. A press on an empty day or half hour starts a new event there.
- **Several accounts:** search in all of them, and copy or move events to another calendar or account.
- **Calendars:** make, change and delete them, follow a link, add public holidays, and choose where new events go, how long they are and when you are told.
- **Alerts:** as notices on the desktop while the window is open. Alerts by email come from Proton itself.
- **Keyboard:** single keys turn pages, change the view and start a new event. Settings lists them, and turns them off.
- **Files:** import and export calendar files (.ics).

If an event was changed elsewhere since you opened it, Calendar says so and changes nothing.

**Only in the browser so far:** inviting people, answering invitations, and changing an event that other people are part of, because they must be told by email. Also sharing calendars, booking pages, making links for video calls, and importing from another service. The sketches also show other calendar systems, which are not there yet. Calendar shows invitations and opens the right page.

## Four ways to use it

| Way | How |
| --- | --- |
| Window | Open Connectivity Calendar from the application launcher |
| Terminal | `connectivity-calendar --help` lists the commands |
| Browser | `connectivity-calendar web` prints a link. [How the link works](connectivity.md#in-a-browser-or-on-your-own-server) |
| AI assistant (MCP) | Let the assistant run `connectivity-calendar mcp` |

In the terminal and for an assistant:

| Written as | Means |
| --- | --- |
| `Personal` | The calendar with that name |
| `Work:Personal` | The one in the account with that name or address |
| `anna@example.org (Proton):Personal` | The same, when accounts at two services have one address |
| `id:…` | Any calendar or event. Listings show it. For a repeating event it also says which repeat |

### With an AI assistant

The assistant can do what you can, except sign in and resume a paused account. Deleting is marked, so that an assistant asks you first. Whether it does is up to the assistant. There is no trash for events.

## Where things are kept

Everything is in `~/.local/share/connectivity/calendar`, readable only by you: how the app shows the calendars (`settings.json`), and the key of the web page (`web-key`). Events are not stored on this computer.
