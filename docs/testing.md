# Testing

There is no imitation of Proton. What Proton answers is tested against Proton, on the test account. Everything else is tested without a service.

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
| The Accounts service | Over its real socket: restarts, lost connections, a block in one app stopping the others, a service that can't be reached |
| Pages | In a real browser, from the program itself to the service. Controls are found by role and name, as a screen reader finds them |
| Accessibility | On every page the tests open: names, headings, contrast, target size, and no sideways scrolling at 320 pixels. The colors are also checked in `app-ui` |
| The web page's lock | Without the key, with a wrong key, and from another site |
| MCP | The protocol in `app-mcp`, the tools in each app |
| Drive's window | It opens, on a screen nobody sees (`xvfb-run` and `xdotool`) |
| That nothing in Drive is forgotten | `coverage.rs` fails if a command, tool, operation or control appears in no test. What is left out is listed there with the reason |

## Against the real Proton

Install the Accounts app and sign in with the **test account**. Then name its address, so that no other account can be used by mistake:

```bash
read -r CONNECTIVITY_TEST_ACCOUNT && export CONNECTIVITY_TEST_ACCOUNT
cargo test --workspace -- --ignored --test-threads=1
```

- The tests use the installed app's sign-in, limits and pauses. If Proton objects to anything, the account stops, and so do the tests.
- Each test that writes makes one new folder, works only in it, and deletes it for good by its ID, also when the test fails. The rest of the drive, and the rest of the trash, is not touched.
- Drive's own tests refuse to run if Drive may use any other account, because the app shows all of them together. In Accounts, turn Drive off for the others.
- `CONNECTIVITY_PICTURES` names a folder for pictures of the pages, for a person to look at.
- They cover signing in and renewing a session, pausing and resuming, folders, files of every size, resumed downloads, renaming, moving, copying, versions, the trash, thumbnails, computers, public links, saved links, search and transfers. Drive does it all again through its commands, MCP tools and pages, and through the window's own version of the pages in a browser.

### Someone who receives

`CONNECTIVITY_TEST_RECEIVER` is the address of someone who agreed to get test invitations by email. Without it, these tests send nothing and say so.

1. With only the test account signed in, the tests above send five invitations from Drive.
2. Then sign in the receiver and let Drive use it, and run this alone. It sends two more:

   ```bash
   cargo test -p proton-drive --test receive -- --ignored --test-threads=1
   ```

3. Sign the receiver out again, or turn Drive off for it.

The receiver may be someone's real account. It only answers these invitations and reads what the test shares, by its ID. Nothing else in it is listed, and nothing is written to it.

Never use another account, and never cause a block on purpose ([account protection](apis/account-protection.md)).

CI never runs these tests, because it has no account to sign in with. They run only by hand, so a green pull request says nothing about them.

## What is not tested

- **How a real block looks.** Proton is never provoked, so the signs in [account protection](apis/account-protection.md#proton) come from its source code.
- **Drive as the one who receives:** answering invitations, using, copying and leaving shared items in the app itself. The receiver is a real account, so the app must not look into it. The calls below the app are tested.
- **Copying between two accounts.** It needs a second account to write to.
- **Letting in someone who made an account after the invitation.** It needs a new person each time.
- **"Empty the trash".** The test account's trash holds other things. It deletes the items it lists, as "Delete forever" does, and that is tested.
- **Online documents.** Only Proton's own page makes them.
- **"Show more" in long folders.** It needs hundreds of files.
- **The desktop's own window for choosing files.**
- **A screen reader**, by a person.
