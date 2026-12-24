# iCloud

Marks are explained in the [README](README.md). Signed-in web app traffic is not observed yet: the browser was signed out on 2026-12-24. Apart from the line marked Observed, everything here is Read.

## Two ways in

| | Apple's supported route | Web app calls |
| --- | --- | --- |
| Covers | [Mail, Calendar and Contacts](https://support.apple.com/en-us/121539) | All iCloud web apps |
| How | Mail over IMAP and SMTP ([server settings](https://support.apple.com/en-us/102525)) | Internal calls, undocumented |
| Sign-in | Allow the app with your Apple Account, or use an [app-specific password](https://support.apple.com/en-us/102654). Each can be revoked by itself | Apple Account sign-in with two-factor |

For the areas that Apple supports, its route is the safer first choice. Drive, Photos, Notes and Find Devices need the web app calls.

## Web app calls

Source for this section: [timlaing/pyicloud](https://github.com/timlaing/pyicloud), unless marked Observed.

- **Sign-in:** SRP at `idmsa.apple.com/appleauth/auth/signin/init` and `/signin/complete`, then a two-factor code at `/verify/trusteddevice/securitycode`, then `/2sv/trust` to remember the client.
- **Session:** `setup.icloud.com/setup/ws/1/accountLogin` starts it and `/validate` checks it. The answer lists the address of each service for that account, so addresses must be read from it and never hard-coded.
- **Signed out (Observed):** `setup.icloud.com/setup/ws/1/validate` answers `421`. Its query parameters are `clientBuildNumber`, `clientMasteringNumber`, `clientId` and `requestId`.
- **Advanced Data Protection:** when it is on, web access is off by default ([Apple](https://support.apple.com/en-us/102630)). pyicloud asks for access through `requestWebAccessState` and `requestPCS`.

| Our app | Service name in the session answer | Calls |
| --- | --- | --- |
| Mail | `mccgateway` | `/mailws2/v1/…` |
| Calendar | `calendar` | `/ca/allcollections`, `/ca/collections`, `/ca/events`, `/ca/eventdetail` |
| Contacts | `contacts` | `/co/startup`, `/co/contacts`, `/co/changeset` |
| Drive | `drivews`, `docws` | `/retrieveItemDetailsInFolders`, `/createFolders`, `/moveItems`, `/ws/{zone}/download/by_id` |
| Photos | `ckdatabasews` | CloudKit, container `com.apple.photos.cloud` |
| Notes | `ckdatabasews` | CloudKit, container `com.apple.notes` |
| Tasks | `ckdatabasews` | CloudKit, container `com.apple.reminders` |
| Find | `findme` | `/initClient`, `/refreshClient`, `/playSound`, `/lostDevice` |
| Aliases (Hide My Email) | `premiummailsettings` | Not looked up |

Photos, Notes and Tasks share one CloudKit interface (`/database/1/{container}/production/…`), so one CloudKit client can serve all three.

## Existing projects

| Project | Language | Licence | What it offers us |
| --- | --- | --- | --- |
| [timlaing/pyicloud](https://github.com/timlaing/pyicloud) | Python | MIT | The broadest reference: all services in the table above, two-factor and an MCP server. Very active |
| [rclone](https://github.com/rclone/rclone/tree/master/backend/iclouddrive) | Go | MIT | iCloud Drive and Photos, with its own sign-in |
| [icloud_photos_downloader](https://github.com/icloud-photos-downloader/icloud_photos_downloader) | Python | MIT | Photos |
| [icloud-photos-sync](https://github.com/steilerDev/icloud-photos-sync) | TypeScript | GPL-3.0 | Photos |
| [ibridge-mcp](https://github.com/AlexanderTar/ibridge-mcp) | Rust | Apache-2.0 | Mail, Calendar, Reminders and Contacts over IMAP, SMTP, CalDAV and CardDAV, with an MCP server |
