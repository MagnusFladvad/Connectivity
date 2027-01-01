# App sketches

Sketches of the first nine apps, with Proton, iCloud, Google and Microsoft as the services, in light and dark mode. All names, addresses and files in them are made up.

Connectivity, Calendar, Drive and Photos are drawn from clickable sketches, in the [design that all apps share](#shared-design). The pictures named "for each service", and those of the other apps, are older wireframes. They show features, not how the apps will look. Where an older picture differs from the shared design, the shared design counts. The apps themselves do not have it yet.

[features.md](features.md) lists every feature found for the services, which service has it, and the sketch that shows it.

Google is in Mail only, as Gmail. Its calendar, contacts, tasks, notes, files and photos are not drawn.

## Several accounts

Every app can hold several accounts for each service.

- **See:** each app opens with everything from all accounts together. The side menu lists every account. Drive opens a list of the accounts instead, because folders from different accounts do not mix well. It has combined views for recent, shared and deleted files.
- **Tell apart:** each item carries its account's name and service, such as "jo@example.org (Proton)", or "Work (Proton)" once the user has named it. The user can change the name in Connectivity.
- **Create:** a new message, event, contact, task, note, upload or album is made in a pop-up that shows which account it goes to, and the user can change it there. There is no default account to set up. A reply uses the address that received the mail.
- **Move:** something can be copied or moved to another account. The app first says what would be lost, because the services differ.
- **Settings:** what the service keeps for an account belongs to that account alone. What the app itself keeps counts for all of them.
- **Problems:** when one account fails, the others keep working.

## Options differ between services

The apps are made without knowing which services will be connected. For every feature, ask if any account could have it. If not, it belongs to the service, and the app shows it only for accounts that have it.

- A menu or panel shows only the options that the item's own account has. When items from several accounts are selected, it shows only what all of them have.
- The sketches named "for each service" put the options of the services next to each other. They are an overview for building the apps, not views in the apps.
- A service label on a button or setting means that only that service has it. "Paid" means that the service asks for a paid plan.

## Shared design

The apps are separate, but look and work alike.

- **Top bar:** the app's name, search, the app's main button, and Settings last, at the far right at every width.
- **Side menu:** the app's own places, then the accounts. A small "+" opens Connectivity to add one. "Open Connectivity" is at the bottom left. No other app has its own sign-in.
- **Accounts** have a letter, the first of their name: A, W, H. When two have the same letter, the second gets a 2, as in A2. The letter is the same wherever the account is named in the app.
- **Colors:** black and white, with thin lines. The main button is black in light mode and white in dark mode. Red is only for deleting, failures and warnings.
- **Status marks:** a small icon and a word, the same in every app: Online only, Waiting, On its way with its percent, On this computer, Paused, Failed. Another word is used where that one would be untrue, such as "Signed in" for an account.
- **Settings:** one plain list with small headings. "In every app" comes first, with light or dark and notices. Then come the app's own settings.
- **Services:** nothing in the window's frame names a service or expects one.

When something breaks, the app says what happened, keeps unsent work, and offers to open the same thing on the service's web page next to "Try again". [When something breaks](#when-something-breaks) shows this for Mail, and the other apps do the same.

## Accessibility

The sketches are drawn for [WCAG 2.2](https://www.w3.org/TR/WCAG22/) level AA, in both modes:

- Text has a contrast of at least 4.5 to 1, and control borders at least 3 to 1. This was measured in every sketch.
- Color is never the only signal. Unread, overdue and offline are also written as words. Every event names its calendar, and looks the same whatever service it is from.
- Buttons, checkboxes and switches are at least 24 pixels high and wide.
- Fields have visible labels.

Keyboard use, focus, screen readers and text resizing can only be checked in the built apps.

## Connectivity

Connectivity is the app that opens the others, and the one place to sign in.

### Your apps and accounts

- **Open** starts an app in its own window. New apps come with updates, so there is nothing to install by hand.
- The page shows nothing of what is in the apps: no mail, events or files.

![Your apps and accounts, light](light/connectivity-1-home.png)

![Your apps and accounts, dark](dark/connectivity-1-home.png)

### Sign in

It starts with choosing a service. After that, only what the service needs is asked for. The pictures go on with Proton, which asks for the password. The others use [the login in your browser](#use-a-login-from-your-browser).

One sign-in with the password covers every app the service has something for. Proton lets apps into Mail and Calendar only that way. Drive gets a session of its own from it, which may do less.

- The password is not saved. Connectivity sends Proton a proof of it, not the password.
- Proton may ask for a check that a person is there, a code or a second password. They come one at a time.
- Nothing is tried again unless the user does it.
- An account with a security key signs in on Proton's own page in the browser. That sign-in is for Drive only.
- Several Proton accounts are added one at a time.

![Sign in, light](light/connectivity-2-sign-in.png)

![Sign in, dark](dark/connectivity-2-sign-in.png)

### One account

The name and the combined views are set here.

![One account, light](light/connectivity-3-account.png)

![One account, dark](dark/connectivity-3-account.png)

### Settings of an account

One page for every service, with only the rows that the service has. A label marks what not every service has. Until it is built, the account page opens the service's own page instead. This is an older picture.

![Settings of an account, light](light/connectivity-4-settings.png)

![Settings of an account, dark](dark/connectivity-4-settings.png)

### Settings

What is the same for every account and every app on the computer. The button is at the far right of the top bar at every width, as in the other apps.

- **In every app** is for all Connectivity apps.
- **Add** lets the Claude app use every installed app. It first says what Claude can then see and change.
- The apps list the accounts in the order set here.

![Settings, light](light/connectivity-6-app-settings.png)

![Settings, dark](dark/connectivity-6-app-settings.png)

### Use a login from your browser

For iCloud, Google and Microsoft, Connectivity uses the login that is already in the user's browser. This works on desktop only. The pictures show iCloud.

Not settled yet: for Microsoft this way has been tried only for Drive, and only inside the browser. For Google it has not been tried. See what was tested for [iCloud](../apis/icloud.md), [Microsoft](../apis/microsoft.md) and [Gmail](../apis/gmail.md).

- When the browsers hold several accounts for a service, the user picks one or more of them.
- When an account is missing, the user signs in to the service in the browser, and Connectivity looks again.
- The login gives full access to the account, so the app asks the user to confirm. The other apps share it.
- It is the same login as in the browser, so signing out in one place may also sign the user out in the other.

![Use a login from your browser, light](light/connectivity-5-browser-login.png)

![Use a login from your browser, dark](dark/connectivity-5-browser-login.png)

### Account protection

A service can block an account when an app's calls look wrong to it. When there is a sign of that, Connectivity pauses the account:

- It stops all calls for that account, in every app. The other accounts keep working.
- It says what happened and offers "Open in browser", so that the user can check the account.
- The account's data stays visible, and changes wait on the computer.
- Only the user can resume the account. It never resumes by itself.

![Account protection, light](light/connectivity-7-protection.png)

![Account protection, dark](dark/connectivity-7-protection.png)

## Mail

Proton, iCloud, Gmail and Outlook.

### Read and sort mail

![Read and sort mail, light](light/mail-1-read.png)

![Read and sort mail, dark](dark/mail-1-read.png)

### Write mail

![Write mail, light](light/mail-2-write.png)

![Write mail, dark](dark/mail-2-write.png)

### Search and newsletters

![Search and newsletters, light](light/mail-3-search-newsletters.png)

![Search and newsletters, dark](dark/mail-3-search-newsletters.png)

### Message options for each service

![Message options for each service, light](light/mail-4-message-options.png)

![Message options for each service, dark](dark/mail-4-message-options.png)

### Writing, view and filter options for each service

![Writing, view and filter options for each service, light](light/mail-5-writing-options.png)

![Writing, view and filter options for each service, dark](dark/mail-5-writing-options.png)

### Settings: Proton

![Settings: Proton, light](light/mail-6-settings-proton.png)

![Settings: Proton, dark](dark/mail-6-settings-proton.png)

### Settings: iCloud

![Settings: iCloud, light](light/mail-7-settings-icloud.png)

![Settings: iCloud, dark](dark/mail-7-settings-icloud.png)

### Settings: Gmail

![Settings: Gmail, light](light/mail-8-settings-gmail.png)

![Settings: Gmail, dark](dark/mail-8-settings-gmail.png)

### Settings: Outlook

![Settings: Outlook, light](light/mail-9-settings-outlook.png)

![Settings: Outlook, dark](dark/mail-9-settings-outlook.png)

### When something breaks

![When something breaks, light](light/mail-10-problems.png)

![When something breaks, dark](dark/mail-10-problems.png)

## Calendar

For any service. An account shows its address and its service, and only the settings its service has. The services in the pictures are examples.

The pictures of calendars, sharing and booking further down that are named "for each service", and "Booking pages and settings", are older. Where they differ, the others count.

### See your calendars

![See your calendars, light](light/calendar-1-month.png)

![See your calendars, dark](dark/calendar-1-month.png)

### Week and day view

![Week and day view, light](light/calendar-1-week.png)

![Week and day view, dark](dark/calendar-1-week.png)

### Invite people

![Invite people, light](light/calendar-2-invite.png)

![Invite people, dark](dark/calendar-2-invite.png)

### Invitations

![Invitations, light](light/calendar-6-invitations.png)

![Invitations, dark](dark/calendar-6-invitations.png)

### Share a calendar

![Share a calendar, light](light/calendar-7-share.png)

![Share a calendar, dark](dark/calendar-7-share.png)

### Delete a calendar

A service may ask for the password again first. It is typed in the question itself, and not saved.

![Delete a calendar, light](light/calendar-8-delete.png)

![Delete a calendar, dark](dark/calendar-8-delete.png)

### Create or edit an event

![Create or edit an event, light](light/calendar-2-edit-event.png)

![Create or edit an event, dark](dark/calendar-2-edit-event.png)

### Event options for each service

![Event options for each service, light](light/calendar-3-event-options.png)

![Event options for each service, dark](dark/calendar-3-event-options.png)

### Calendars and sharing for each service

![Calendars and sharing for each service, light](light/calendar-4-calendars-sharing.png)

![Calendars and sharing for each service, dark](dark/calendar-4-calendars-sharing.png)

### Booking pages and settings

![Booking pages and settings, light](light/calendar-5-booking-settings.png)

![Booking pages and settings, dark](dark/calendar-5-booking-settings.png)

### Built differently

- Copying and moving are behind one button, "Copy or move", for all calendars, not only those of other accounts.
- The settings of calendars are on the app's Settings page.
- Accounts are equal and fold away at the side. There is no filter for one account, and no "Open in browser".
- A press on an empty day or half hour starts a new event there.

## Contacts

Proton, iCloud and Outlook. Proton Contacts is a panel inside the other Proton apps, but is a full app here.

### See contacts

![See contacts, light](light/contacts-1-view.png)

![See contacts, dark](dark/contacts-1-view.png)

### Create or edit a contact

![Create or edit a contact, light](light/contacts-2-edit.png)

![Create or edit a contact, dark](dark/contacts-2-edit.png)

### Contact options for each service

![Contact options for each service, light](light/contacts-3-options.png)

![Contact options for each service, dark](dark/contacts-3-options.png)

## Tasks

iCloud Reminders and Microsoft To Do. Proton has no such service.

### All tasks and an iCloud reminder

![All tasks and an iCloud reminder, light](light/tasks-1-reminders.png)

![All tasks and an iCloud reminder, dark](dark/tasks-1-reminders.png)

### A Microsoft To Do task

![A Microsoft To Do task, light](light/tasks-2-microsoft.png)

![A Microsoft To Do task, dark](dark/tasks-2-microsoft.png)

### Task options for each service

![Task options for each service, light](light/tasks-3-options.png)

![Task options for each service, dark](dark/tasks-3-options.png)

## Notes

iCloud Notes and Microsoft OneNote. Proton has no such service.

### All notes and an iCloud note

![All notes and an iCloud note, light](light/notes-1-write.png)

![All notes and an iCloud note, dark](dark/notes-1-write.png)

### Share, unlock and recover iCloud notes

![Share, unlock and recover iCloud notes, light](light/notes-2-share-lock.png)

![Share, unlock and recover iCloud notes, dark](dark/notes-2-share-lock.png)

### A Microsoft OneNote page

![A Microsoft OneNote page, light](light/notes-3-microsoft.png)

![A Microsoft OneNote page, dark](dark/notes-3-microsoft.png)

### Note options for each service

![Note options for each service, light](light/notes-4-options.png)

![Note options for each service, dark](dark/notes-4-options.png)

## Drive

Proton Drive, iCloud Drive and OneDrive.

### Files and folders

No account comes before the others. A press on a file opens it in the user's own program for it. Every row says if the file or folder is online only, on its way or on this computer. When a copy goes away again depends on its [download rule](#download-rules-mounts-and-columns).

New files are added with "Upload", or by dragging them in.

![Files and folders, light](light/drive-1-files.png)

![Files and folders, dark](dark/drive-1-files.png)

### Drive next to a file explorer

Files and folders are dragged between Drive and the file explorer in both directions, or cut, copied and pasted. Dragging moves, and Ctrl copies. Drive says so while something is dragged. When a name is taken, the app asks what to do. The file explorer in the pictures is a made-up one, not a part of Drive.

![Drive next to a file explorer, light](light/drive-5-file-explorer.png)

![Drive next to a file explorer, dark](dark/drive-5-file-explorer.png)

### Sharing

It opens over the list. It leaves out what the account's service does not have.

![Sharing, light](light/drive-2-sharing.png)

![Sharing, dark](dark/drive-2-sharing.png)

### Download rules, mounts and columns

This part is sketched and not built.

- Every file and folder has a download rule: **Always keep**, **Keep after use** or **Free up after use**. The nearest rule on the way up counts: the file, its folders, its account, then "/", which always has one. It is "Free up after use" unless it is changed.
- A file or folder can be mounted at a place on the computer, so that other programs can use it there. Its rule still counts, and unmounting deletes nothing.
- Settings lists all rules and all mounts. They can be changed there too.
- The columns of the list can be turned off and put in another order.

![Download rules, mounts and columns, light](light/drive-6-settings.png)

![Download rules, mounts and columns, dark](dark/drive-6-settings.png)

### Versions, trash and computers

Also transfers, which can be paused, cancelled and tried again.

![Versions, trash and computers, light](light/drive-3-versions-trash.png)

![Versions, trash and computers, dark](dark/drive-3-versions-trash.png)

### Drive options for each service

![Drive options for each service, light](light/drive-4-options.png)

![Drive options for each service, dark](dark/drive-4-options.png)

## Photos

iCloud Photos, and the photo parts of Proton Drive and OneDrive.

### All photos from all accounts

![All photos from all accounts, light](light/photos-1-library.png)

![All photos from all accounts, dark](dark/photos-1-library.png)

### Open photo and information

![Open photo and information, light](light/photos-2-open.png)

![Open photo and information, dark](dark/photos-2-open.png)

### Albums and sharing

![Albums and sharing, light](light/photos-3-albums-sharing.png)

![Albums and sharing, dark](dark/photos-3-albums-sharing.png)

### Photo options for each service

![Photo options for each service, light](light/photos-4-options.png)

![Photo options for each service, dark](dark/photos-4-options.png)

## Find

iCloud Find Devices, and Find my device in a Microsoft account. Proton has no such service.

### Find devices

![Find devices, light](light/find-1-map.png)

![Find devices, dark](dark/find-1-map.png)

### Device actions for each service

![Device actions for each service, light](light/find-2-actions.png)

![Device actions for each service, dark](dark/find-2-actions.png)

## Not decided yet

- Whether one browser profile can hold two iCloud logins at once. If not, the second account needs its own browser profile.
- Which items have a web address of their own in each service. This is not checked yet.
- Which map Find uses.
- Which answers from each service mean that an account is about to be blocked, and how many it takes to pause it.
- How the apps connect to the rest of KDE. For Drive, [mounts](#download-rules-mounts-and-columns) are sketched. What an earlier try taught is on the [nice-to-have list](../nice-to-have.md#accounts-as-folders-in-the-file-explorer).
