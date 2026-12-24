# Microsoft

Marks are explained in the [README](README.md). Observed on 2026-12-24 in Outlook on the web and OneDrive, each with a personal account and with a work or school account.

## Main finding (Read)

Unlike Proton, Microsoft has a documented, public API for most of this: [Microsoft Graph](https://learn.microsoft.com/en-us/graph/overview), at `https://graph.microsoft.com/v1.0`. It needs a client ID from registering an app with Microsoft.

Decision (Magnus, 2026-12-24): we do not register any app. That rules out Graph for our own code for now, so the web app calls are the remaining route. See [Without a client ID](#without-a-client-id).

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
- Graph needs a client ID, which comes from registering an app with Microsoft. We do not register one, see [Without a client ID](#without-a-client-id).
- Changes can be fetched with delta queries, for example `/me/drive/root/delta`, instead of listing everything again.
- [Outlook limits](https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits), per app and mailbox: 10,000 requests in 10 minutes, 4 at the same time, and 150 MB of uploads in 5 minutes.

### Without a client ID

- **Mail over IMAP and SMTP:** does not avoid the problem. Personal accounts [need modern authentication](https://support.microsoft.com/en-us/topic/c5d65390-9676-4763-b41f-d7986499a90d), and that sign-in also uses a client ID.
- **Web app calls:** the only route found that covers mail, calendar, contacts and files. The trade-offs are listed under [Compared with Graph](#compared-with-graph).
- **Client ID of another project:** would be posing as that project's app, so we do not do it.

A work or school account is not suitable for this. Its administrators can limit which apps may connect, and going through the web app's session would sidestep that.

## Web app traffic (Observed)

These are internal calls of Microsoft's own web apps. They are undocumented and can change without notice.

### Outlook

Most mailbox work goes through one address, where the `action` header names the operation. Both account types use the same interface, so one client can serve both:

| Account | Address |
| --- | --- |
| Personal | POST `outlook.live.com/owa/0/service.svc` |
| Work or school | POST `outlook.cloud.microsoft/owa/service.svc` |

| Area | Operations with a personal account | Seen only with a work or school account |
| --- | --- | --- |
| Mail | `FindItem` (the message list), `FindFolder`, `GetFolderChangeDigest`, `GetMailboxJunkEmailConfiguration`, `GetInboxRule` | `GetAttachmentPreviews` |
| Calendar | `GetMailboxCalendarConfiguration`, `GetFolder`, `GetReminders` | `GetCalendarProcessing`, `GetPersonalSchedulingPage` |
| People | `FindItem`, `GetPersonalListsMapping`, `GetUnifiedGroupsSettings` | |
| Account and updates | `GetMailboxByIdentity`, `SubscribeToNotification`, `GetAccountInformation`, `GetExtensibilityContext` | |

The operations are grouped by their names and by the screen that was open. "Seen only" does not mean that the other account type lacks the operation. The call that loads calendar events is not confirmed: opening the calendar also called POST `outlook.live.com/outlookgatewayb2/graphql`, which may be it. To Do could not be recorded.

Live updates come through `/owa/0/notificationchannel/negotiate` and `/owa/0/notificationchannel`. Outlook saves view options, such as the chosen calendar view, by itself while browsing.

Header names on these calls, the same for both: `action`, `authorization`, `content-type`, `ms-cv`, `prefer`, `traceparent`, `tracestate`, `x-anchormailbox`, `x-client-version`, `x-owa-actionsource`, `x-owa-correlationid`, `x-owa-hosted-ux`, `x-owa-sessionid`, `x-owa-urlpostdata`, `x-req-source`, `x-tenantid`. Not every call sends all of them.

With a work or school account, Outlook also calls the public Graph API itself: `graph.microsoft.com/v1.0/me/drive`, `/v1.0/users` and `/v1.0/organization`.

### OneDrive

With a work or school account, OneDrive is a SharePoint site at `{tenant}-my.sharepoint.com/personal/{id}/`. The start page called `_api/v2.1/graphql`, `_api/v2.1/billingPolicies`, `_api/web/lists/{id}/items` and `_api/SP.OAuth.Token/{id}`.

With a personal account it is the same kind of SharePoint site, on other hosts:

| Host | Calls |
| --- | --- |
| `onedrive.live.com/personal/{id}/` | POST `_api/web/{id}/RenderListDataAsStream` (list of files), POST `_api/v2.1/graphql`, POST `_api/contextinfo` |
| `my.microsoftpersonalcontent.com/personal/{id}/` | GET `_api/v2.1/drives/{id}/root`, GET `_api/v2.0/drive/sharedWithMe`, GET `_api/v2.1/sites/{id}/recyclebin/items` |

Header names: `authorization`, `x-requestdigest`, `accept`, `content-type`, `prefer`, `application`, `scenario`, `scenariotype` and others.

### Compared with Graph

| | Graph | Web app calls |
| --- | --- | --- |
| Documented and versioned | Yes | No |
| Needs our own client ID | Yes | No, but the client then poses as Microsoft's web app |
| Sign-in | On Microsoft's page, with limited permissions | Would have to reuse the web app's session, which gives full access |
| Same calls for personal and work accounts | Mostly | Outlook yes, at different addresses. OneDrive similar, on different hosts |

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [pimalaya/io-msgraph](https://github.com/pimalaya/io-msgraph) | Rust | MIT or Apache-2.0 | Mail, contacts, calendars and To Do, with delta queries. Actively developed. No OneDrive or OneNote |
| [sreeise/graph-rs-sdk](https://github.com/sreeise/graph-rs-sdk) | Rust | MIT | Most of Graph, including OneDrive, plus sign-in. Last commit 2025-08-28 |
| [abraunegg/onedrive](https://github.com/abraunegg/onedrive) | D | GPL-3.0 | Mature OneDrive sync for Linux. Reference for sync edge cases |
| [KDE Akonadi Graph resource](https://invent.kde.org/pim/kdepim-runtime/-/tree/master/resources/graph) | C++ | LGPL-2.0-or-later | KDE's own mail, calendar, tasks and contacts connection for Microsoft 365 and Exchange Online |
| [microsoftgraph/msgraph-metadata](https://github.com/microsoftgraph/msgraph-metadata) | OpenAPI | MIT | Machine-readable description of Graph, usable for generating Rust types |
