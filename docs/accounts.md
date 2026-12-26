# Accounts

`connectivity-accounts` is the one place to sign in. So far it has Proton, for Drive, Mail and Calendar. The pages follow the [sketches](sketches/README.md).

## What it does

- **Sign in**, in [one or two ways](#two-ways-to-sign-in).
- **Several accounts**, each with a name and an order of your choice.
- **Choose** which apps may use an account, which account an app uses for new things, and which accounts are in combined views.
- **Protect** an account: when Proton blocks a call or something looks wrong, every app stops using that account and you are told why. Only you can resume it. [The rules](apis/account-protection.md).
- **Sign out**, which also ends the session at Proton. If Proton can't be reached, the account is still forgotten here, and you are told to end the session on Proton's page.

Password, recovery, plan and other settings of the Proton account itself stay on Proton's page, which Accounts opens for you.

Not built yet: other services, the browser's existing login, and showing Proton's own settings inside Accounts.

## Two ways to sign in

Proton lets an app into Mail and Calendar only after a sign-in with the password ([tested](apis/proton.md#sign-in-with-the-password)). An account can have one of these sign-ins, or both:

| | On the Proton page | With your password |
| --- | --- | --- |
| For | Drive | Mail and Calendar |
| Where you type the password | On Proton's page in your browser | In Accounts |
| Who sees it | Only Proton's page | Accounts, which sends Proton a proof of it, not the password. It is not saved, and is forgotten when the sign-in ends |
| What the session may do | Drive, and what every app needs | Nearly everything in the account, its settings too |
| In the terminal | `connectivity-accounts sign-in` | `connectivity-accounts sign-in --password` |

With the password, Proton may first ask you to show on its page that you are a person. Accounts opens that page and waits. It also asks for the code from your authenticator app, or for a second password, if the account has one. A security key works only on the Proton page, so an account with no other second step can't be used in Mail and Calendar yet.

Accounts sends each password and code to Proton once. Only you can try again.

When Proton ends one of the two sessions, only its apps stop, and the account's page says which sign-in is missing. A block still stops the whole account.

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
| The tokens of each session, and the key password that opens your Proton keys. It is worked out from your password, which is not kept | The desktop's keyring, such as KWallet |
| Names, choices, pauses and history | `~/.local/share/connectivity/accounts/accounts.json`, readable only by you |

Without a keyring, as on most servers, set `CONNECTIVITY_SECRETS=files`. The secrets are then files in the same folder. Only your user can read them, but they are not encrypted. The session from a sign-in with the password can do nearly everything in the account, so think twice before you keep it that way.

## Settings for special cases

| Variable | Meaning |
| --- | --- |
| `CONNECTIVITY_SECRETS=files` | Keep secrets in files instead of the keyring |
| `CONNECTIVITY_ACCOUNTS_SOCKET` | Another socket for the background service, for a second, separate set of accounts. Give that set its own `XDG_DATA_HOME` too |
| `CONNECTIVITY_LOG` | What is written to the log, such as `debug`. Our own lines never hold tokens, addresses or file names |
