# Connectivity

`connectivity` opens the other apps, and is the one place to sign in. It works the same for every service. So far there is one, Proton, for Mail, Calendar and Drive. The pages follow the [sketches](sketches/README.md#connectivity).

The side menu is as wide as its names need. Drag its edge to change that, or use the arrow keys on it. A double-click makes it narrow, or lets it fit its names again.

## What it does

- **Open** your apps. Those that are ready come with the package, and new ones with its updates. The start page shows no mail, events or files.
- **Sign in once**, [for every app](#signing-in).
- **Several accounts**, each with a name and an order of your choice. When you make something new, the app's pop-up asks which account it goes to.
- **Choose** which apps may use an account, and which accounts are shown together.
- **Protect** an account: when the service blocks a call or something looks wrong, every app stops using that account and you are told why. Only you can resume it. [The rules](apis/account-protection.md).
- **Sign out**, which also ends the sessions at the service. If that can't be reached, the account is still forgotten here, and you are told to end the session on the service's page.

Password, recovery, plan and other settings of the account itself stay on the service's page, which Connectivity opens for you.

Not built yet: other services, the browser's existing login, and showing a service's own settings here.

## Signing in

Choose **Add account**, pick the service, and type the address and the password. That one sign-in is for every app. Accounts are shown with their service, such as "jo@example.org (Proton)", because one address can be at several.

### Proton

- **Your password** is not saved, and is forgotten when the sign-in ends. Proton gets a proof of it, not the password.
- **Proton may ask for more:** to show on its page that you are a person, for the code from your authenticator app, or for a second password. Connectivity opens that page or asks you.
- **Each password and code is sent once.** Only you can try again.
- **The session** may do nearly everything in the account, its settings too, because Proton lets apps into Mail and Calendar only that way ([tested](apis/proton.md#sign-in-with-the-password)). Drive doesn't get that session. The first time it opens, Connectivity makes one for it that may only use Drive.

#### On the Proton page

A security key works only on Proton's own page. **Use the Proton page** opens it in your browser, and only that page sees your password. Proton lets this sign-in into Drive only.

An account that is signed in there can be signed in with the password later. Its page then says which apps need it. When Proton ends one of an account's two sessions, only its apps stop. A block still stops the whole account.

## Four ways to use it

| Way | How |
| --- | --- |
| Window | Open Connectivity from the application launcher |
| Terminal | `connectivity --help` lists the commands |
| Browser | `connectivity web` prints a link |
| AI assistant (MCP) | Let the assistant run `connectivity mcp` |

### In a browser, or on your own server

The link holds a secret key. Whoever has it can use your accounts, so keep it private. The key is made the first time and stays the same. Delete the file `web-key` in the data folder and start again to get a new one.

It listens on your own computer only, unless you give another address. To reach it from another device, put a web server that adds HTTPS in front and name its address:

```bash
connectivity web --public https://accounts.example.org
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
