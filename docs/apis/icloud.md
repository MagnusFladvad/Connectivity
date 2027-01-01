# iCloud

Marks are explained in the [README](README.md). Observed on 2026-12-24 in all eight web apps (Mail, Calendar, Contacts, Drive, Photos, Notes, Reminders, Find Devices), signed in and only looking.

## Two ways in (Read)

| | Apple's supported route | Web app calls |
| --- | --- | --- |
| Covers | [Mail, Calendar and Contacts](https://support.apple.com/en-us/121539) | All iCloud web apps |
| How | Mail over IMAP and SMTP ([server settings](https://support.apple.com/en-us/102525)) | Internal calls, undocumented |
| Sign-in | Allow the app with your Apple Account, or use an [app-specific password](https://support.apple.com/en-us/102654). Each can be revoked by itself | Apple Account sign-in with two-factor |

For the areas that Apple supports, its route is the safer first choice. Drive, Photos, Notes and Find Devices need the web app calls.

## Web app calls

### Sign-in and session

- **Sign-in (Read, from [timlaing/pyicloud](https://github.com/timlaing/pyicloud)):** SRP at `idmsa.apple.com/appleauth/auth/signin/init` and `/signin/complete`, then a two-factor code at `/verify/trusteddevice/securitycode`, then `/2sv/trust` to remember the client.
- **Session start (Observed):** `setup.icloud.com/setup/ws/1/accountLogin` after signing in. Later visits only call `/validate`, which answers `200` when signed in and `421` when signed out. Signed out, the answer has `reasonCode` `1008` and the error "Missing X-APPLE-WEBAUTH-TOKEN cookie" (Observed 2027-01-01).
- **Our own code (Tested 2027-01-01, signed out only):** a Rust program that calls itself `Connectivity/0.1` gets the same `421` with a readable JSON answer from `/validate`, so Apple does not refuse it for its name. Calls with a login are not tested yet. The program is `tests/icloud-probe`. It only reads.
- **The browser's login ends (Observed 2027-01-01):** a browser that was signed in on 2026-12-24 was signed out a week later, so apps that use it must handle that.
- **Service addresses:** most services are on a numbered host, written here as `p{n}-`, for example `p{n}-drivews.icloud.com` (Observed). The number belongs to the account, and the session answer lists the addresses (Read). So read them from there and never hard-code them.
- **Headers (Observed, Drive only):** the web app itself sets only `content-type`, so the session is carried by cookies. Query parameters seen across the apps include `clientBuildNumber`, `clientMasteringNumber`, `clientId`, `requestId` and `dsid`. `dsid` is the account number and must be treated as personal data.
- **Advanced Data Protection (Read):** when it is on, web access is off by default ([Apple](https://support.apple.com/en-us/102630)). pyicloud asks for access through `requestWebAccessState` and `requestPCS`.

### Per app (Observed)

| Our app | Host | Calls |
| --- | --- | --- |
| Mail | `p{n}-mccgateway` | `/mailws2/v1/thread/search`, `/mailws2/v1/geqs/query`, `/mailis/v1/mail/quota`, `/mailis/v1/mail/sync/VIP` |
| Mail settings | `p{n}-mcc` | `/cc/mail/v1/account/{id}/preference/web/all`, `/preference/vips`, `/preference/recents` |
| Calendar | `p{n}-calendarws` | `/ca/allcollections/`, `/ca/events/`, `/ca/notifications/`, `/ca/serverpreferences/`, `/ca/alarmtriggers/`, `/ca/state` |
| Contacts | `p{n}-contactsws` | `/co/startup`, `/co/changeset`, `/co/addressbook`, `/co/mecard/` |
| Drive | `p{n}-drivews` | POST `/retrieveItemDetailsInFolders`, `/retrieveItemDetails` |
| Drive, lists | `p{n}-docws` | `/v1/enumerate/files/root`, `/v1/enumerate/folders/root`, `/v1/enumerate/apps`, `/ws/_all_/list/enumerate/recentDocs`, `/favorites`, `/sharedByMe`, `/sharedToMe` |
| Photos | `p{n}-ckdatabasews` | CloudKit, container `com.apple.photos.cloud` |
| Notes | `p{n}-ckdatabasews` | CloudKit, container `com.apple.notes` |
| Tasks | `p{n}-ckdatabasews` | CloudKit, container `com.apple.reminders`. Alarms are at `p{n}-remindersws`, `/rd/alarmtriggers/` and `/rd/state` |
| Find | `p{n}-fmipweb` | `/fmipservice/client/web/initClient`, `/fmipservice/client/web/refreshClient` |
| Accounts | `p{n}-setup` | `/setup/ws/1/storageUsageInfo`, `/setup/web/family/getFamilyDetails` |

`retrieveItemDetailsInFolders` takes `drivewsid`, `partialData` and `includeHierarchy`. It answers with `drivewsid`, `docwsid`, `zone`, `name`, `etag`, `type`, `items`, `numberOfItems` and more.

`initClient` for Find Devices answers `450` when Apple wants the password again, even in a signed-in session. After the password was entered, `refreshClient` answered `200` and the devices and their locations appeared. No regular polling was seen in the following minute. The map itself comes from Apple's MapKit, with a token from `/setup/ws/1/mapkitToken`.

### CloudKit (Observed)

Photos, Notes and Tasks share one interface, so one client can serve all three:

`p{n}-ckdatabasews.icloud.com/database/1/{container}/production/{private or shared}/{operation}`

| Operation | Seen in |
| --- | --- |
| `records/query`, `records/lookup` | Photos, Notes, Tasks |
| `zones/list` | Photos, Tasks |
| `zones/lookup`, `changes/zone` | Notes |
| `changes/database` | Photos, Notes |
| `subscriptions/modify` | Notes. The web app registers for updates by itself on opening |

### Changing data (Read, from pyicloud)

Drive: `/createFolders`, `/moveItems`, `/renameItems`, `/moveItemsToTrash`, `/ws/{zone}/upload/web` and `/ws/{zone}/download/by_id`. CloudKit: `records/modify`. Find: `/playSound`, `/sendMessage`, `/lostDevice`. Hide My Email uses a separate service, `premiummailsettings`, not looked at.

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [timlaing/pyicloud](https://github.com/timlaing/pyicloud) | Python | MIT | The broadest reference: every service above, Hide My Email, two-factor and an MCP server. Very active |
| [rclone](https://github.com/rclone/rclone/tree/master/backend/iclouddrive) | Go | MIT | iCloud Drive and Photos, with its own sign-in |
| [icloud_photos_downloader](https://github.com/icloud-photos-downloader/icloud_photos_downloader) | Python | MIT | Photos |
| [icloud-photos-sync](https://github.com/steilerDev/icloud-photos-sync) | TypeScript | GPL-3.0 | Photos |
| [ibridge-mcp](https://github.com/AlexanderTar/ibridge-mcp) | Rust | Apache-2.0 | Mail, Calendar, Reminders and Contacts over IMAP, SMTP, CalDAV and CardDAV, with an MCP server |
