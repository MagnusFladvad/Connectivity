# Testing

There is no imitation of Proton. What Proton answers is tested against Proton, on the test account. Everything else is tested without a service. [What each run gave](test-results.md) is written down, failures too.

## Without an account

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --check
```

These send nothing to Proton. They need Chromium or Chrome for the pages, found in `PATH` or named by `CONNECTIVITY_BROWSER`.

| What | How |
| --- | --- |
| When an account waits, stops and resumes | Every rule in [account protection](apis/account-protection.md) with a made-up clock, in `account-guard` |
| What each of Proton's answers means | The table of warning signs, in `proton-api` |
| Encryption | With new keys. Damaged data must give errors, not crashes |
| The service that holds the accounts | Over its real socket: restarts, lost connections, a block in one app stopping the others, a service that can't be reached |
| Pages | In a real browser, from the program itself to the service. Controls are found by role and name, as a screen reader finds them |
| Accessibility | On every page the tests open: names, headings, contrast, target size, and nothing wider than its place at five window sizes from 320 to 1920 pixels. The colors are also checked in `app-ui` |
| The layout of Drive and Calendar | `src/ui/layout.rs` in each app opens every kind of page with two accounts and long names, at the same sizes. The files and events are made up, so it tests only the layout, nothing about a service. Set `CONNECTIVITY_PICTURES` to a folder to save a picture of each page |
| The web page's lock | Without the key, with a wrong key, and from another site |
| Days, repeats, time zones and calendar files | With made-up events, in `calendar-data` |
| Commands and MCP | Every command and every tool of an app, by running the program. The protocol itself in `app-mcp` |
| Connectivity's window | It opens the other apps, with a made-up one |
| A service from before an update | It is recognized by its deleted file |
| The windows of Drive and Calendar | They open, on a Wayland desktop nobody sees (`sway` without a screen) |
| Dragging files in | With files and folders in folders: into the open folder, and where Drive has to ask |
| Moving files | `layout.rs`: dragging inside Drive, every shortcut, and one answer for several names. `transfers.rs` and `handed.rs`: an original goes only after all of it has arrived, and never if it was skipped, refused, stopped or changed meanwhile |
| Opening a file | `apps/connectivity-drive/tests/opened.rs`, with stand-ins for the user's programs: the copy can only be read, and is deleted when the program closes, and the next time if Drive was stopped. It says so when no program can open the file. It needs `fusermount3` |
| Links in a window | A click opens the page through the desktop: a real window on the same kind of screen, and a stand-in for `xdg-open` that notes the address |
| That nothing in Drive or Calendar is forgotten | `coverage.rs` fails if a command, tool, operation or control appears in no test. What is left out is listed there with the reason |

## Against Gmail

`cargo run -p gmail-access` asks Gmail's servers what they offer, and signs in nowhere. `cargo run -p gmail-access -- sign-in` asks for an address and an app password in two dialogs (KDE's `kdialog`) and tries them once. It only reads, sends no mail, and prints counts, never content. The results are in [Gmail](apis/gmail.md).

## Against the real Proton

Install Connectivity and sign in with the **test account**. Then name its address, so that no other account can be used by mistake:

```bash
read -r CONNECTIVITY_TEST_ACCOUNT && export CONNECTIVITY_TEST_ACCOUNT
cargo test --workspace -- --ignored --test-threads=1
```

- The tests use the installed app's sign-in, limits and pauses. If Proton objects to anything, the account stops, and so do the tests.
- Each test that writes makes one new folder, works only in it, and deletes it for good by its ID, also when the test fails. The rest of the drive, and the rest of the trash, is not touched.
- Calendar's tests work in one or two calendars that are kept from test to test, because Proton lets an app delete a calendar only for a short time after the password. Each test starts with emptying its calendar. A free account has room for three calendars. If there is none left for a second one, a test that moves events uses the account's own calendar: it leaves what was there alone, and deletes what it added. The two `live_delete.rs`, in `proton-calendar` and in Calendar, make and delete calendars. They run right after the password, one test at a time, and start with deleting the calendars of the other tests. Some tests choose another default calendar for a moment, and then choose the old one again.
- The two `live_people.rs` send emails, so somebody has to agree to get them first. `CONNECTIVITY_TEST_GUESTS` holds their addresses, with commas between them. The first gets about nine emails in one run, any other three. `an_invitation_is_answered` needs an event called "Connectivity test" that another account invited the test account to, by hand. It answers three times, and each answer is an email.
- The tests of Drive and Calendar themselves refuse to run if the app may use any other account, because it shows all of them together. In Connectivity, turn the app off for the others.
- `CONNECTIVITY_PICTURES` names a folder for pictures of the pages, for a person to look at.
- They print Proton's status and code for each refusal (`ANSWER`), and what they could not reach (`NOT TESTED`). Add `--nocapture` to see it.

| What | Where |
| --- | --- |
| Session renewal, one sign-in with the password for every app, the profile, a sign-in that waits and is given up, pausing and resuming from the library, the terminal and the page | `apps/connectivity/tests/live.rs` |
| Folders, files of every size, resumed downloads, renaming, moving, copying, versions, the trash, thumbnails, computers, public links, saved links, search | `crates/proton-drive/tests/live.rs` |
| Account, keys, space, the change feed, free names, odd names, folders in every order, more items than fit in one call | `crates/proton-drive/tests/live_calls.rs` |
| The change feed of a file, one block of a large file, many small files | `crates/proton-drive/tests/live_offline.rs` |
| A key dated after Proton's own time, which Proton refuses | `crates/proton-drive/tests/live_clock.rs` |
| Taken names, changes from elsewhere, deleted items, broken-off uploads, unfinished drafts, wrong use | `crates/proton-drive/tests/live_refusals.rs` |
| Drive's MCP tools, its pages in a browser, and the programs its window opens | `apps/connectivity-drive/tests/live*.rs` |
| A folder that is always kept and mounted: reading, adding and deleting there, and a file added elsewhere | `apps/connectivity-drive/tests/live_mount.rs` |
| What the session for Calendar and the one for Mail may read | `crates/proton-testkit/tests/reach.rs` |
| Events, every kind of repeat, changing one, later or all of them, changes from elsewhere, moving, files, calendars | `crates/proton-calendar/tests/live.rs` |
| Inviting people, telling them about changes, answering invitations | `crates/proton-calendar/tests/live_people.rs` and `apps/connectivity-calendar/tests/live_people.rs`. They send emails: see below |
| Deleting calendars, following a link, holidays | `crates/proton-calendar/tests/live_delete.rs`, and with the app itself `apps/connectivity-calendar/tests/live_delete.rs` |
| The name of a followed calendar, and adding and removing holidays with the app | `crates/proton-calendar/tests/live_follow.rs`, `apps/connectivity-calendar/tests/live_holidays.rs`. The first runs right after the password. The others need no new sign-in, but room for one more calendar |
| Calendar's MCP tools and pages, and the window's own version of the pages in a browser | `apps/connectivity-calendar/tests/live*.rs` |

### Someone who receives

`CONNECTIVITY_TEST_RECEIVER` is the address of someone who agreed to get test invitations by email. Without it, these tests send nothing and say so.

1. With only the test account signed in, the tests above send four invitations from Drive.
2. Then sign in the receiver and let Drive use it, and run this alone. It sends two more:

   ```bash
   cargo test -p proton-drive --test receive -- --ignored --test-threads=1
   ```

3. Sign the receiver out again, or turn Drive off for it.

The receiver may be someone's real account. It only answers these invitations and reads what the test shares, by its ID. Nothing else in it is listed, and nothing is written to it.

### A sign-in with the password

`crates/proton-testkit/tests/password.rs` finds out what a sign-in with the password may read (see [Proton](apis/proton.md#sign-in-with-the-password)). It needs a person at a terminal, so it is run by name:

```bash
cargo test -p proton-testkit --test password a_password_sign_in -- --ignored --nocapture
```

It asks for the test account's password at a hidden prompt, and does not keep, print or send it. `the_password_again_unlocks_for_a_while` in the same file proves the password again on Calendar's session, as Calendar does before it deletes a calendar. That one has not run yet. If Proton wants to know that you are a person, it shows the address of Proton's page for that, and waits. Run one of the two by name: each proves the password once per run, at most three times a day together, and tries nothing again. The sign-in signs out at the end.

Never use another account, and never cause a block on purpose ([account protection](apis/account-protection.md)).

CI never runs these tests, because it has no account to sign in with. They run only by hand, so a green pull request says nothing about them.

## What is not tested

- **A real block, a rate limit or a human check.** Proton is never provoked, so the signs in [account protection](apis/account-protection.md#proton) come from its source code.
- **A full drive.** It would take filling the account.
- **A session that Proton ended.** It would sign the account out.
- **Approving a sign-in, and signing out at Proton.** Both need a person in the browser.
- **The code of a second step, a second password and a wrong password.** The test account has neither of the first two, and wrong passwords could lock it. The steps come from go-proton-api's source code.
- **A file of more than 20 blocks** (80 MB), where the list of blocks comes in several parts.
- **Drive as the one who receives:** answering invitations, using, copying and leaving shared items in the app itself. The receiver is a real account, so the app must not look into it. The calls below the app are tested.
- **Copying between two accounts.** It needs a second account to write to.
- **Taking back an invitation that was declined.** The test is written but has not run, because each run sends an email.
- **Letting in someone who made an account after the invitation.** It needs a new person each time.
- **Dragging and pasting between the real window and a file manager** is not part of the tests. It was tried with made-up files and a script that moves the pointer, on 2027-01-01: [what each one did](test-results.md).
- **Real programs that open files** are not part of the tests either. By hand, Kate, Okular, Gwenview and LibreOffice opened a copy, and it was gone a few seconds after they quit.
- **Online documents.** Only Proton's own page makes them.
- **"Show more" in long folders.** It needs hundreds of files.
- **Events with people in Calendar:** events with more than one page of answers, and moving an event that has people.
- **Shared calendars.** They need a paid plan.
- **The password for a followed calendar.** A person typed it to delete an own one, which worked, and both use the same call. What the app says to a wrong password or a human check is only tested offline.
- **Calendar's alerts as notices on the desktop.** That they are sent once and on time was tried by hand, with a stand-in for the desktop, but not how KDE shows them.
- **The desktop's own window for choosing files.**
- **A screen reader**, by a person.

## Against iCloud, OneDrive and Google

`tests/web-login-probe` finds out what our own code can read with the login in Brave. It only reads. It prints statuses, key names and counts, never values, and stops at the first sign of a block:

```bash
cd tests/web-login-probe
cargo run -- icloud
cargo run -- onedrive
cargo run -- google 0
```

The number is the one in Google's address, `/u/0/`, for the account. What was found is in the [iCloud](apis/icloud.md), [Microsoft](apis/microsoft.md) and [Google](apis/google.md) notes.
