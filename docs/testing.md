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

## Against the real Proton

Install the Accounts app and sign in with the **test account**. Then name its address, so that no other account can be used by mistake:

```bash
read -r CONNECTIVITY_TEST_ACCOUNT && export CONNECTIVITY_TEST_ACCOUNT
cargo test --workspace -- --ignored --test-threads=1
```

- The tests use the installed app's sign-in, limits and pauses. If Proton objects to anything, the account stops, and so do the tests.
- Each test that writes makes one new folder, works only in it, and deletes it for good by its ID, also when the test fails. The rest of the drive, and the rest of the trash, is not touched.
- `CONNECTIVITY_TEST_FRIEND` is the address of a second person who agreed to get test invitations by email. Without it, the test that invites someone sends nothing and says so.
- They cover signing in and renewing a session, pausing and resuming, folders, files of every size, resumed downloads, renaming, moving, copying, versions, the trash, public links, invitations sent, search, transfers, and Drive's commands, MCP tools and pages.

Never use another account, and never cause a block on purpose ([account protection](apis/account-protection.md)).

CI never runs these tests, because it has no account to sign in with. They run only by hand, so a green pull request says nothing about them.

## What is not tested

- **How a real block looks.** Proton is never provoked, so the signs in [account protection](apis/account-protection.md#proton) come from its source code.
- **What others share:** accepting and declining invitations, using shared items, letting in someone who made an account later, and saved links. They need a second account that shares.
- **Copying between two accounts.** It needs a second account to write to.
- **Thumbnails.** Our apps don't make them, so a test has none to read.
- **Renaming and removing computers.** Only Proton's own app adds them, and tests change only what they made.
- **A screen reader**, by a person.
