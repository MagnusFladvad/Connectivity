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

- Sign-in is OAuth 2.0 at `login.microsoftonline.com`. The user signs in on Microsoft's page, so Connectivity never handles the password.
- Graph needs a client ID, which comes from registering an app with Microsoft. We do not register one, see [Without a client ID](#without-a-client-id).
- Changes can be fetched with delta queries, for example `/me/drive/root/delta`, instead of listing everything again.
- Limits on calls are in [Rate limits](rate-limits.md#microsoft).

### Without a client ID

- **Mail over IMAP and SMTP:** does not avoid the problem. Personal accounts [need modern authentication](https://support.microsoft.com/en-us/topic/c5d65390-9676-4763-b41f-d7986499a90d), and that sign-in also uses a client ID.
- **Web app calls:** the only route found that covers mail, calendar, contacts and files. Tested: files work, mail, calendar and contacts do not with the browser's cookies alone. See [the results](#what-our-own-calls-were-allowed-tested). The trade-offs are listed under [Compared with Graph](#compared-with-graph).
- **Client ID of another project:** would be posing as that project's app, so we do not do it.

A work or school account is not suitable for this. Its administrators can limit which apps may connect, and going through the web app's session would sidestep that.

## What our own calls were allowed (Tested)

Tested on 2027-01-01 with a personal account, reading only. "Rust" means a small test program of ours, signed out. "In the page" means our own request, sent from Microsoft's page in the signed-in browser. No signed-in call from Rust has succeeded yet.

| Service | How | Result |
| --- | --- | --- |
| OneDrive | In the page, browser cookies only | Works. Without cookies: `401` or `403` |
| Outlook (mail, calendar, contacts), `service.svc` | In the page, browser cookies only | `401`, for `GetFolder` on the calendar |
| Outlook, `service.svc` | Rust, signed out | `401`, `x-owa-resulttype: AuthError` |
| Exchange Web Services, Graph | Rust, signed out | `401`, asks for an OAuth token, so a client ID |
| OneDrive over WebDAV, `d.docs.live.net` | Rust, signed out | `302` to the Microsoft sign-in page, `Passport1.4`. Not tried signed in |
| ActiveSync on `outlook.office365.com` | Rust, signed out | `451`, cause unknown |
| A web address as client ID, at `login.live.com` | Rust | `unauthorized_client`, with an address that holds no client document |

**OneDrive** needs only the browser's sign-in. These worked under `onedrive.live.com/personal/{id}/_api/v2.1/`: `drive`, `drive/root`, `drive/root/children`, `drive/root/delta` (also `token=latest`), `sites/root/recyclebin/items`, and for an item `permissions`, `versions`, `thumbnails` and `content` with a byte range. These did not:

- `drive/root/search(q='...')`: `400`, `invalidRequest`.
- `drive/sharedWithMe`: `401` on this host. The web app calls it on `my.microsoftpersonalcontent.com`, which the page could not reach with cookies.

**Outlook** needs more than the browser's cookies. Its page adds `authorization: MSAuth1.0 usertoken="..."` to its calls, a token that it gets for itself. Asking for such a token from our own code would most likely mean using Outlook's own client ID, which we do not do.

Microsoft Entra has a preview where [a web address serves as the client ID](https://docs.azure.cn/en-us/entra/agent-id/client-id-metadata-documents), without registration (Read). It is described for organisations only, and personal accounts are not mentioned.

On 2027-01-01 `tests/web-login-probe` made the first signed-in call from Rust, with the login in Brave. OneDrive's start page let it in and led to the account's address, and then `GET .../_api/v2.1/drive` there answered `403`, while the same call answered `200` from the page. What it lacks is not known. After the computer had restarted, Brave no longer had the login.

Not tested: any change to an account, uploads, To Do, OneNote, IMAP, how long the OneDrive sign-in lasts, and the Outlook operations one by one.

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
