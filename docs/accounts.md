# Accounts

`connectivity-accounts` is the one place to sign in. So far it has Proton, and Drive as the first app that uses it. The pages follow the [sketches](sketches/README.md).

## What it does

- **Sign in** on Proton's own page in your browser. Connectivity gets a session of its own and never sees your password. [How that works](apis/proton.md#signing-in-through-the-browser).
- **Several accounts**, each with a name and an order of your choice.
- **Choose** which apps may use an account, which account an app uses for new things, and which accounts are in combined views.
- **Protect** an account: when Proton blocks a call or something looks wrong, every app stops using that account and you are told why. Only you can resume it. [The rules](apis/account-protection.md).
- **Sign out**, which also ends the session at Proton. If Proton can't be reached, the account is still forgotten here, and you are told to end the session on Proton's page.

Password, recovery, plan and other settings of the Proton account itself stay on Proton's page, which Accounts opens for you.

Not built yet: other services, the browser's existing login, and showing Proton's own settings inside Accounts.

## Four ways to use it

| Way | How |
| --- | --- |
| Window | Open Connectivity Accounts from the application launcher |
| Terminal | `connectivity-accounts --help` lists the commands |
| Browser | `connectivity-accounts web` prints a link |
| AI assistant (MCP) | Let the assistant run `connectivity-accounts mcp` |

### In a browser, or on your own server

The link holds a secret key. Whoever has it can use your accounts, so keep it private. The key is made the first time and stays the same. Delete the file `web-key` in the data folder and start again to get a new one.

It listens on your own computer only, unless you give another address. To reach it from another device, put a web server that adds HTTPS in front and name its address:

```bash
connectivity-accounts web --public https://accounts.example.org
```

### With an AI assistant

The assistant can see the accounts and their history, rename them, choose which apps use them, and pause them. It can't sign in, resume a paused account or sign out: only you can. Tokens and keys are never given to it.

## Where things are kept

| What | Where |
| --- | --- |
| Tokens and the password that opens your Proton keys | The desktop's keyring, such as KWallet |
| Names, choices, pauses and history | `~/.local/share/connectivity/accounts/accounts.json`, readable only by you |

Without a keyring, as on most servers, set `CONNECTIVITY_SECRETS=files`. The secrets are then files in the same folder. Only your user can read them, but they are not encrypted.

## Settings for special cases

| Variable | Meaning |
| --- | --- |
| `CONNECTIVITY_SECRETS=files` | Keep secrets in files instead of the keyring |
| `CONNECTIVITY_ACCOUNTS_SOCKET` | Another socket for the background service, for a second, separate set of accounts. Give that set its own `XDG_DATA_HOME` too |
| `CONNECTIVITY_LOG` | What is written to the log, such as `debug`. Our own lines never hold tokens, addresses or file names |
| `CONNECTIVITY_TEST_PROTON` | A [fake Proton](testing.md#try-an-app-without-an-account) on this computer instead of the real one |
