# Microsoft

Marks are explained in the [README](README.md). Observed on 2026-12-24 in Outlook and OneDrive on the web, signed in with a work or school account. A personal account uses other addresses and has not been observed.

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
- Our app needs a client ID, which comes from registering it with Microsoft. See [Getting a client ID](#getting-a-client-id).
- Changes can be fetched with delta queries, for example `/me/drive/root/delta`, instead of listing everything again.
- [Outlook limits](https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits), per app and mailbox: 10,000 requests in 10 minutes, 4 at the same time, and 150 MB of uploads in 5 minutes.

### Getting a client ID

One registration serves every user of the app, and the ID of a desktop app is not a secret. So this has to be done once, by one person, not by each user.

- Since June 2024 a new registration [must belong to a directory](https://learn.microsoft.com/en-us/answers/questions/1663127/question-regarding-notification-about-being-requir). A personal account alone has none.
- In a work or school directory, members [can register apps by default](https://learn.microsoft.com/en-us/entra/fundamentals/users-default-permissions), but administrators can turn that off, and can block apps that they have not approved.
- The Microsoft 365 Developer Program no longer gives a free directory to everyone. According to a [Microsoft Q&A thread](https://learn.microsoft.com/en-us/answers/questions/4372140/how-can-i-join-microsoft-365-developer-program-wit) it is limited to certain subscribers and partners.
- [Azure for Students](https://azure.microsoft.com/en-gb/free/free-account-students-faq) needs no payment card. Whether it gives a directory where our app can be registered is not confirmed.
- Using the client ID of another project would be posing as that project's app, so we do not do it.

## Web app traffic (Observed)

These are internal calls of Microsoft's own web apps. They are undocumented and can change without notice.

### Outlook

Most mailbox work goes through one address, POST `outlook.cloud.microsoft/owa/service.svc`, where the `action` header names the operation. Operations seen:

| Area | Operations |
| --- | --- |
| Mail | `GetFolderChangeDigest`, `GetAttachmentPreviews`, `GetMailboxJunkEmailConfiguration` |
| Calendar | `GetCalendarProcessing`, `GetMailboxCalendarConfiguration`, `GetPersonalSchedulingPage` |
| People | `FindItem`, `GetPersonalListsMapping`, `GetUnifiedGroupsSettings` |
| Account and updates | `GetAccountInformation`, `GetExtensibilityContext`, `SubscribeToNotification` |

The operations are grouped by their names and by the screen that was open. Those that loaded the first message list and the events were not captured.

Header names on these calls: `action`, `authorization`, `content-type`, `ms-cv`, `prefer`, `traceparent`, `tracestate`, `x-anchormailbox`, `x-client-version`, `x-owa-actionsource`, `x-owa-correlationid`, `x-owa-hosted-ux`, `x-owa-sessionid`, `x-owa-urlpostdata`, `x-req-source`, `x-tenantid`. Not every call sends all of them.

Outlook on the web also calls the public Graph API itself: `graph.microsoft.com/v1.0/me/drive`, `/v1.0/users` and `/v1.0/organization`.

### OneDrive

With a work or school account, OneDrive is a SharePoint site at `{tenant}-my.sharepoint.com/personal/{id}/`. The start page called `_api/v2.1/graphql`, `_api/v2.1/billingPolicies`, `_api/web/lists/{id}/items` and `_api/SP.OAuth.Token/{id}`.

### Compared with Graph

| | Graph | Web app calls |
| --- | --- | --- |
| Documented and versioned | Yes | No |
| Needs our own client ID | Yes | No, but the client then poses as Microsoft's web app |
| Sign-in | On Microsoft's page, with limited permissions | Would have to reuse the web app's session, which gives full access |
| Same calls for personal and work accounts | Mostly | No |

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [pimalaya/io-msgraph](https://github.com/pimalaya/io-msgraph) | Rust | MIT or Apache-2.0 | Mail, contacts, calendars and To Do, with delta queries. Actively developed. No OneDrive or OneNote |
| [sreeise/graph-rs-sdk](https://github.com/sreeise/graph-rs-sdk) | Rust | MIT | Most of Graph, including OneDrive, plus sign-in. Last commit 2025-08-28 |
| [abraunegg/onedrive](https://github.com/abraunegg/onedrive) | D | GPL-3.0 | Mature OneDrive sync for Linux. Reference for sync edge cases |
| [KDE Akonadi Graph resource](https://invent.kde.org/pim/kdepim-runtime/-/tree/master/resources/graph) | C++ | LGPL-2.0-or-later | KDE's own mail, calendar, tasks and contacts connection for Microsoft 365 and Exchange Online |
| [microsoftgraph/msgraph-metadata](https://github.com/microsoftgraph/msgraph-metadata) | OpenAPI | MIT | Machine-readable description of Graph, usable for generating Rust types |
