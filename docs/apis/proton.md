# Proton

Marks are explained in the [README](README.md). Observed on 2026-12-24 in the Mail, Calendar, Drive and Account web apps. Not looked at in the browser: Pass, VPN, Wallet, Docs, Meet, Lumo.

## Common to every app

- **Base address (Observed):** each web app calls `/api/` on its own host, for example `mail.proton.me/api/`. All requests listed here returned 200.
- **Response envelope (Observed):** JSON with a numeric `Code` next to the data.
- **Sign-in (Read):** SRP, starting at `core/v4/auth`, then `auth/v4/2fa` when two-factor is on. Tokens are renewed at `auth/refresh`.
- **Encryption (Read):** message bodies, event details, file names and file contents are end-to-end encrypted with OpenPGP, so a client needs the key hierarchy as well as the HTTP calls.

### Headers

| Header | Value | Mark |
| --- | --- | --- |
| `accept` | `application/vnd.protonmail.v1+json` | Observed |
| `content-type` | `application/json` | Observed |
| `x-pm-appversion` | `web-mail@5.0.147.11`, `web-drive@5.2.0+5b97a51f` | Observed |
| `x-pm-uid` | Session ID (secret) | Observed |
| `x-pm-locale` | `en_US` | Observed |
| `x-pm-drive-sdk-version` | `js@0.24.0`, on Drive SDK calls only | Observed |
| `language` | Not recorded, on Drive SDK calls only | Observed |
| `Authorization` | `Bearer` token, for clients that do not use cookies | Read |

The web apps sent no `Authorization` header in the recorded requests.

### How our client identifies itself

Decision (Magnus, 2026-12-24): use our own honest name, and otherwise behave like the web app (same endpoints, order and pacing).

The [Drive SDK guidelines](https://github.com/ProtonDriveApps/sdk#usage-guidelines-for-personal-projects) require this for Drive. They allow personal, non-commercial projects, ask for `x-pm-appversion: external-drive-{name}@{semver}-{channel}`, and forbid posing as an official client. They also say the SDK is not yet ready for third-party production use. We have not found an equivalent published rule for Mail, Calendar or Contacts.

### Pacing

- Changes are fetched through an event feed: get the latest event ID once, then ask for what came after it (Observed).
- The feed is polled every 30 seconds by default, and failures back off along 1, 1, 2, 3, 5, 8, 13 times that interval (Read).
- A `429` response is retried after the time in its `retry-after` header (Read).

### Requests every app makes while loading (Observed)

`auth/v4/sessions/local`, `auth/v4/sessions/local/key`, `core/v4/users`, `core/v4/users/apps`, `core/v4/users/invitations`, `core/v4/settings`, `core/v4/addresses`, `core/v4/features`, `core/v5/entitlements`, `feature/v2/frontend`, `account/v1/session-verifications`, `payments/v4/plans`, `payments/v5/status`, `payments/v6/subscription/latest`

The event feed starts at `core/v4/events/latest` and continues at `core/v5/events/{id}` in Mail, Calendar and Drive. The Account app instead uses one feed per area: `core/v6/events/latest`, `mail/v6/events/latest`, `contacts/v6/events/latest` and `calendar/v6/events/latest`.

## Mail (Observed)

| Request | Purpose |
| --- | --- |
| `mail/v4/settings` | Mail settings |
| `core/v4/labels?Type` | Folders, labels and contact groups |
| GET `mail/v4/conversations?Page&PageSize&Limit&LabelID&Sort&Desc` | Conversation list for a folder or label (the inbox uses `LabelID[]`) |
| GET `mail/v4/messages?Page&PageSize&Limit&LabelID&Sort&Desc` | Message list, seen while opening the folders |
| `mail/v4/conversations/{id}` | One conversation |
| `mail/v4/conversations/count`, `mail/v4/messages/count` | Counters |
| `mail/v4/filters`, `mail/v4/incomingdefaults` | Filters, and allowed and blocked senders |
| `mail/v4/newsletter-subscriptions` | Newsletter view |
| `kt/v1/epochs/{id}/proof`, `kt/v1/verifiedepoch/{id}` | Key transparency checks |

A list response has `Code`, `Total`, `Limit`, `Stale`, `TasksRunning` and `Conversations` or `Messages`. A conversation entry has, among others, `ID`, `Subject`, `Senders`, `Recipients`, `NumMessages`, `NumUnread`, `NumAttachments`, `Time`, `Size`, `LabelIDs`, `Labels`, `AttachmentsMetadata` and `CategoryID`.

Read, not observed because they change data: `mail/v4/messages` (POST, new draft), `mail/v4/messages/{id}` (POST, send), and PUT to `mail/v4/messages/` or `mail/v4/conversations/` followed by `read`, `unread`, `label`, `unlabel` or `delete`.

## Contacts (Observed)

| Request | Purpose |
| --- | --- |
| `contacts/v4/contacts?Page&PageSize` | Contact list |
| `contacts/v4/contacts/emails?Page&PageSize` | Addresses used for autocomplete and groups |

## Calendar (Observed)

| Request | Purpose |
| --- | --- |
| `calendar/v1?OrderBy&ReturnFlags` | Calendar list |
| `calendar/v2/{id}/bootstrap` | Keys, members and settings of one calendar |
| `calendar/v1/user-settings` | Calendar settings |
| `calendar/v1/timezones` | Time zones |
| `calendar/v1/booking` | Booking pages |
| `calendar/v1/directory?Type` | Public calendars such as holidays |

Read: events are at `calendar/v1/{id}/events`, are written through PUT `calendar/v1/{id}/events/sync`, and each calendar has its own feed at `calendar/v1/{id}/modelevents/{id}`. No request for events was recorded.

## Drive and Photos (Observed)

| Request | Purpose |
| --- | --- |
| `drive/v2/shares/my-files`, `drive/v2/shares/photos` | Root of My files and of Photos |
| `drive/volumes`, `drive/volumes/{id}` | Volumes |
| `drive/v2/volumes/{id}/folders/{id}/children` | IDs in a folder |
| POST `drive/v2/volumes/{id}/links` with `{"LinkIDs": [..]}` | Details for a batch of IDs. A read, despite being a POST |
| GET `drive/volumes/{id}/trash?Page` | Trash |
| GET `drive/v2/volumes/{id}/shares` | Items shared by me |
| GET `drive/v2/sharedwithme`, `drive/v2/shares/invitations?ShareTargetTypes[]`, `drive/v2/shared-bookmarks` | Shared with me |
| GET `drive/devices` | Computers |
| GET `drive/volumes/{id}/photos`, `drive/photos/albums/shared-with-me` | Photo timeline and shared albums |
| GET `drive/volumes/{id}/events/latest`, `drive/v2/volumes/{id}/events/{id}` | Change feed per volume |

Newer lists use `AnchorID` and `More` for paging. Listing a folder takes two steps: IDs first, details second. A details entry has `Link` plus `Folder`, `File`, `Album`, `Sharing` and `Membership`, where the parts that do not apply are `null`. `Link` holds the encrypted `Name`, `NodeKey`, `NodePassphrase` and their signatures.

**Coming change (Read):** Proton plans to move Drive to a new encryption model around the end of 2026 or early 2027. Clients that only know the current model will then stop working until updated.

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [ProtonMail/WebClients](https://github.com/ProtonMail/WebClients) | TypeScript | GPL-3.0 | Proton's own web apps. `packages/shared/lib/api` lists most calls and is the best reference |
| [ProtonDriveApps/sdk](https://github.com/ProtonDriveApps/sdk) | C#, TypeScript | MIT | Proton's Drive logic and the rules for third-party apps |
| [ProtonMail/go-proton-api](https://github.com/ProtonMail/go-proton-api) | Go | MIT | Proton's client library, with a development server for tests |
| [ProtonMail/proton-bridge](https://github.com/ProtonMail/proton-bridge) | Go | GPL-3.0 | Mail sync logic |
| [roman-16/proton-cli](https://github.com/roman-16/proton-cli) | Go | MIT | Unofficial client for Mail, Drive, Calendar, Pass, Meet and Contacts. Shows that one third-party client can cover all of them |
| [emersion/hydroxide](https://codeberg.org/emersion/hydroxide) | Go | MIT | Unofficial Mail and Contacts bridge |

These are references to learn from. Whether code may be copied depends on each licence, and none of them is in Rust.
