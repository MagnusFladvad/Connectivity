# Calendar

`connectivity-calendar` shows the calendars of every account in one place. It is made for any service. So far it can connect to Proton Calendar. You sign in with [Connectivity](connectivity.md). The pages follow the [sketches](sketches/README.md#calendar).

**It is new.** It has been tested on the real Proton with one test account. [What is tested](testing.md). Calendar needs the sign-in [with your password](connectivity.md#signing-in): the one on Proton's page is only for Drive.

## What it does

- **See:** a month, a week, the work week, three days or one, with the calendars of all accounts together. Hide a calendar, or fold an account's calendars away. When one account fails, the others go on.
- **A new account** has no calendar at first. Calendar says so, and makes one with you, also when you start with an event.
- **Time zones:** see your day as it is somewhere else (in Settings), put a second clock beside the hours, and give an event a time zone of its own.
- **Events:** add, change, duplicate and delete them, also repeating ones: this one, this and later ones, or all. A press on an empty day or half hour starts a new event there. The form shows which account and calendar it goes to, and you can choose another: at first it is the first account in your list.
- **Several accounts:** search in all of them, and copy or move events to another calendar or account.
- **Calendars:** make, change and delete them, follow a link, add public holidays, and choose where new events go, how long they are and when you are told. Proton asks for your password before a calendar is deleted or no longer followed, unless you have just signed in. It is not saved.
- **Alerts:** as notices on the desktop while the window is open. Alerts by email come from Proton itself.
- **Keyboard:** single keys turn pages, change the view and start a new event. Settings lists them, and turns them off.
- **People:** [invite people and answer invitations](#events-with-other-people).
- **Files:** import and export calendar files (.ics).

If an event was changed elsewhere since you opened it, Calendar says so and changes nothing.

**Not there yet:** sharing a calendar with someone, booking pages, making links for video calls, and importing straight from another service. A guest can't change the color or the alerts of an invitation, and an answer has no comment. The sketches also show other calendar systems, which are not there yet.

### Events with other people

- **Invite:** add people by email address when you make or change an event. Before anything is sent, Calendar shows who gets which email. Whoever uses the same service as you also gets the event in their calendar.
- **Change or cancel:** the people are told by email what changed, or that it is cancelled. When it takes place at another time, they are asked again whether they come. What only you see, such as alerts, tells nobody.
- **Repeating events** with people change for one date or for all of them, not for this one and later ones: Proton can't tell people about that.
- **Answer:** the page Invitations lists what waits for your answer. The answer is for all dates of the event, and goes to whoever invited you by email. You can change it later in the event itself.
- **Delete an invitation:** if you had said yes or maybe, whoever invited you is told that you don't come.

If an email can't be sent, nothing is changed. Emails are sent from the address that has the calendar.

## Four ways to use it

The terminal and the browser are [going away](architecture.md#how-an-app-is-used). The window and the assistant stay.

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

The assistant can do what you can, except sign in, type a password and resume a paused account. Deleting is marked, and for emails to other people the assistant is told to ask you first. Whether it does is up to the assistant. There is no trash for events.

## Where things are kept

Everything is in `~/.local/share/connectivity/calendar`, readable only by you: how the app shows the calendars (`settings.json`), and the key of the web page (`web-key`). Events are not stored on this computer.
