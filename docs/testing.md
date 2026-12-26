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
| Commands and MCP | Every command and every tool of an app, by running the program. The protocol itself in `app-mcp` |

## Against the real Proton

Install the Accounts app and sign in with the **test account**. Then name its address, so that no other account can be used by mistake:

```bash
read -r CONNECTIVITY_TEST_ACCOUNT && export CONNECTIVITY_TEST_ACCOUNT
cargo test --workspace -- --ignored --test-threads=1
```

- The tests use the installed app's sign-in, limits and pauses. If Proton objects to anything, the account stops, and so do the tests.
- Each test that writes makes one new folder, works only in it, and deletes it for good by its ID, also when the test fails. The rest of the drive, and the rest of the trash, is not touched.
- They print Proton's status and code for each refusal (`ANSWER`), and what they could not reach (`NOT TESTED`). Add `--nocapture` to see it.

| What | Where |
| --- | --- |
| Session renewal, for Mail and Calendar too (sign in with the password first), the profile, a sign-in that waits and is given up, pausing and resuming from the library, the terminal and the page | `apps/connectivity-accounts/tests/live.rs` |
| Folders, files of every size, resumed downloads, renaming, moving, copying, versions, the trash | `crates/proton-drive/tests/live.rs` |
| Account, keys, space, the change feed, free names, odd names, folders in every order, more items than fit in one call | `crates/proton-drive/tests/live_calls.rs` |
| A key dated after Proton's own time, which Proton refuses | `crates/proton-drive/tests/live_clock.rs` |
| Taken names, changes from elsewhere, deleted items, broken-off uploads, unfinished drafts, wrong use | `crates/proton-drive/tests/live_refusals.rs` |

### A sign-in with the password

`crates/proton-testkit/tests/password.rs` finds out what a sign-in with the password may read (see [Proton](apis/proton.md#sign-in-with-the-password)). It needs a person at a terminal, so it is run by name:

```bash
cargo test -p proton-testkit --test password -- --ignored --nocapture
```

It asks for the test account's password at a hidden prompt, and does not keep, print or send it. If Proton wants to know that you are a person, it shows the address of Proton's page for that, and waits. It signs in once per run, at most three times a day, tries nothing again, and signs out at the end.

Never use another account, and never cause a block on purpose ([account protection](apis/account-protection.md)).

## What is not tested

- **A real block, a rate limit or a human check.** Proton is never provoked, so the signs in [account protection](apis/account-protection.md#proton) come from its source code.
- **A full drive.** It would take filling the account.
- **A session that Proton ended.** It would sign the account out.
- **Approving a sign-in, and signing out at Proton.** Both need a person in the browser.
- **The code of a second step, a second password and a wrong password.** The test account has neither of the first two, and wrong passwords could lock it. The steps come from go-proton-api's source code.
- **A file of more than 20 blocks** (80 MB), where the list of blocks comes in several parts.
- **Sharing**, which needs a second account.
- **A screen reader**, by a person.
