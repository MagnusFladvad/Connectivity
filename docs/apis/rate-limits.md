# Rate limits

How many calls each service allows, and the limits our apps set for themselves so that they stay below. What happens when a service still says no is in [Account protection](account-protection.md).

No limit was provoked. Everything here is **Read** in the sense of the [README](README.md), on 2026-12-24.

| Service | Published limit on calls |
| --- | --- |
| Proton | None. Only rules on how to behave, and the numbers in Proton's own source code |
| iCloud | None for the web apps |
| Microsoft | Yes, but for Microsoft Graph and SharePoint, which we do not use so far |
| Gmail | 15 mail clients at once. A page on daily transfer limits exists, but we could not open it |

## Rules for our apps

1. **One shared limiter per account.** Services count per account or session, so all apps and MCP servers together must stay below the limit.
2. **Limit both calls at once and calls per second.** Many small files cause many calls even when few run at a time.
3. **Ask for many items per call** where the service allows it, instead of one call per item.
4. **Never list everything again.** Use the change feed, and keep what was read.
5. **Wait the full time in `Retry-After`,** also when it is long. It holds seconds here, but the standard also allows a date. Without it, start at 10 seconds and double each time.
6. **While waiting, nothing is sent for that account.** Several `429` answers to calls that were already on their way count as one wait. At Microsoft, refused calls also count towards the limit.
7. **Add a random extra** to waits and to regular checks, so that many clients do not call at the same moment.
8. **What the user does goes first,** before background sync.

### Starting values

These are our own choices, not limits of the services. They are at or below what the services' own or other clients use, and are kept in one place in the code, `account_guard::Limits`. Built for Proton so far.

| | Calls at once | Calls per second | Checks for changes |
| --- | --- | --- | --- |
| Proton, file blocks | 6 | | |
| Proton, everything else | 4 | 4 | Every 30 seconds. Drives shared by others every 60 seconds, or 10 minutes in the background |
| iCloud | 2 | 2 | Every 5 minutes |
| Microsoft | 2 | 2 | Every 5 minutes |
| Gmail over IMAP | 2 connections | | The server tells us (IMAP IDLE) |

The values for Proton are based on the numbers below. For iCloud and Microsoft's web app calls there is little to go on, so they are careful guesses.

## Proton

### Drive

Proton's [SDK rules](https://github.com/ProtonDriveApps/sdk) say that limits count per session and user, and are the same for other apps as for Proton's own. They ask for caching, the change feed, a limit on parallel calls, and growing waits. Frequent checking or walking through all folders can get **both the app and the account** limited. A comment in the source says that different calls can be limited separately.

What Proton's own SDK does:

| | JavaScript | C# |
| --- | --- | --- |
| Files at once | 5 up, 5 down | |
| Blocks of 4 MiB at once | Files of about 40 MiB in total | 6 |
| Calls at once when loading item details | 15, one per volume | |
| Items per call | 100 | |
| `429` without `Retry-After` | 10 seconds | 1.75 seconds, doubled each time, at most 4 repeats |
| `429` again and again | After 50 in a row, all calls fail until a minute has passed since the last one | |
| `5xx` | One repeat after 1 second. After 10 in a row, a pause of a minute | |
| Checks for changes | Own files 30 seconds, others 60 seconds or 10 minutes in the background | |

**Odd:** the SDK's Kotlin version waits at most 60 seconds, even when `Retry-After` asks for longer. We should not copy that.

We stop much earlier than after 50 answers, because our rule counts waits, not answers.

What other clients experienced:

- **proton-cli** has at most 8 calls at once. It also shortens long waits, to 30 seconds, and gives up after 4 of them.
- **rclone with 128 checks at once** got ["Too many recent API requests"](https://forum.rclone.org/t/proton-drive-too-many-recent-api-requests/44276) about 3 minutes into a sync of 31,585 files.
- **rclone with 4 calls per second and 3 checks at once** [no longer got `429`](https://forum.rclone.org/t/automatic-two-way-proton-drive-sync-on-linux-bisync-systemd-tuned-against-429-rate-limits/54290) with about 23,000 files. One log line there asked for a wait of 27 seconds. This is one user's own trial, but it is the best number we found.
- **The limit follows the account:** one user [saw the error in Proton's web app](https://forum.rclone.org/t/does-proton-silently-rate-limit-accounts-that-use-rclone-api-with-proton-drive/52548) after large uploads with rclone.

### Sign-in

Repeated sign-ins have a stricter limit of their own. One rclone user [got](https://forum.rclone.org/t/rclone-can-t-connect-to-proton-drive-captcha-errors/52302) `429` with code `2028`, "Too many recent login attempts", and then a captcha. So keep the session and do not sign in at every start.

### Mail, Calendar and Contacts

| | Asks for changes every | At once | On `429` |
| --- | --- | --- | --- |
| Web apps | 30 seconds | At most 10 contact calls per second | Waits as told if that is under 10 seconds, otherwise shows an error. At most 5 tries |
| Proton Mail Bridge | 20 seconds plus up to 20 at random | 32 downloads, which its source calls the most that Proton's API team recommends | Handled by go-proton-api |
| go-proton-api | | | `Retry-After`, or 10 seconds if missing, plus up to 10 at random. Same for `503` |
| proton-cli | 30 seconds | 8 | As for Drive |

[Sending](https://proton.me/support/email-sending-limits): 50 emails an hour and 150 a day on the free plan, where each recipient counts as one. On paid plans the number depends on the account's reputation, with at most 100 recipients per email. Too much spam or undeliverable mail can stop sending for up to 48 hours.

## iCloud

- **Large photo libraries:** icloud-photos-sync reports that limits mostly affect libraries with more than 10,000 items. It then suggests one call every 20 milliseconds, which is far more than we need.
- **Refusals:** `429`, or `503` with `THROTTLED` or `TRY_AGAIN_LATER`. The wait is in the field `retryAfter` or the header `Retry-After`. That project waits 10 seconds if neither is there, and never more than 5 minutes.
- **Sign-in:** the same project warns against signing in more than once an hour.
- **CloudKit for Apple's developers:** a developer [passed on](https://developer.apple.com/forums/thread/114339) from Apple's support that waits begin above 40 fetches per second. This is about apps on Apple devices, so it may not apply to the web apps.
- **[Sending mail](https://support.apple.com/en-us/102198):** 1,000 messages and 1,000 recipients a day, 500 recipients per message, 20 MB per message.

## Microsoft

These limits are for the official ways in. We found none for the web apps' own calls.

- **[Outlook through Graph](https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits),** per app and mailbox: 10,000 requests in 10 minutes, 4 at the same time, and 150 MB of uploads in 5 minutes.
- **[SharePoint and OneDrive for work or school](https://learn.microsoft.com/en-us/sharepoint/dev/general-development/how-to-avoid-getting-throttled-or-blocked-in-sharepoint-online),** per user: 3,000 requests in 5 minutes, 50 GB up and 100 GB down an hour. Personal OneDrive is not mentioned.
- **Blocks:** rare, for heavy use over a long time. The answer is then `503` until the cause is fixed.
- **Name:** calls without a clear `User-Agent` are given lower priority.
- **abraunegg/onedrive** uses 8 transfers at once, and 16 at most.

## Gmail

- **[Connections](https://support.google.com/mail/answer/7126229):** 15 mail clients at once per account, counted together with the user's phone and other programs.
- **[Session length](https://developers.google.com/workspace/gmail/imap/imap-smtp):** about 24 hours, then the client has to connect again. That is not a warning sign.
- **[Sending](https://support.google.com/mail/answer/22839):** 500 emails a day. After that, sending is closed for 1 to 24 hours. A mail client can have [100 recipients](https://developers.google.com/workspace/gmail/imap/imap-smtp) per message.
- **Large folders:** Google suggests showing at most 10,000 emails per folder over IMAP.
