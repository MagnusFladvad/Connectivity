# Proton

Marks are explained in the [README](README.md). Observed on 2026-12-24 in the Mail, Calendar, Drive, Docs, Meet and Account web apps. Calls that change data were made on a test account. Not looked at in the browser: Pass, VPN, Wallet, Lumo.

## Common to every app

- **Base address (Observed):** each web app calls `/api/` on its own host, for example `mail.proton.me/api/`. All requests listed here returned 200.
- **Response envelope (Observed):** JSON with a numeric `Code` next to the data. `1000` is success. Calls that take several items answer `1001`, with one `Code` per item under `Responses`, so each item must be checked.
- **Sign-in (Read):** SRP, starting at `core/v4/auth`, then `auth/v4/2fa` when two-factor is on. Tokens are renewed at `auth/refresh`.
- **Encryption (Read):** message bodies, event details, file names and file contents are end-to-end encrypted with OpenPGP, so a client needs the key hierarchy as well as the HTTP calls.

### Signing in through the browser

Is the browser's existing Proton login enough to read encrypted data? **Yes, without typing the password again**, according to Proton's source code, and the hand-over is how pdsync signs in. The keys are locked with a "key password", which is derived from the account password, and there are two ways to get it:

| | Hand-over approved in the browser (Read) | Copying the browser's stored session (Read) |
| --- | --- | --- |
| How | Our app opens Proton's own sign-in page, and Proton hands over a new session of our own | Our app reads the browser's cookies and local storage |
| Key password | Sent back encrypted with a one-time key that our app made | In local storage under `ps-{number}`, encrypted. The key to it comes from GET `auth/v4/sessions/local/key`, using the cookies |
| Session | Separate, and can be revoked by itself | Shared with the browser. Refresh tokens work once, so renewing it could sign the browser out |
| Names itself honestly | Yes | No, it is the web app's session |
| Used by | [Proton's Drive SDK](https://github.com/ProtonDriveApps/sdk/tree/main/incubating/account/js) for third-party apps | Proton's own web apps |

Cookies alone are not enough in the second way: without the local storage entry, encrypted data stays locked.

The hand-over is the better choice. Its steps:

1. GET `auth/v4/sessions/forks`, without a session, gives a `Selector` and a `UserCode`.
2. Open `account.proton.me/desktop/login` with the user code, a random 32-byte key and the client ID `external-drive` in the part after `#`, which the browser does not send to the server.
3. Ask GET `auth/v4/sessions/forks/{selector}` every 5 seconds, for at most 10 minutes. `422` means not approved yet.
4. The answer has the tokens and a `Payload`: the key password, encrypted with AES-256-GCM.

This sign-in is enough for Drive, but not for Mail or Calendar: see [What the browser's sign-in may do](#what-the-browsers-sign-in-may-do).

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

### What the browser's sign-in may do

In the browser, Accounts signs in with the client ID that Proton gives to other people's Drive apps, `external-drive`. On 2026-12-25 one session of it, on the test account, was asked for Mail and Calendar, and each half stopped at its first refusal.

| Request | Answer |
| --- | --- |
| `calendar/v1`, `mail/v4/settings` | Answered |
| `calendar/v1/user-settings`, `mail/v4/messages/count` | Refused: 403 with code 9100 |

Proton's web apps call 9100 a missing scope, so the session lacks a permission (Read). It is not a block: the account stayed active. Proton's sign-in page lets a client whose ID starts with `external-` ask for any product, but says that the server refuses IDs it does not know (Read). Other projects tried `external-mail` and `external-calendar`, and it does not know them (see below).

### Sign-in with the password

The sign-in in the browser gives a session that may only read Drive, so Mail and Calendar need this one. [Connectivity](../connectivity.md#signing-in) signs in this way for them. The steps are from [go-proton-api](https://github.com/ProtonMail/go-proton-api), which Proton Mail Bridge signs in with (Read 2026-12-26):

1. POST `auth/v4/info` with `Username`. The answer has `Version`, `Modulus` (signed by Proton), `ServerEphemeral`, `Salt` and `SRPSession`.
2. The app works out a proof of the password (SRP). The password itself is never sent.
3. POST `auth/v4` with `Username`, `ClientEphemeral`, `ClientProof` and `SRPSession`. The answer has the tokens, `Scope` (what the session may do), `ServerProof`, `2FA` and `PasswordMode` (2 if a second password opens the keys). The app must check `ServerProof`.
4. GET `core/v4/keys/salts` gives the salts that turn the password into the one that opens the keys.

If Proton asks whether a person is there (code `9001`), `Details` has `HumanVerificationMethods` and `HumanVerificationToken`. Bridge shows the user `https://verify.proton.me/?methods=…&token=…`, and then sends steps 1 to 3 again, with the token in `x-pm-human-verification-token` and the methods in `x-pm-human-verification-token-type`.

Bridge names itself in `x-pm-appversion`, and that name is not ours to use. We send `Other`, and our own name in `User-Agent`, to `https://mail-api.proton.me/`.

Tested 2026-12-26, one sign-in on the test account (free, no second step at sign-in, one password):

| Step | Answer |
| --- | --- |
| Sign-in | Code `9001` with the method `captcha`. After the user answered it on Proton's page, the same steps with its token gave a session |
| `Scope` | `full locked self payments keys parent user loggedin nondelinquent mail vpn calendar drive docs pass verified settings wallet lumo meet` |
| `calendar/v1/user-settings`, `mail/v4/messages/count` | Answered. The browser's session is refused both |
| `core/v4/keys/salts` | Answered, and the password opens the keys |
| DELETE `auth/v4` | Answered |

The same sign-in in the app was tested that day too: one captcha again, both calls answered, and a renewed session (POST `auth/v4/refresh`) answers them as well.

The scope `locked` doesn't last. Later that day, DELETE on a calendar worked 45 seconds into a run and was refused at 83 seconds: `403`, code `9101`, missing scope `locked`. On 2027-01-01 it still worked about three minutes after a sign-in, and was refused after 29 minutes, when GET `core/v4/auth/scopes` didn't list `locked` any more. So Calendar asks for that list, not for the time.

Proton's web page asks for the password again then (WebClients, `packages/shared/lib/api`), and so does Calendar: POST `auth/v4/info` as before, then PUT `core/v4/users/unlock` with `ClientEphemeral`, `ClientProof` and `SRPSession` gives `locked` back to the same session. PUT `core/v4/users/lock` gives it up. GET `core/v4/auth/scopes` lists what a session may do. Tested 2027-01-01, by deleting a calendar.

### A smaller session from this one

The session from the password can approve one for Drive, as Proton's web page does for the user:

1. The new client does step 1 of the sign-in in the browser, and gets a `Selector` and a `UserCode`.
2. The session from the password sends POST `auth/v4/sessions/forks` with `UserCode`, `ChildClientID: "external-drive"` and `Independent: 1`.
3. The new client gets its session from GET `auth/v4/sessions/forks/{selector}`.

Tested 2026-12-26 (`crates/proton-testkit/tests/one_sign_in.rs`):

| What | Answer |
| --- | --- |
| Drive with the new session | Opens, and the session is renewed |
| `mail/v4/messages/count` and `calendar/v1/user-settings` with it | `403`, code `9100` |
| The first session, before and after the new one ends | Goes on |

This session may do nearly everything in the account, so it needs more care than the browser's. Not tested: an account with a second step (POST `auth/v4/2fa` with `TwoFactorCode`) or a second password, a wrong password, and how long the session lasts.

How to run the test: [Testing](../testing.md#a-sign-in-with-the-password).

### What other projects found (read 2026-12-25)

We read these in the projects' own code and notes. Of these, we have tried `external-drive` and `Other` ourselves: see [above](#sign-in-with-the-password).

| `x-pm-appversion` | Reported result | Source |
| --- | --- | --- |
| `external-mail-…` | Refused with code `5002` | [proton-mail-bridge-jmap](https://github.com/richarvey/proton-mail-bridge-jmap/blob/main/docs/decisions/0008-app-version-other.md), [carbonate](https://github.com/develonrails/carbonate/blob/main/docs/BROWSER-LOGIN-PLAN.md), [proton-mail-filter-dashboard](https://github.com/kev5655/proton-mail-filter-dashboard) |
| `external-calendar-…` | Refused with code `5002` | carbonate, [proton-calendar-bridge](https://github.com/Barben360/proton-calendar-bridge/blob/main/spec/experiments/E03-client-identity.md) |
| `external-drive-…` | Signs in, but no calendar: `9100` | carbonate, proton-calendar-bridge, and our own test [above](#what-the-browsers-sign-in-may-do) |
| An invented name | Refused with code `2064` | [pm-light](https://github.com/koval01/pm-light), carbonate |
| `Other` | Mail works | pm-light |
| `Other` | Calendars can be read and changed | proton-calendar-bridge, [protonlite](https://github.com/0xClandestine/protonlite) |
| `linux-mail@…`, `web-mail@…`, `macos-bridge@…` | Not for us: these pose as Proton's own apps. pm-light reports a `2028` block after using `web-mail`, carbonate that `linux-mail` is refused on free accounts | pm-light, carbonate |

- **`Other` is not an official name.** We found no word from Proton about it. The projects that use it put their own name in `User-Agent`. One user [reports](https://github.com/ProtonMail/go-proton-api/issues/227) that it is too limited for some calls. Proton's security page then shows the session as "Unknown application".
- **`Other` can't use the browser sign-in.** The page only accepts client IDs of the form `platform-product` (Read). It takes a sign-in with the password (SRP), typed into the app.
- **A captcha is likely at sign-in** (code `9001`). Several projects met one, and the user solves it on Proton's own page. The session is kept after that, so it is not repeated at every start.
- **Limits:** we found no numbers. Proton says for Drive that other people's apps get the same limits as its own.
- **Terms:** Proton's [terms](https://proton.me/legal/terms) (2.10) allow automated access only while its traffic can't be told from a person's use of a normal client, and Proton may block access that differs.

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

Changing data (Observed):

| Request | Purpose | Body |
| --- | --- | --- |
| POST `mail/v4/messages` | New draft | `Message` with `ToList`, `CCList`, `BCCList`, `Subject`, `Sender`, `AddressID`, `MIMEType`, `Body` and more. A reply adds `ParentID` and `Action` |
| PUT `mail/v4/messages/{id}` | Save the draft again | Same |
| POST `mail/v4/attachments` | Add an attachment | Not recorded |
| POST `mail/v4/messages/{id}` | Send | Form fields, not JSON: `Packages[{type}][Body]`, `[Type]`, `[MIMEType]`, `[Addresses][{address}]`, and `DelaySeconds` |
| PUT `mail/v4/messages/read` | Mark as read | `IDs` |
| PUT `mail/v4/messages/label`, `/unlabel` | Star and unstar | `LabelID`, `IDs` |
| PUT `mail/v4/conversations/label` | Archive, label, move to trash | `LabelID`, `IDs` |
| PUT `mail/v4/messages/delete` | Delete a draft | `IDs`, `CurrentLabelID` |
| PUT `mail/v4/conversations/delete` | Delete for good | `IDs`, `LabelID` |
| POST `core/v4/labels`, DELETE `core/v4/labels/{id}` | Create and delete a label | `Name`, `Color`, `Type` |

Moving is the same as labelling: folders, archive, trash and starred are all label IDs. Marking as read returned an `UndoToken`. Read: `unread` works like `read`.

## Contacts (Observed)

| Request | Purpose |
| --- | --- |
| `contacts/v4/contacts?Page&PageSize` | Contact list |
| `contacts/v4/contacts/emails?Page&PageSize` | Addresses used for autocomplete and groups |
| `contacts/v4/contacts/{id}` | One contact, with its `Cards` |
| POST `contacts/v4/contacts` | Create: `Contacts`, `Overwrite`, `Labels` |
| PUT `contacts/v4/contacts/{id}` | Edit: all `Cards` again |
| PUT `contacts/v4/contacts/delete` | Delete: `IDs` |

A card has `Type`, `Data` and `Signature`. Sending a mail to a new address also created a contact by itself.

## Calendar (Observed)

| Request | Purpose |
| --- | --- |
| `calendar/v1?OrderBy&ReturnFlags` | Calendar list |
| `calendar/v2/{id}/bootstrap` | Keys, members and settings of one calendar |
| `calendar/v1/user-settings` | Calendar settings |
| `calendar/v1/timezones` | Time zones |
| `calendar/v1/booking` | Booking pages |
| `calendar/v1/directory?Type` | Public calendars such as holidays |
| `calendar/v1/{id}/events`, `calendar/v1/{id}/alarms` | Events and reminders. A window (`Start`, `End`, `Type`) may span 93 days; 94 is refused with code 2000, "Time window is too big" ([protonlite](https://github.com/0xClandestine/protonlite) measured it). We were refused 730 days on 2026-12-26. An event's alerts come back in another order than they were sent |
| `calendar/v1/{id}/modelevents/latest`, `calendar/v1/{id}/modelevents/{id}` | Change feed per calendar |
| PUT `calendar/v1/{id}/events/sync` | Create, edit and delete events |
| DELETE `calendar/v1/{id}` | Delete a calendar, or stop following a link. It needs the scope `locked`, for both, which a session has only for a short time after the password: see [above](#sign-in-with-the-password). Tested 2026-12-26 and 2027-01-01 |
| DELETE `calendar/v1/{id}/managed` | Take a calendar of holidays away. Proton's web code says that this needs no password. Our tests removed one some minutes after the sign-in |
| POST `calendar/v1` with a `URL` | Follow a link. Proton ignores the `Name`: first the calendar is named after the link, and after the file's own name once Proton has read it. A `PUT` on the member sets another name, which was still there after Proton had read the events. Tested 2027-01-01 |
| `calendar/v1/{id}/subscription` | When Proton last read a followed link, and how that went |
| POST `mail/v4/messages/send/direct` | Invite the people of an event, and tell them about changes, by email with a calendar file. Proton's servers don't do that by themselves. Tested 2027-01-01 with an address at Proton and one elsewhere |
| PUT `calendar/v1/{id}/events/{event}/attendees/{attendee}` | Answer an invitation: yes, maybe or no. Proton tells nobody, so our client sends the answer by email too. Tested 2027-01-01 with an invitation from Gmail: Google Calendar showed the answer |

One address does all three changes, told apart by the entry in `Events`:

- **Create:** `Event` without an `ID`, with a new `SharedKeyPacket`.
- **Edit:** `ID` and `Event`, without a key packet.
- **Delete:** `ID` and `DeletionReason`, without `Event`. The answer lists nothing about an event that was deleted, only code 1001 for the whole.

An event moves to another calendar as a **create** there, with `SourceCalendarID` and `SharedEventID` of the old one, and then a **delete** of the old one with `DeletionReason` 1. A repeat that was changed alone can't move: it is refused with code 2000, "Cannot change calendar for single edit" (tested 2026-12-26). Proton's web app drops such changes; our client makes them again in the new calendar.

What is usual in a calendar (`DefaultEventDuration` and the two lists of alerts) comes with its `bootstrap`. The change feed of a calendar lists only events, as far as we read it, so our client reads the bootstrap again to see such a change.

An event's own `Color` is kept on a free account too (tested 2026-12-26), though Proton's own apps offer it only in paid plans. A free account has room for three calendars, where followed ones count too; one more is refused with 422, code 2011.

An event is split into `SharedEventContent` and `CalendarEventContent`, each a list of parts with `Type`, `Data` and `Signature`.

## Drive and Photos (Observed)

| Request | Purpose |
| --- | --- |
| `drive/v2/shares/my-files`, `drive/v2/shares/photos` | Root of My files and of Photos |
| `drive/volumes`, `drive/volumes/{id}` | Volumes |
| `drive/v2/volumes/{id}/folders/{id}/children` | IDs in a folder |
| POST `drive/v2/volumes/{id}/links` with `{"LinkIDs": [..]}` | Details for a batch of IDs. A read, despite being a POST |
| GET `drive/volumes/{id}/trash?Page` | Trash |
| GET `drive/v2/volumes/{id}/shares` | Items shared by me |
| GET `drive/v2/sharedwithme`, `drive/v2/shares/invitations?ShareTargetTypes[]`, `drive/v2/shared-bookmarks` | Shared with me. `ShareTargetTypes` takes 0 to 5; one above that and Proton refuses the whole question |
| POST `drive/v2/shares/invitations/{id}/reject` | Decline. The owner still sees the invitation afterwards, as if it were open. Proton's own code says that the owner should not be aware of it |
| GET `drive/devices` | Computers |
| GET `drive/volumes/{id}/photos`, `drive/photos/albums/shared-with-me` | Photo timeline and shared albums |
| GET `drive/volumes/{id}/events/latest`, `drive/v2/volumes/{id}/events/{id}` | [Change feed](#the-change-feed) per volume |

### The change feed

Tested 2027-01-01. Each change was there about half a second after the call that made it, with the item's ID, its folder's ID and whether it is in the trash.

| What happened | `EventType` |
| --- | --- |
| Deleted for good | 0 |
| A file or folder made | 1 |
| New content | 2 |
| A new name, another folder, into the trash or out of it | 3 |

- 80 changes came in one answer. How many fit, and when Proton asks to list everything again (`Refresh`), is not known.
- A made-up place in the feed is refused with code 2061, "Invalid ID".
- New content also shows in the listing, as another revision ID. A new name keeps the ID.
- Whether the feed covers what others share with the user is not tested.

### Reading a part, and many files

Tested 2027-01-01. Each file takes one call for the list of its blocks and one per block of 4 MB. The list can start at any block (`FromBlockIndex`, `PageSize`), so one block from the middle takes two calls: 4.1 s for a full block, 0.5 s for one of 1 kB. 30 files of 20 kB, one after the other, took 24 s and 60 calls.

Changing data (Observed):

| Request | Purpose |
| --- | --- |
| POST `drive/v2/volumes/{id}/folders` | Create a folder |
| PUT `drive/v2/volumes/{id}/links/{id}/rename` | Rename. Sends `OriginalHash`, the hash of the old name |
| PUT `drive/v2/volumes/{id}/links/{id}/move` | Move |
| POST `drive/volumes/{id}/links/{id}/copy` | Copy |
| POST `drive/v2/volumes/{id}/trash_multiple` | Move to trash |
| PUT `drive/v2/volumes/{id}/trash/restore_multiple` | Restore |
| POST `drive/v2/volumes/{id}/trash/delete_multiple` | Delete for good |
| POST `drive/photos/volumes/{id}/albums`, DELETE `drive/photos/volumes/{id}/albums/{id}` | Create and delete an album |
| POST `drive/photos/volumes/{id}/albums/{id}/add-multiple` | Add photos to an album |

**Upload (Observed)** depends on size, with the limit at 128 KiB in the SDK (Read). A 22-byte file took one call, POST `drive/v2/volumes/{id}/files/small`, as a form with `Metadata` and `ContentBlock`. A 6 MB file took these steps:

1. POST `drive/v2/volumes/{id}/files` creates a draft.
2. GET `drive/v2/volumes/{id}/links/{id}/revisions/{id}/verification` gives a `VerificationCode`.
3. POST `drive/blocks` asks for upload addresses, with a `Verifier.Token` for each block.
4. POST `{storage host}/storage/blocks` sends each block as a form field `Block`.
5. PUT `drive/v2/volumes/{id}/files/{id}/revisions/{id}` finishes the file with `ManifestSignature`.

A photo takes the same steps, after POST `drive/volumes/{id}/photos/duplicates`, and step 5 has `Photo` with `ContentHash`, `CaptureTime` and `Tags`. Even a tiny photo did not use the small-file call.

**Download (Observed):** GET `drive/v2/volumes/{id}/files/{id}/revisions/{id}` lists the blocks, which are then fetched from `{storage host}/storage/blocks`. Thumbnails come from POST `drive/volumes/{id}/thumbnails`.

Not tested: sharing and public links, because they would open a file to others.

Newer lists use `AnchorID` and `More` for paging. Listing a folder takes two steps: IDs first, details second. A details entry has `Link` plus `Folder`, `File`, `Album`, `Sharing` and `Membership`, where the parts that do not apply are `null`. `Link` holds the encrypted `Name`, `NodeKey`, `NodePassphrase` and their signatures.

### Calls only our own client makes

`proton-api` makes these as well. They were not seen in the web app's traffic, so all are Read, from the [Drive SDK](https://github.com/ProtonDriveApps/sdk) or Proton's web clients. The [live tests](../testing.md#against-the-real-proton) make most of them.

| Request | Purpose |
| --- | --- |
| GET `core/v4/users`, GET `core/v4/addresses` | Storage, name, addresses and their locked keys. `core/v4/users` is also the single call that checks a paused account |
| GET `core/v4/keys/all?InternalOnly&Email` | Someone's public keys, to check a signature |
| POST `auth/v4/refresh`, DELETE `auth/v4` | Renew and end the session |
| POST `drive/v2/volumes/{id}/links/{id}/checkAvailableHashes` | Which names are free in a folder |
| PUT `drive/volumes/{id}/links/move-multiple` | Move several items |
| GET `drive/v2/volumes/{id}/trash?Page&PageSize` | Trash |
| POST `drive/v2/volumes/{id}/delete_multiple` | Remove our own unfinished uploads |
| GET and POST `drive/v2/volumes/{id}/files/{id}/revisions` | List the versions of a file, and start a new one |
| POST `drive/v2/volumes/{id}/files/{id}/revisions/small` | New version of a small file in one call |
| POST `drive/v2/volumes/{id}/files/{id}/revisions/{id}/restore` | Bring back an old version. Proton answers 202 and does it a few seconds later. Until then the file has its old content, and copying it can fail |
| DELETE `drive/v2/volumes/{id}/files/{id}/revisions/{id}` | Drop an unfinished version |
| GET `drive/shares/{id}` | The key of a computer's folder |

How Proton refuses (Tested 2026-12-25, by `live_refusals.rs`, `live_calls.rs` and `live_clock.rs` in `crates/proton-drive/tests`):

| What was asked | Answer |
| --- | --- |
| A small new version of a file over one that is not the newest | HTTP 409, code 2511 |
| Trash or restore something that is deleted for good | HTTP 200, code 2501 for the item |
| Delete it again | HTTP 200, code 2511 for the item |
| Rename an item by an old name, or move a folder into a folder inside it | Code 2000. Only the text tells them apart, so our client looks at the folders first |
| Move more than 100 items in one call | HTTP 400, code 2000 |
| Upload a file whose name an unfinished upload holds | Code 2500, with the draft in `Details` |
| Make a folder with a key dated after Proton's own time, even by a moment | HTTP 422, code 200501. New keys therefore get the time of Proton's latest answer |
| Use a name that is taken, to make, rename, copy, move or restore | Code 2500 |

**Coming change (Read):** Proton plans to move Drive to a new encryption model around the end of 2026 or early 2027. Clients that only know the current model will then stop working until updated.

## Docs

| Request | Purpose | Mark |
| --- | --- | --- |
| GET `docs/recent` | Recent documents | Observed |
| POST `drive/v2/volumes/{id}/documents` | Create. A document is a Drive item, so rename, move and trash work as in Drive | Observed, method Read |
| `docs/volumes/{id}/documents/{id}/meta`, `/tokens`, `/threads` | Details, access to live editing, and comments | Observed |
| `docs/volumes/{id}/documents/{id}/commits/{id}`, `/lock`, `/unlock` | Saved versions and locking | Read |

Typing in a document sent no normal request. The change went out as binary data over a WebSocket to `docs-rts.proton.me` (Observed). A client that edits documents therefore needs that live protocol.

## Meet

| Request | Purpose | Mark |
| --- | --- | --- |
| `meet/v1/meetings`, `meet/v1/meetings/{id}`, `meet/v1/meetings/upcoming` | Meetings | Observed |
| `meet/v1/user-settings` | Settings | Observed |
| `meet/v1/events/latest`, `meet/v1/events/{id}` | Change feed | Observed |
| POST `meet/v1/meetings`, PUT `/name`, PUT `/schedule`, DELETE `meet/v1/meetings/{id}` | Create, change and delete | Read |

Opening Meet for the first time creates a personal room by itself. No call was joined.

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [ProtonMail/WebClients](https://github.com/ProtonMail/WebClients) | TypeScript | GPL-3.0 | Proton's own web apps. `packages/shared/lib/api` lists most calls and is the best reference |
| [ProtonDriveApps/sdk](https://github.com/ProtonDriveApps/sdk) | C#, TypeScript | MIT | Proton's Drive logic and the rules for third-party apps |
| [ProtonMail/go-proton-api](https://github.com/ProtonMail/go-proton-api) | Go | MIT | Proton's client library, with a development server for tests |
| [ProtonMail/proton-bridge](https://github.com/ProtonMail/proton-bridge) | Go | GPL-3.0 | Mail sync logic |
| [roman-16/proton-cli](https://github.com/roman-16/proton-cli) | Go | MIT | Unofficial client for Mail, Drive, Calendar, Pass, Meet and Contacts. Shows that one third-party client can cover all of them |
| [emersion/hydroxide](https://codeberg.org/emersion/hydroxide) | Go | MIT | Unofficial Mail and Contacts bridge |

These are references to learn from. Whether code may be copied depends on each licence, and none of them is in Rust. What they do differently is in [Comparison](comparison.md).
