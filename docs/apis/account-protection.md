# Account protection

When a service starts to block or question our calls, all calls for that account stop until the user starts them again. An ordinary "slow down" answer only pauses them. The crate `account-guard` does this for every service, and the [Accounts service](../architecture.md#the-accounts-service) keeps the state. Built for Proton so far.

No warning sign was triggered on purpose. All signs are **Read** in the sense of the [README](README.md) unless marked Observed.

## What the apps do

| Level | When | What happens |
| --- | --- | --- |
| Wait | One `429` or `503`, or a "try again later" answer | All calls for the account wait as described in [Rate limits](rate-limits.md#rules-for-our-apps). Then one call is tried |
| Sign in again | The session has expired, and renewing it once was refused | All calls stop. The user is asked to sign in |
| Stop | A stop sign from the tables below, a third wait in a row, or a third refusal in a row that we do not recognise | All calls stop. The user sees what the service answered |

Rules:

1. **The stop covers the whole account.** The Accounts app keeps the state, and every app and MCP server checks it before each call. One app must not continue where another was stopped.
2. **It survives a restart.** Restarting an app or the computer does not clear it.
3. **Only the user can start the account again.** The first call after that is a single small read. If it is refused, the account stops again.
4. **Never sign in again automatically after a refused sign-in.** Repeated attempts are what lock accounts.
5. **Never solve a verification or captcha.** The user does it on the service's own page.
6. **Waiting changes are kept, not lost.** Before one is sent again, the app checks whether it already went through.
7. **Record the sign:** time, service, kind of call, status and code. Never tokens, addresses or content.
8. **Other accounts continue**, except after a sign that points to the network, such as Proton's `2028`. Then all accounts at that service stop.

The number of waits is our own choice, to be adjusted when we learn more from ordinary use. Never test it by provoking a real service.

## Why not switch to imitating a browser?

- **It would mean getting around a block.** The service has just said no. Continuing in disguise from the same account and address can turn a short pause into a locked account.
- **Proton forbids it.** Its [SDK rules](https://github.com/ProtonDriveApps/sdk) do not allow other clients to pose as Proton's own apps.
- **It would often not help.** Most of the signs below belong to the account, session or network, not to the program that calls.

Instead, the calls follow the web app's order and pace from the start, so that blocks are less likely. When an account is stopped, "Open in browser" takes the user to the real web app, where they can keep working and answer any verification.

## Warning signs

### Proton

| Sign | Meaning | Level |
| --- | --- | --- |
| `429`, or `503` | Too many requests. Wait as told by `Retry-After` | Wait |
| Code `2028`, with varying HTTP status | Shut out for a while. Proton's source calls it "banned" | Stop |
| Code `9001` | Human verification wanted | Stop |
| Code `9002` | Device verification wanted | Stop |
| Code `10003` | Account disabled | Stop |
| Code `12100` | Account restricted | Stop |
| Code `5003` | App version refused. Every installation is affected, so it needs an update from us | Stop |
| Code `8002` or `12060` | Wrong password or two-factor code | Sign in again |
| `401`, then `400`, `401` or `422` when renewing the session | Session ended | Sign in again |

Proton's web app also stops all further calls after `5003` or an ended session. A `409`, `429` or `5xx` while renewing does not mean that the session ended.

### iCloud

| Sign | Meaning | Level |
| --- | --- | --- |
| `429`, or CloudKit `THROTTLED`, `TRY_AGAIN_LATER`, `ZONE_BUSY` | Too many requests, or busy | Wait |
| Code `-20209`, or "[locked for security reasons](https://support.apple.com/en-us/102640)" | Account locked. Apple names too many wrong passwords as the cause | Stop |
| `tooManyCodesValidated` or `securityCodeLocked` | Too many two-factor codes | Stop |
| `503` during sign-in | Sign-in refused, although the text says "temporarily unavailable" | Stop |
| CloudKit `ACCESS_DENIED` | Access refused | Stop |
| Sign-in prompts on the user's devices that they did not start | Our app may be signing in again and again. The app cannot see this, so the user needs a visible stop button | Stop |
| `421` (Observed), or CloudKit `AUTHENTICATION_FAILED` | Session ended | Sign in again |
| `450` (Observed) | Find Devices wants the password again. This is normal and concerns Find Devices only | Ask the user, other calls continue |

### Microsoft

| Sign | Meaning | Level |
| --- | --- | --- |
| `429`, or `503` | Too many requests. Wait as told by `Retry-After` | Wait |
| "[Account has been locked](https://support.microsoft.com/en-us/accounts-billing/manage/microsoft-account-has-been-locked)" or "Let's prove you're human" | Account locked | Stop |
| `AADSTS50053` | Locked after wrong passwords, or the address is seen as malicious | Stop |
| `AADSTS50196` | The same request was repeated too often. The fault is in our app | Stop |
| `AADSTS50057` or `AADSTS53003` | Account disabled, or blocked by the organisation's rules | Stop |
| `AADSTS50076` or `AADSTS70043` | Two-factor sign-in wanted, or sign-in too old | Sign in again |

The `AADSTS` codes come from [Microsoft's list](https://learn.microsoft.com/en-us/entra/identity-platform/reference-error-codes) for work and school accounts. How Outlook's internal `service.svc` calls show a block is unknown. Until it is, any unexpected refusal there counts as a stop sign.

### Gmail

| Sign | Meaning | Level |
| --- | --- | --- |
| "Too many simultaneous connections" | More than [15 mail clients](https://support.google.com/mail/answer/7126229) at once for the account | Wait, with fewer connections |
| "Invalid credentials" or "Username and password not accepted" | App password wrong or withdrawn | Sign in again |
| Any other refused IMAP sign-in, above all one that asks for a sign-in in the browser | Google wants to check the user | Stop |
| `429`, a captcha page, or a redirect to the sign-in page in web calls | Assumed from how the web works in general. Not found in a Gmail source | Stop |

## Not block signs

Some refusals look alarming but are normal, such as Proton's `409` for a busy mailbox. They are listed under "Answers that mislead" in the [comparison](comparison.md#answers-that-mislead).
