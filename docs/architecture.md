# How it is built

```
 connectivity-drive   other apps   connectivity (window, web, terminal, MCP)
         │                │                    │
         └─────── accounts-client ─────────────┘
                          │  a socket only the user can open
              connectivity service
              (sign-ins, tokens, one guard per account)
```

Each crate says at the top of its `lib.rs` what it is for. In short:

| Part | Crates |
| --- | --- |
| For every service | `account-guard`, `accounts-client` |
| For every app | `app-ui`, `app-mcp`, `app-testkit`. `app-core` |
| Proton | `proton-api` (calls), `proton-crypto` (keys), `proton-auth` (sign-in), `proton-drive`, `proton-calendar` |
| Calendars of any service | `calendar-data` (events, repeats, calendar files) |
| Tests against the real Proton | `proton-testkit` |
| Apps | The folders in `apps/` |

**Apps are written for any service.** Code that only fits one service goes in that service's crates, or behind a `match` on `Service`, which the compiler then shows for every new service. For Connectivity that is: its facts in `Service` (`accounts-client`), its sentences in `services.rs`, and its sign-in in the hub. Drive's code for one service is in a folder of its own, its `services.rs` lists them, and a test fails if any other file names a service.

**[What is the same in every app is written once](#the-same-in-every-app).** How to work with this structure, step by step, is in [Steps](steps.md).

A service's crates know nothing about the apps, the desktop or how accounts are stored, so they work on any platform. The Proton crates started as [pdsync](https://github.com/MagnusFladvad/pdsync)'s.

## The same in every app

Every app shows things (files, events, mails, photos) in places (folders, calendars, albums), in accounts, at services. The user finds, opens, makes, changes, moves, shares and deletes them. An app's own code says only what is special about its things. The shared code is for every app on the [list](apps.md), also those that nobody has begun: a new app starts from it, and nothing in it may fit only the apps of today.

| The same everywhere | Where it belongs | Today |
| --- | --- | --- |
| Colors, parts, light and dark | `app-ui` | There |
| The window: top bar, side menu with accounts, pages and going back, messages, "No accounts yet", "Try again", reading again after a change | `app-ui` | There: `Window` and `Frame` |
| The settings page, and its settings for every app | `app-ui` | There: `every_app` and the parts |
| Opening each account once, asking all of them at once, going on when one fails | `app-core` | There: `Hub` |
| Finding an account by name, address or ID | `app-core` | There: `find_account` |
| Errors every app can have: offline, paused, sign in again, a file on this computer | `app-core` | There: `Problem` |
| The app's settings and private files, and safe file names | `app-core` | There: `settings` and `files` |
| Starting: the window, the MCP server, the log, the files of a package | `app-ui` | There: `start::run` |
| The MCP protocol | `app-mcp` | There |
| Reading a tool's input, cutting long lists, the sentences about safety and paused accounts | `app-mcp` | There: `arguments` and `instructions!` |
| Sign-ins, limits, pauses | `accounts-client`, `account-guard` | There |
| Driving a browser, accessibility, page sizes | `app-testkit` | There |
| The tests that nothing is forgotten, that the window opens, and that every page fits | `app-testkit` | There: `coverage`, `show` and `Alone`, `Page::check`, `window_opens`, `Desk` |
| Package, launcher, icons, updates | `app-ui` and [the recipe](packaging.md#the-packages) | There |

Drive and Connectivity are still moving onto these, and their copies go as they do. Copy nothing from another app: what two apps need goes into the shared crates.

### The look

Every app is its own app, and all look alike. The [sketches](sketches/README.md) show it, and the colors and sizes are in `app-ui`'s `theme.css`.

- Black and white with thin lines and no boxes. The app's main button is white in the dark look and black in the light one. **Red only warns:** deleting, failures and warnings.
- At the top: the search, the app's main button, and Settings last. `Frame` takes these three and nothing else.
- At the side: the app's places, then the accounts with a small + that opens Connectivity to add one. "Open Connectivity" is at the bottom. In a narrow window the side is behind a menu button.
- An account has the first letter of its name as its mark. When two have the same letter, the second gets a number: A, A2.
- A status is the same mark and words in every app: Online only, Waiting, On its way, On this computer, Paused, Failed.
- Settings are one list with a line for each. "In every app" comes first, and is the same everywhere.

### Only in an app

- What its things are, and the trait that says what it needs from a service (`service.rs`)
- Its own views, forms and dialogs
- Its actions, and the words for them
- Its name, icon and launcher text

| App | Its things | Main view | Only there |
| --- | --- | --- | --- |
| Connectivity | Accounts, apps | Start page | Signing in, which app may use which account, pause history, adding apps to the Claude app |
| Drive | Files, folders | List or tiles | Transfers, versions, trash, public links, computers, storage, dragging to the computer |
| Calendar | Events, calendars | Day, week, month | Repeats, time zones, alerts, guests, holidays, calendar files |
| Mail (on hold) | Mails, folders | List and reading | Drafts, sending, attachments, filters, newsletters, blocked senders |
| Photos (on hold, only sketched) | Photos, albums | Grid by month | Slideshow, video, photo information, hiding |

Two apps may have similar traits, such as "move" and "delete" in both. They stay two traits: a file and a repeating event need different answers, and one trait for both would fit neither. What both get is the same name, the same kind of question and the same button.

### Only in a service

| Part | Crate | Proton's |
| --- | --- | --- |
| Its calls, and what its errors mean | `<service>-api` | `proton-api` |
| Sign-in and keys | `<service>-auth` | `proton-auth` |
| Encryption, with existing libraries | `<service>-crypto`, if it has any | `proton-crypto` |
| One kind of thing | `<service>-<kind>` | `proton-drive`, `proton-calendar`, `proton-mail` |
| Help for its live tests | `<service>-testkit` | `proton-testkit` |

Its errors become the user's words once, for all apps, in `app-core`. Today Drive and Calendar each do that for Proton. Which features it has is said in the app's `services.rs`, and the app shows only those.

What a second service needs as well, such as sending and pacing calls, moves out of the first one's crate then, not before.

### How an app is used

An app has a window and an MCP server, and nothing else. Both call the same functions. Connectivity is the app where users sign in, and the others get their accounts from it.

**On Linux, the apps are for Wayland only.** No code, feature or test of ours is for X11, and the window is not tried any other way. The window framework (Dioxus) still links two libraries made for X11, which the apps never use on Wayland.

**Only Connectivity handles logins and credentials.** It signs in, reads a browser's login, asks for a password and renews a session. Every other app gets from it what a call needs, and never asks for a login or a password, looks for one, or keeps one. A way of signing in is written once, for every app: the browser sign-in for iCloud too.

**Still to remove:** today's apps also have a web page and a command line. Those go from each app as it moves onto the shared code, and from its page in these docs with it. The page tests still need the pages in a browser, so showing them there stays as a tool for tests, and isn't in the installed apps.

### What was tried

On 2027-01-01, in a small program that was not kept: one way of opening accounts for two different service traits, and one window state for any app's pages. Both compiled and ran.

### At the same time

Calendar, Drive and Connectivity move at once, each by its own owner. These shared parts come as they are ready, and the apps take them one by one:

1. `app-core`, and the window, the settings page and starting an app in `app-ui`.
2. The shared parts of `app-mcp` and `app-testkit`.

Mail and Photos are on hold. They and every later app start on the finished parts.

## The service

One background process per user holds every sign-in. The first app that needs it starts it, and it ends ten minutes after the last one stops using it.

**Before each call to Proton, an app asks the service.** The service answers when the call may be sent, or that the account is paused. Afterwards the app reports what Proton answered. All apps together therefore stay within one account's [limits](apis/rate-limits.md#rules-for-our-apps), and a block stops all of them at once. An app that ends in the middle of a call counts as a call without an answer.

**The service alone renews tokens.** Proton's refresh tokens work once, so two apps renewing the same session would end it. Apps get short-lived access tokens and the password that opens the account's keys. The refresh token never leaves the service.

**An account can have two sessions.** The one from the sign-in with the password may do nearly everything. Drive needs less, so it never gets that one: the service uses it to approve a session that may only use Drive, as Proton's web page does ([tested](apis/proton.md#a-smaller-session-from-this-one)). `Service::way_for` in `accounts-client` says which app uses which. The sign-in [on the Proton page](connectivity.md#on-the-proton-page) gives only the smaller one.

**After an update** the old service may still run. The next app that starts sees that the file of the service's program is gone, ends it, and starts the new one.

**What the socket protects against:** other users of the computer. It does not tell the user's own programs apart. An app says which one it is, and is believed, because any program of the user could read the user's files anyway. Turning an app off for an account is a choice, not a wall.

## The pages

An app is one Dioxus component. `app_ui::desktop` shows it in a window. `app_ui::web` runs the same component on the server and keeps the browser's page in step over a WebSocket, so account data and keys stay on the server and only what is on the screen is sent.

The second is [going away](#how-an-app-is-used) as a way to use the apps, and stays for the page tests. It asks for a key, accepts only requests from its own address, and allows no scripts but its own.
