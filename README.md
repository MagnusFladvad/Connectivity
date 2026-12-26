# Connectivity

Free and open-source apps that connect your devices and services. Sign in once in the Accounts app; the other apps get their access from it. The [full list of apps](docs/apps.md) shows what is planned. Accounts and Drive come first.

Connectivity is independent. It is not made, endorsed or supported by the services it connects to.

## Install

For CachyOS and other Arch-based systems (x86_64). Paste each command into a terminal. They work in bash, zsh and fish, and ask nothing but your `sudo` password.

**1. Add the repository.** This is needed once.

```bash
sudo sh -c 'set -e; key=$(mktemp); curl -fsSL https://magnusfladvad.github.io/Connectivity/connectivity-packages.asc -o "$key"; pacman-key --add "$key"; pacman-key --lsign-key 461FD82090A9617ED272ED7C43BB6E4D0F5003AE; rm "$key"; grep -q "^\[connectivity\]" /etc/pacman.conf || printf "\n[connectivity]\nSigLevel = Required DatabaseRequired\nServer = https://magnusfladvad.github.io/Connectivity/x86_64\n" >> /etc/pacman.conf'
```

**2. Install the apps.** One package contains them all, and new apps arrive with updates.

```bash
sudo pacman -Syu --needed --noconfirm connectivity
```

Then open **Connectivity Accounts** from the application launcher and sign in. **Connectivity Drive** then shows your files.

The apps update with the rest of the system (`sudo pacman -Syu`). To remove them, run `sudo pacman -Rs connectivity`. To have only some of them, install those [by name](docs/apps.md) instead.

How the packages are built, signed and tested is in [docs/packaging.md](docs/packaging.md).

## License

[GPL-3.0-only](LICENSE)
