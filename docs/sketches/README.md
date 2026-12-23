# App sketches

Wireframes for the first nine apps, with Proton and iCloud as the services. They show layout and features, not final styling. All names, addresses and files in them are made up.

Each picture shows the desktop app, the phone app and the phone app with one item open. The web version uses the desktop layout on wide screens and the phone layout on narrow ones.

## Shared layout

- Desktop: sidebar, list and open item, with search and the main action at the top. Calendar and Photos use the list area for the month and the photo grid.
- Phone: one of these at a time. The menu button opens the sidebar, and actions sit at the bottom.
- Items from both services appear together, and each one is labelled with its service.
- "Manage accounts" opens the Accounts app. No other app has its own sign-in.

## Accessibility

The sketches are drawn for [WCAG 2.2](https://www.w3.org/TR/WCAG22/) level AA:

- Text and control borders are drawn with enough contrast.
- Color is never the only signal. Unread, overdue and offline are also written as words. Services have text labels, except in the month view, where Proton events are filled and iCloud events are outlined. The open event names its service.
- Buttons are 44 pixels high, and checkboxes are 24 pixels.
- Fields have visible labels, and swiping always has a button alternative.

Keyboard use, focus, screen readers and text resizing can only be checked in the built apps.

## Accounts

![Accounts](accounts.png)

Adding an account:

![Adding an account](accounts-sign-in.png)

## Mail

![Mail](mail.png)

## Calendar

![Calendar](calendar.png)

## Contacts

![Contacts](contacts.png)

## Tasks

iCloud Reminders only. Proton has no such service.

![Tasks](tasks.png)

## Notes

iCloud only. Proton has no such service.

![Notes](notes.png)

## Drive

![Drive](drive.png)

## Photos

Proton Photos is part of Proton Drive, but is shown here with iCloud Photos.

![Photos](photos.png)

## Find

iCloud Find Devices only. Proton has no such service. It covers your own and your family's devices.

![Find](find.png)

## Not decided yet

- How sign-in works for each service. The sketch assumes an email, a password and a code.
- Which map Find uses.
- How the apps connect to the rest of KDE, such as Drive files in Dolphin.
