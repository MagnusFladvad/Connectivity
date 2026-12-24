# Testing

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --check
```

The tests need no account and no network. They need Chromium or Chrome for the pages, found in `PATH` or named by `CONNECTIVITY_BROWSER`.

## What is tested, and how

| What | How |
| --- | --- |
| When an account waits, stops and resumes | Every rule in [account protection](apis/account-protection.md) with a made-up clock, in `account-guard` |
| Calls to Proton | Against `proton-fake`, which checks fields, types and headers as Proton's schema describes them, and knows nothing of our own types |
| Encryption | With real keys, made as Proton makes them. Damaged data must give errors, not crashes |
| The Accounts service | Over its real socket: several apps at once, restarts, lost connections, blocks, ended sessions |
| Pages | In a real browser, from the program itself to the fake Proton. Controls are found by role and name, as a screen reader finds them |
| Accessibility | On every page the tests open: names, headings, contrast, target size, and no sideways scrolling at 320 pixels. The colors are also checked in `app-ui` |
| The web page's lock | Without the key, with a wrong key, and from another site |
| MCP | The protocol in `app-mcp`, the tools in each app |

## What is not tested yet

- **The real Proton, with this code.** The Proton crates come from pdsync, which uses them against it, but their move here and the calls marked "Read" in [proton.md](apis/proton.md#calls-only-our-own-client-makes) have only met the fake.
- **The keyring** has no automatic test, because it needs a desktop session.
- **A screen reader**, by a person.

## Drive

Its engine, command line and MCP tools have met only the fake Proton. That shows that our own parts fit together, not that Proton accepts them. **Nothing in Drive counts as tested against Proton yet**, and these calls are new, not from pdsync:

- sharing, invitations, public links and saved links
- thumbnails
- renaming and removing computers

The window and the web page were opened only without an account. Tests on the real Proton test account replace the fake next.

## Rules for real accounts

[Rules 4, 19 and 20](rules.md) apply. Writes go to the Proton test account only. Never cause a block on purpose: that is what the fake is for.

## Try an app without an account

```bash
cargo run -p proton-testkit --bin fake-proton
```

It prints its address. In another terminal:

```bash
export CONNECTIVITY_TEST_PROTON=<that address> CONNECTIVITY_SECRETS=files
export CONNECTIVITY_ACCOUNTS_SOCKET=/tmp/try/accounts.sock XDG_DATA_HOME=/tmp/try
cargo run -p connectivity-accounts
```

Start a sign-in and paste the link after `approve` in the first terminal. `block` makes Proton ask for a human check on the next check of the account, and `end` ends every session.
