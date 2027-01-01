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
| Drive's layout | `apps/connectivity-drive/src/ui/layout.rs` opens every kind of page with two accounts and long names, at the same sizes. Its files are made up, so it tests only the layout, nothing about a service. Set `CONNECTIVITY_PICTURES` to a folder to save a picture of each page |
| The web page's lock | Without the key, with a wrong key, and from another site |
| Commands and MCP | Every command and every tool of an app, by running the program. The protocol itself in `app-mcp` |
| Connectivity's window | It opens the other apps, with a made-up one |
| A service from before an update | It is recognized by its deleted file |
| Drive's window | It opens, on a screen nobody sees (`xvfb-run` and `xdotool`) |
| Dragging files in | On the web page, with files and folders in folders: into the open folder, and where Drive has to ask |
| Moving files | `layout.rs`: dragging inside Drive, every shortcut, and one answer for several names. `transfers.rs` and `handed.rs`: an original goes only after all of it has arrived, and never if it was skipped, refused, stopped or changed meanwhile |
| Opening a file | `apps/connectivity-drive/tests/opened.rs`, with stand-ins for the user's programs: the copy can only be read, and is deleted when the program closes, and the next time if Drive was stopped. It says so when no program can open the file. It needs `fusermount3` |
| Links in a window | A click opens the page through the desktop: a real window on the same kind of screen, and a stand-in for `xdg-open` that notes the address |
| That nothing in Drive is forgotten | `coverage.rs` fails if a command, tool, operation or control appears in no test. What is left out is listed there with the reason |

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
- Drive's own tests refuse to run if Drive may use any other account, because the app shows all of them together. In Connectivity, turn Drive off for the others.
- `CONNECTIVITY_PICTURES` names a folder for pictures of the pages, for a person to look at.
- They print Proton's status and code for each refusal (`ANSWER`), and what they could not reach (`NOT TESTED`). Add `--nocapture` to see it.

| What | Where |
| --- | --- |
| Session renewal, one sign-in with the password for every app, the profile, a sign-in that waits and is given up, pausing and resuming from the library, the terminal and the page | `apps/connectivity/tests/live.rs` |
| Folders, files of every size, resumed downloads, renaming, moving, copying, versions, the trash, thumbnails, computers, public links, saved links, search | `crates/proton-drive/tests/live.rs` |
| Account, keys, space, the change feed, free names, odd names, folders in every order, more items than fit in one call | `crates/proton-drive/tests/live_calls.rs` |
| A key dated after Proton's own time, which Proton refuses | `crates/proton-drive/tests/live_clock.rs` |
| Taken names, changes from elsewhere, deleted items, broken-off uploads, unfinished drafts, wrong use | `crates/proton-drive/tests/live_refusals.rs` |
| Drive's commands, MCP tools and pages, and the window's own version of the pages in a browser | `apps/connectivity-drive/tests/live*.rs` |

### Someone who receives

`CONNECTIVITY_TEST_RECEIVER` is the address of someone who agreed to get test invitations by email. Without it, these tests send nothing and say so.

1. With only the test account signed in, the tests above send five invitations from Drive.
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

It asks for the test account's password at a hidden prompt, and does not keep, print or send it. `the_password_again_unlocks_for_a_while` in the same file proves the password again on Calendar's session, which is thought to allow deleting a calendar. That one has not run yet. If Proton wants to know that you are a person, it shows the address of Proton's page for that, and waits. Run one of the two by name: each proves the password once per run, at most three times a day together, and tries nothing again. The sign-in signs out at the end.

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
- **Dragging and pasting between the real window and a file manager** is not part of the tests. It was tried with made-up files and a script that moves the pointer, on 2027-01-01: [what each one did](test-results.md). Plasma 6's own Dolphin has not been tried.
- **Real programs that open files** are not part of the tests either. By hand, Kate, Okular, Gwenview and LibreOffice opened a copy, and it was gone a few seconds after they quit.
- **Online documents.** Only Proton's own page makes them.
- **"Show more" in long folders.** It needs hundreds of files.
- **The desktop's own window for choosing files.**
- **A screen reader**, by a person.

## Against the real iCloud

`tests/icloud-probe` only reads. It prints statuses, key names and counts, never values, and stops at the first sign of a block. It uses the iCloud login in Brave:

```bash
cd tests/icloud-probe && cargo run -- read brave
```

What it found is in the [iCloud notes](apis/icloud.md).
