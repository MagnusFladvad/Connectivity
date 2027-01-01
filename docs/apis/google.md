# Google Calendar and Drive

Marks are explained in the [README](README.md). Observed and tested on 2027-01-01 with a personal account, only reading. Mail is in [Gmail](gmail.md).

We register no app with Google, which rules out its [Calendar](https://developers.google.com/workspace/calendar/api/guides/overview) and [Drive](https://developers.google.com/workspace/drive/api/guides/about-sdk) APIs (Read). What is left is the web app, with the login that the browser holds.

## Our own code with the browser's login (Tested)

`tests/web-login-probe` takes Google's cookies from Brave on Linux and calls itself `Connectivity/0.1`. Google let it in. `{n}` is the number of the account in that browser.

| Call | Answer |
| --- | --- |
| GET `calendar.google.com/calendar/u/{n}/r` | `200`, the page |
| GET `drive.google.com/drive/u/{n}/my-drive` | `200`, the page |
| GET `calendar.google.com/calendar/u/{n}/exporticalzip` | `200`, a zip file: what "Export" in Calendar's settings fetches. Only its first two bytes were read |
| POST `drivefrontend-pa.clients6.google.com/v1/items:list`, without a key | `403`, `ACCESS_DENIED` |

Each of the first three renewed 6 or 7 cookies. The program does not write them back to the browser.

## Web app calls (Observed)

| Our app | Host | Calls |
| --- | --- | --- |
| Calendar | `calendar.google.com/calendar/u/{n}/` | POST `sync.prefetcheventrange` when another week is opened, `sync.sync`, `secondarycalendars`, `hello` |
| Drive | `drivefrontend-pa.clients6.google.com/v1/` | `items:list`, `changes:list`, `changes:getLargestChangeId`, `apps:list`, `account` |

- **Calendar's headers:** `X-If-No-Redirect`, `X-Is-Xhr-Request`, `Content-Type`.
- **Drive's headers** were not recorded. Cookies alone are most likely not enough, as the refusal above shows.

## Not tested

- The content of the export, how fresh it is, and how often it may be fetched.
- Listing, downloading or changing files in Drive.
- The bodies of Calendar's own calls, and changing events.
- Whether repeated use signs the browser out.
