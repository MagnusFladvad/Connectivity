# Packaging

Connectivity is installed with pacman, from its own signed repository on GitHub Pages. There is one package per app ([list](apps.md)). `connectivity`, the app that opens the others, brings them all. pacman updates them with the rest of the system. The two install commands are in the [README](../README.md#install).

## The packages

[`packaging/arch/PKGBUILD`](../packaging/arch/PKGBUILD) is the only recipe. It makes one package for each app. The apps that are built together share the compiled code they have in common.

- **`connectivity`** depends on every app that is ready, so users install one name, and an update brings them new apps. The apps depend on it too, because they sign in there. pacman installs and removes such a circle together.
- **`connectivity-accounts`** was the name of the app that is now `connectivity`, which replaces it. Its sign-ins are kept where they were.
- **Version:** the workspace's version, the number of commits and the commit it was built from, such as `0.1.0_alpha.r42.gabc1234`. An app keeps its version until it changes, so the apps can have different ones. The version itself is set only in `Cargo.toml`.
- **Contents of an app's package:** the program in `/usr/bin`, and its launcher, icons and license. The program writes those files itself (`<app> package-files <folder>`), so they always match it.
- **Nothing is started or enabled.** The background service starts when an app needs it.
- **After an update**, an app that was open keeps running the old version until it is closed and opened again. The background service is replaced as soon as an app starts.

To add an app, add its name to `_apps`, which also puts it in `connectivity`, and give it a `package_<name>` function (with `depends+=('connectivity')`). The install test finds it by itself. Add an app only once it works with its service, because everyone who has `connectivity` gets it.

To build the packages on your own computer:

```bash
cd packaging/arch
makepkg --syncdeps
sudo pacman -U connectivity-*.pkg.tar.zst
```

## The repository

A push to `main` that passes all checks and changes a package is published by [CI](../.github/workflows/ci.yml) to `https://magnusfladvad.github.io/Connectivity`:

| Path | What |
| --- | --- |
| `connectivity-packages.asc` | The public half of the signing key |
| `x86_64/` | The packages, the database, and their signatures |
| `x86_64/history` | The packages, oldest first. The last five versions of each are kept |
| `x86_64/inputs` | A hash of what each package was made from |
| `x86_64/index` | Every file in the folder, which the next publish copies |

[`connectivity-publish`](../tools/connectivity-publish/src/main.rs) builds the site and, once it is live, checks every signature. Pages is always replaced as a whole, so the tool first copies what is live. If it can't read the live site it stops, and what is published stays.

### Only what changed

CI builds and publishes only the packages that changed. The others stay as they are, so users don't download them again. [`connectivity-publish changed`](../tools/connectivity-publish/src/changes.rs) compares these inputs of each package with the published ones:

- the app's own code and that of the crates in this repository it uses, without their tests
- the versions and features of all other crates it uses
- the build settings in `Cargo.toml`, and the license
- its part of the recipe, and what the recipe says for all packages

So a change to one app updates that app, a change to a shared crate updates every app that uses it, and a change to the docs or tests updates none. The install tests always run with all packages, new and published.

The programs use Arch's own libraries, such as OpenSSL and WebKitGTK. If Arch replaces one with an incompatible version, the packages have to be built again: raise `pkgrel` in the recipe and push to `main`.

To go back to an older version, pick a file from `history`:

```bash
sudo pacman -U https://magnusfladvad.github.io/Connectivity/x86_64/<file>
```

## The signing key

One ed25519 key signs the packages and the database, and nothing else. pacman refuses anything not signed with it. The private half is only in the repository secret `PACKAGE_SIGNING_KEY` and in the owner's own backup. Without the secret, CI builds and tests the packages but publishes nothing.

CI refuses to publish with any key other than the one whose fingerprint is in the README.

If the key is lost or leaked, make a new one, replace the secret, and put the new fingerprint in the README. Every user then runs the README's first command again.

GitHub also needs *Settings ▸ Pages ▸ Source* set to *GitHub Actions*.

## What is tested

| Test | Where |
| --- | --- |
| pacman installs packages from a published site, refuses them before the key is trusted, and refuses a changed package. Old versions are dropped after five, and a package that didn't change isn't signed or replaced again | `tools/connectivity-publish/tests/publish.rs` |
| An app's code, a shared crate and the recipe each change the packages made from them. Docs and tests change none | `tools/connectivity-publish/tests/changed.rs` |
| The recipe builds every changed package, and `namcap` finds no errors in them | CI, *Build the packages* |
| The README's two commands run without questions on a clean Arch Linux and a clean CachyOS. `connectivity` brings every app. Each, itself included, opens its window and answers over MCP, and removing `connectivity` removes them all without leaving files | `packaging/test-install.sh`, run by CI before publishing, and again from the published repository after |
| Updating from the published packages to the new ones works with `pacman -Syu`. It leaves no old package or file, a service that still runs is replaced, and a made-up account is listed as before | `packaging/test-install.sh`, run by CI before publishing |

Not covered, because containers have no desktop: the launcher and icons in Plasma, KWallet, and signing in through the browser.
