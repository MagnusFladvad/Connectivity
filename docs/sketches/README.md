# App sketches

Desktop wireframes for the first nine apps, with Proton and iCloud as the services, in light and dark mode. They show layout and features, not final styling. All names, addresses and files in them are made up. There are no phone sketches for now.

[features.md](features.md) lists every feature found in the services' web apps and help pages, and the sketch that shows it.

## Shared layout

- Sidebar, list and open item, with search and the main action at the top. Calendar and Photos use the list area for the calendar and the photo grid.
- Items from both services appear together, and each one is labelled with its service.
- A Proton or iCloud label on a button or setting means that only that service has it. No label means that both have it, or that the whole view belongs to one service. "Paid" means that the service asks for a paid plan.
- Some sketches show menus, notices and dialogs open at the same time, so that every feature can be seen. In the app they appear one at a time.
- "Open in browser" is at the top of every app. It opens the same item or view on the service's web page, or the service's start page if the item has no web address of its own. When a view holds items from both services, it lets the user choose which one to open.
- When something breaks, the app says what happened, keeps unsent work, and offers the same link next to "Try again". [When something breaks](#when-something-breaks) shows this for Mail, and the other apps do the same.
- "Manage accounts" opens the Accounts app. No other app has its own sign-in.

## Accessibility

The sketches are drawn for [WCAG 2.2](https://www.w3.org/TR/WCAG22/) level AA, in both modes:

- Text has a contrast of at least 4.5 to 1, and control borders at least 3 to 1. This was measured in every sketch.
- Color is never the only signal. Unread, overdue and offline are also written as words. In the calendar, Proton events are filled and iCloud events are outlined.
- Buttons, checkboxes and switches are at least 24 pixels high and wide.
- Fields have visible labels.

Keyboard use, focus, screen readers and text resizing can only be checked in the built apps.

## Accounts

### Accounts and app access

![Accounts and app access, light](light/accounts-1-overview.png)

![Accounts and app access, dark](dark/accounts-1-overview.png)

### Add an account

Accounts uses the login that is already in the user's browser. This works on desktop only.

- When the browsers hold several accounts for a service, the user picks which one to use.
- When an account is missing, the user signs in to the service in the browser, and Accounts looks again.
- The login gives full access to the account, so the app asks the user to confirm. The other apps share it.
- It is the same login as in the browser, so signing out in one place may also sign the user out in the other.
- A sign-in window inside Accounts, and sign-in on phones and on the web, come later if they are needed.

![Add an account, light](light/accounts-2-sign-in.png)

![Add an account, dark](dark/accounts-2-sign-in.png)

### Security and recovery

![Security and recovery, light](light/accounts-3-security.png)

![Security and recovery, dark](dark/accounts-3-security.png)

### Proton plan, preferences and import

![Proton plan, preferences and import, light](light/accounts-4-proton-settings.png)

![Proton plan, preferences and import, dark](dark/accounts-4-proton-settings.png)

### iCloud settings

![iCloud settings, light](light/accounts-5-icloud-settings.png)

![iCloud settings, dark](dark/accounts-5-icloud-settings.png)

## Mail

### Read and sort mail

![Read and sort mail, light](light/mail-1-read.png)

![Read and sort mail, dark](dark/mail-1-read.png)

### Write mail

![Write mail, light](light/mail-2-write.png)

![Write mail, dark](dark/mail-2-write.png)

### Search, filters and newsletters

![Search, filters and newsletters, light](light/mail-3-search-newsletters.png)

![Search, filters and newsletters, dark](dark/mail-3-search-newsletters.png)

### Settings: reading and writing

![Settings: reading and writing, light](light/mail-4-settings-reading.png)

![Settings: reading and writing, dark](dark/mail-4-settings-reading.png)

### Settings: addresses, filters and keys

![Settings: addresses, filters and keys, light](light/mail-5-settings-addresses.png)

![Settings: addresses, filters and keys, dark](dark/mail-5-settings-addresses.png)

### When something breaks

![When something breaks, light](light/mail-6-problems.png)

![When something breaks, dark](dark/mail-6-problems.png)

## Calendar

### See your calendar

![See your calendar, light](light/calendar-1-month.png)

![See your calendar, dark](dark/calendar-1-month.png)

### Week and day view

![Week and day view, light](light/calendar-1-week.png)

![Week and day view, dark](dark/calendar-1-week.png)

### Create or edit an event

![Create or edit an event, light](light/calendar-2-edit-event.png)

![Create or edit an event, dark](dark/calendar-2-edit-event.png)

### Calendars, sharing and import

![Calendars, sharing and import, light](light/calendar-3-calendars-sharing.png)

![Calendars, sharing and import, dark](dark/calendar-3-calendars-sharing.png)

### Booking pages and settings

![Booking pages and settings, light](light/calendar-4-booking-settings.png)

![Booking pages and settings, dark](dark/calendar-4-booking-settings.png)

## Contacts

Proton Contacts is a panel inside the other Proton apps, but is a full app here.

### See contacts

![See contacts, light](light/contacts-1-view.png)

![See contacts, dark](dark/contacts-1-view.png)

### Edit, groups, import and export

![Edit, groups, import and export, light](light/contacts-2-edit.png)

![Edit, groups, import and export, dark](dark/contacts-2-edit.png)

## Tasks

iCloud Reminders only. Proton has no such service.

### Reminders

![Reminders, light](light/tasks-1-reminders.png)

![Reminders, dark](dark/tasks-1-reminders.png)

## Notes

iCloud only. Proton has no such service.

### Write and sort notes

![Write and sort notes, light](light/notes-1-write.png)

![Write and sort notes, dark](dark/notes-1-write.png)

### Share, unlock and recover notes

![Share, unlock and recover notes, light](light/notes-2-share-lock.png)

![Share, unlock and recover notes, dark](dark/notes-2-share-lock.png)

## Drive

### Files and folders

![Files and folders, light](light/drive-1-files.png)

![Files and folders, dark](dark/drive-1-files.png)

### Sharing

![Sharing, light](light/drive-2-sharing.png)

![Sharing, dark](dark/drive-2-sharing.png)

### Versions, trash, computers and import

![Versions, trash, computers and import, light](light/drive-3-versions-trash.png)

![Versions, trash, computers and import, dark](dark/drive-3-versions-trash.png)

## Photos

Proton Photos is part of Proton Drive, but is shown here with iCloud Photos.

### Library

![Library, light](light/photos-1-library.png)

![Library, dark](dark/photos-1-library.png)

### Open photo and information

![Open photo and information, light](light/photos-2-open.png)

![Open photo and information, dark](dark/photos-2-open.png)

### Albums and sharing

![Albums and sharing, light](light/photos-3-albums-sharing.png)

![Albums and sharing, dark](dark/photos-3-albums-sharing.png)

## Find

iCloud Find Devices only. Proton has no such service. It covers your own and your family's devices.

### Find devices

![Find devices, light](light/find-1-map.png)

![Find devices, dark](dark/find-1-map.png)

### Sound, lost mode, erase and remove

![Sound, lost mode, erase and remove, light](light/find-2-actions.png)

![Sound, lost mode, erase and remove, dark](dark/find-2-actions.png)

## Not decided yet

- Whether the login from the browser is enough to decrypt Proton data. If it is not, another way to sign in to Proton is needed sooner.
- Which items have a web address of their own in each service. This is not checked yet.
- Which map Find uses.
- How the apps connect to the rest of KDE, such as Drive files in Dolphin.
