# Comparison with other projects

How other open-source projects call the same services, compared with what we observed, and what looked odd. Read on 2026-12-24 from their current source code, change logs and public forum posts. Everything here is marked **Read** in the sense of the [README](README.md): none of the projects was run, and none of the workarounds is tested by us.

The projects themselves are listed in the file for each service.

## What this means for us

1. **Names decide who gets blocked.** Use one honest, fixed name per app, in the format Proton asks for.
2. **Sign in rarely.** The reports of blocking we found were about signing in or many requests. Keep the session, and never retry a refused sign-in in a loop.
3. **One change feed instead of repeated listing.** Proton's web apps, Proton Mail Bridge and proton-cli all do this.
4. **Read the code in the answer, not only the HTTP status.** Both Proton and Apple send misleading statuses.
5. **After an unclear failure, check before repeating.** A change may have gone through even though the answer was lost.

## Proton

### Name sent in `x-pm-appversion`

| Project | Sends | Remark |
| --- | --- | --- |
| Proton's web apps (observed) | `web-mail@…`, `web-drive@…` | Reserved for Proton |
| rclone | `external-drive-rclone@…` | Follows Proton's rule. The user can change it |
| go-proton-api | `go-proton-api` unless changed | |
| proton-cli, hydroxide | `Other` | Works outside Drive's naming rule |

**Odd:** hydroxide also sends the `User-Agent` of Firefox 101 from 2022 while calling itself `Other`, still sends the old `x-pm-apiversion: 3`, and uses some addresses without version numbers, such as `/contacts`. We observed none of this in the web app.

### Reports of blocking

- **May 2024:** a user [reported](https://forum.rclone.org/t/rclone-blocked-by-proton/46203) that Proton's abuse team blocked their sign-in and named rclone as the reason.
- **October 2025:** sign-in through rclone [refused](https://forum.rclone.org/t/proton-drive-rejecting-rclone/52914) with code `2028`, "potentially abusive traffic coming from your network". The user was on a VPN.
- **March 2026:** rclone uploads [stopped working](https://forum.rclone.org/t/protondrive-fix-takes-100-lines/53519) because Proton began to require a verification token for each block. This matches the `verification` call we observed. It was a change of the API, not a block.

These are users' own reports, and we have not confirmed the causes.

### Answers that mislead

| Answer | Meaning | Source |
| --- | --- | --- |
| `2028`, with varying HTTP status | Temporarily shut out. Treat it like `429` | proton-cli |
| `9001` | Human verification needed. Show Proton's page to the user, never solve it | proton-cli, go-proton-api |
| `409` on emptying a folder or running filters | The mailbox is busy with an earlier job. Wait, up to a minute | proton-cli |
| `400` with `2001` on editing contacts | Sometimes only "too fast". Edits 3 seconds apart were never refused | proton-cli |
| `2500` on upload | The name is taken, possibly by an unfinished draft from an upload that stopped | rclone, proton-cli |
| `50016` on a new filter | Refused, but the filter was saved anyway, turned off | proton-cli |
| `500` on the security log | More than 150 entries were asked for | proton-cli |

### Limits not found in any documentation

- At most 150 messages per page, and 50 Drive items per batch.
- Calendar events: three months at once is refused. Six weeks, the widest month view, works.
- A conversation has the full text of the newest message only. Older ones must be fetched one by one.
- Keys dated in the future are refused, so use the server's clock. go-proton-api reads it from the `Date` header of every answer.
- A refresh token works once. If the answer to a refresh is lost, asking again can end the session.

### Pacing

| | Asks for changes every | On `429` |
| --- | --- | --- |
| Web apps, proton-cli | 30 seconds | Waits as told by `Retry-After` |
| Proton Mail Bridge | 20 seconds plus up to 20 at random | Handled by go-proton-api |
| go-proton-api | | `Retry-After`, or 10 seconds if missing, plus up to 10 at random. Same for `503` |

The random part keeps many clients from calling at the same moment. We should add it too.

## iCloud

| What | Who | Why it matters |
| --- | --- | --- |
| Poses as Apple's web app | pyicloud, icloud_photos_downloader | Both send a browser's `User-Agent` and Apple's own client ID. We found no way to use these calls under our own name |
| Fixed, differing `clientBuildNumber` | pyicloud `2534Project66`, icloud_photos_downloader `2522Project44` | Neither is kept in step with Apple, and it still seems to work |
| Missing `X-Apple-Frame-Id` header gives `503` | icloud_photos_downloader | Since December 2026. The message says "temporarily unavailable", but waiting does not help |
| First sign-in step refused with `-900007` | icloud_photos_downloader | Send it once more with a new key, as the browser does. Only once |
| Correct two-factor code answered with `409` | pyicloud, icloud_photos_downloader | The field `securityCode.valid` tells the truth |
| `421` and `450` | pyicloud | Session expired, and Find Devices wants the password. We observed both |
| `400` on a correct request | rclone | It simply retries. Its source calls iCloud "a mess" |
| Photo library in zone `PrimarySync1` | icloud_photos_downloader | Look the zone up instead of assuming `PrimarySync` |
| Photo lists that end early | icloud_photos_downloader | Compare with the count before deleting anything locally |
| Old photo upload address answers `410` | pyicloud | Apple has shut it down |

Apple changed its sign-in several times in 2024 to 2026, and each change broke these projects until they were updated. Where Apple has a supported route, that route is the safer choice, see [iCloud](icloud.md). We found no confirmed case of an account locked because of these projects, but we did not search thoroughly.

## Microsoft

abraunegg/onedrive uses Microsoft Graph with its own registered app, so its calls differ from the web app calls we observed. What it learned about OneDrive itself still applies:

- **IDs vary:** the same drive ID can come in upper or lower case, and on personal accounts sometimes with 15 characters instead of 16. Normalise before comparing.
- **Files change after upload:** SharePoint edits Office, PDF and HTML files by itself, so size and checksum no longer match. A naive client then uploads or downloads forever.
- **No permanent delete** on personal accounts, although Microsoft's documentation suggested it.
- **`429` and `503`:** wait as told by `Retry-After`. It names itself openly in `User-Agent`, which Microsoft asks for.

A quick search found no maintained open-source project that uses Outlook's internal `service.svc` calls. With those we would be on our own.

## Gmail

gmail.js depends on array positions in Google's internal answers, and its code has gaps marked as unfinished where the meaning is unknown. Mail clients such as himalaya avoid this by using IMAP.
