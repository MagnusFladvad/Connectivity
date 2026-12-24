# Microsoft

Marks are explained in the [README](README.md). Nothing here is Observed yet: the browser used was signed out of Microsoft on 2026-12-24.

## Main finding (Read)

Unlike Proton, Microsoft has a documented, public API for most of this: [Microsoft Graph](https://learn.microsoft.com/en-us/graph/overview), at `https://graph.microsoft.com/v1.0`. For the areas marked Yes below, it can be used instead of copying the web apps. Web app traffic is then only needed for features that Graph lacks.

## What a personal account can use (Read)

From the permission tables in the [Graph documentation](https://learn.microsoft.com/en-us/graph/permissions-reference). A work or school account can use more.

| Our app | Microsoft service | Path | Personal account | Permission to read |
| --- | --- | --- | --- | --- |
| Mail | Outlook | `/me/messages`, `/me/mailFolders` | Yes | `Mail.Read` |
| Mail | Outlook, sending | `/me/sendMail` | Yes | `Mail.Send` |
| Mail | Outlook, inbox rules | `/me/mailFolders/inbox/messageRules` | Yes | `MailboxSettings.Read` |
| Calendar | Outlook | `/me/events` | Yes | `Calendars.Read` |
| Contacts | Outlook | `/me/contacts` | Yes | `Contacts.Read` |
| Tasks | To Do | `/me/todo/lists` | Yes | `Tasks.Read` |
| Notes | OneNote | `/me/onenote/pages` | Yes | `Notes.Read` |
| Drive | OneDrive | `/me/drive` | Yes | `Files.Read` |
| Sheets | Excel | `/me/drive/items/{id}/workbook` | Yes | `Files.ReadWrite` |
| Docs, Slides | Word, PowerPoint | Files through OneDrive | Files only | `Files.Read` |
| Tasks | Planner | `/me/planner/tasks` | No | |
| Chat | Teams | `/me/chats`, `/me/joinedTeams` | No | |

Word and PowerPoint have no equivalent of the Excel cell API that we found. Editing them means downloading the file, changing the document format and uploading it again.

## Access (Read)

- Sign-in is OAuth 2.0 at `login.microsoftonline.com`. The user signs in on Microsoft's page, so our Accounts app never handles the password.
- Our app needs a client ID, which comes from registering it with Microsoft. Since June 2024 a new registration [must belong to a directory](https://learn.microsoft.com/en-us/answers/questions/1663127/question-regarding-notification-about-being-requir), so a personal account alone is not enough. A directory comes with, for example, an Azure sign-up.
- Changes can be fetched with delta queries, for example `/me/drive/root/delta`, instead of listing everything again.
- [Outlook limits](https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits), per app and mailbox: 10,000 requests in 10 minutes, 4 at the same time, and 150 MB of uploads in 5 minutes.

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [pimalaya/io-msgraph](https://github.com/pimalaya/io-msgraph) | Rust | MIT or Apache-2.0 | Mail, contacts, calendars and To Do, with delta queries. Actively developed. No OneDrive or OneNote |
| [sreeise/graph-rs-sdk](https://github.com/sreeise/graph-rs-sdk) | Rust | MIT | Most of Graph, including OneDrive, plus sign-in. Last commit 2025-08-28 |
| [abraunegg/onedrive](https://github.com/abraunegg/onedrive) | D | GPL-3.0 | Mature OneDrive sync for Linux. Reference for sync edge cases |
| [KDE Akonadi Graph resource](https://invent.kde.org/pim/kdepim-runtime/-/tree/master/resources/graph) | C++ | LGPL-2.0-or-later | KDE's own mail, calendar, tasks and contacts connection for Microsoft 365 and Exchange Online |
| [microsoftgraph/msgraph-metadata](https://github.com/microsoftgraph/msgraph-metadata) | OpenAPI | MIT | Machine-readable description of Graph, usable for generating Rust types |
