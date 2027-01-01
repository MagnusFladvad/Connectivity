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
| For every app | `app-ui`, `app-mcp`, `app-testkit` |
| Proton | `proton-api` (calls), `proton-crypto` (keys), `proton-auth` (sign-in), `proton-drive`, `proton-calendar` |
| Calendars of any service | `calendar-data` (events, repeats, calendar files) |
| Tests against the real Proton | `proton-testkit` |
| Apps | The folders in `apps/` |

**Apps are written for any service.** Code that only fits one service goes in that service's crates, or behind a `match` on `Service`, which the compiler then shows for every new service. For Connectivity that is: its facts in `Service` (`accounts-client`), its sentences in `services.rs`, and its sign-in in the hub. Drive's code for one service is in a folder of its own, its `services.rs` lists them, and a test fails if any other file names a service.

A service's crates know nothing about the apps, the desktop or how accounts are stored, so they work on any platform. The Proton crates started as [pdsync](https://github.com/MagnusFladvad/pdsync)'s.

## The service

One background process per user holds every sign-in. The first app that needs it starts it, and it ends ten minutes after the last one stops using it.

**Before each call to Proton, an app asks the service.** The service answers when the call may be sent, or that the account is paused. Afterwards the app reports what Proton answered. All apps together therefore stay within one account's [limits](apis/rate-limits.md#rules-for-our-apps), and a block stops all of them at once. An app that ends in the middle of a call counts as a call without an answer.

**The service alone renews tokens.** Proton's refresh tokens work once, so two apps renewing the same session would end it. Apps get short-lived access tokens and the password that opens the account's keys. The refresh token never leaves the service.

**An account can have two sessions.** The one from the sign-in with the password may do nearly everything. Drive needs less, so it never gets that one: the service uses it to approve a session that may only use Drive, as Proton's web page does ([tested](apis/proton.md#a-smaller-session-from-this-one)). `Service::way_for` in `accounts-client` says which app uses which. The sign-in [on the Proton page](connectivity.md#on-the-proton-page) gives only the smaller one.

**After an update** the old service may still run. The next app that starts sees that the file of the service's program is gone, ends it, and starts the new one.

**What the socket protects against:** other users of the computer. It does not tell the user's own programs apart. An app says which one it is, and is believed, because any program of the user could read the user's files anyway. Turning an app off for an account is a choice, not a wall.

## One app, on the desktop and on the web

An app is one Dioxus component. `app_ui::desktop` shows it in a window. `app_ui::web` runs the same component on the server and keeps the browser's page in step over a WebSocket, so account data and keys stay on the server and only what is on the screen is sent.

The web page asks for a key, accepts only requests from its own address, and allows no scripts but its own.
