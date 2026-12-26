//! Publishes to a real web server on this computer and lets pacman read the
//! result, as a user's computer does. Needs Arch's `repo-add`, `pacman` and
//! `gpg`, so it is ignored by default; CI runs it in an Arch container.

mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use common::{run, serve};

use tempfile::TempDir;

/// A throwaway private key.
fn new_key() -> String {
    let home = tempfile::tempdir().expect("a folder");
    let gpg = |args: &[&str]| {
        run(Command::new("gpg")
            .arg("--batch")
            .args(args)
            .env("GNUPGHOME", home.path()))
    };
    gpg(&[
        "--passphrase",
        "",
        "--quick-gen-key",
        "Test",
        "ed25519",
        "sign",
        "never",
    ]);
    let key = gpg(&["--armor", "--export-secret-keys"]);
    run(Command::new("gpgconf")
        .args(["--kill", "all"])
        .env("GNUPGHOME", home.path()));
    key
}

/// Makes the empty package `app` in `folder`.
fn make_package(folder: &Path, app: &str, version: usize) {
    let content = tempfile::tempdir().expect("a folder");
    let info = format!(
        "pkgname = {app}\npkgbase = connectivity\npkgver = {version}-1\n\
         pkgdesc = Test\nbuilddate = 1\nsize = 0\narch = x86_64\n"
    );
    fs::write(content.path().join(".PKGINFO"), info).expect("the package's description");
    let file = folder.join(format!("{app}-{version}-1-x86_64.pkg.tar.zst"));
    let from = content.path();
    run(Command::new("bsdtar")
        .args(["--zstd", "-cf"])
        .arg(file)
        .arg("-C")
        .arg(from)
        .arg(".PKGINFO"));
}

fn publish(args: &[&str], key: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_connectivity-publish"))
        .args(args)
        .env("SIGNING_KEY", key)
        .output()
        .expect("connectivity-publish starts")
}

/// Publishes version `version` of `apps`; returns the new site.
fn publish_version(address: &str, apps: &[&str], version: usize, key: &str) -> TempDir {
    let new = tempfile::tempdir().expect("a folder");
    for app in apps {
        make_package(new.path(), app, version);
    }
    fs::write(new.path().join("inputs"), format!("made of {version}\n")).expect("the inputs");
    let out = tempfile::tempdir().expect("a folder");
    let done = publish(&["site", address, path(new.path()), path(out.path())], key);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    out
}

fn path(path: &Path) -> &str {
    path.to_str().expect("text")
}

/// Replaces the site in `live` with the one in `out`.
fn deploy(out: &Path, live: &Path) {
    fs::remove_dir_all(live).expect("the old site goes");
    run(Command::new("cp").arg("-r").arg(out).arg(live));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Arch's pacman"]
#[expect(clippy::too_many_lines, reason = "one site, step by step")]
async fn pacman_installs_only_what_the_key_signed() {
    let folder = tempfile::tempdir().expect("a folder");
    let live = folder.path().join("site");
    fs::create_dir(&live).expect("an empty site");
    let address = serve(live.clone()).await;
    let key = new_key();

    // Six versions: the first one goes, as five are kept. The last one no
    // longer has `connectivity-old`.
    let mut out = None;
    for version in 1..=6 {
        let apps = ["connectivity", "connectivity-drive", "connectivity-old"];
        let apps = if version == 6 { &apps[..2] } else { &apps };
        let site = publish_version(&address, apps, version, &key);
        deploy(site.path(), &live);
        out = Some(site);
    }
    let out = out.expect("a site");
    let history = fs::read_to_string(live.join("x86_64/history")).expect("the history");
    assert_eq!(history.lines().count(), 15, "{history}");
    assert!(
        !live
            .join("x86_64/connectivity-drive-1-1-x86_64.pkg.tar.zst")
            .exists()
    );
    assert!(
        live.join("x86_64/connectivity-drive-2-1-x86_64.pkg.tar.zst.sig")
            .exists()
    );

    let checked = publish(&["check", &address, path(out.path())], "");
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );

    // pacman with folders of its own, trusting only the site's key.
    let root = tempfile::tempdir().expect("a folder");
    for dir in ["db", "cache", "gpg"] {
        fs::create_dir(root.path().join(dir)).expect("a folder");
    }
    let of = |name: &str| root.path().join(name).display().to_string();
    let config = format!(
        "[options]\nArchitecture = x86_64\nRootDir = {}\nDBPath = {}\nCacheDir = {}\nGPGDir = {}\n\
         DisableSandbox\n\
         [connectivity]\nSigLevel = Required DatabaseRequired\nServer = {address}/x86_64\n",
        of(""),
        of("db"),
        of("cache"),
        of("gpg"),
    );
    fs::write(root.path().join("pacman.conf"), config).expect("the settings");
    let pacman = |args: &[&str]| {
        Command::new("pacman")
            .args(["--noconfirm", "--config", &of("pacman.conf")])
            .args(args)
            .output()
            .expect("pacman starts")
    };
    let pacman_key = |args: &[&str]| {
        run(Command::new("pacman-key")
            .args(["--gpgdir", &of("gpg")])
            .args(args));
    };
    pacman_key(&["--init"]);
    assert!(
        !pacman(&["-Sy"]).status.success(),
        "the key isn't trusted yet"
    );

    let public = live.join("connectivity-packages.asc");
    let shown = run(Command::new("gpg")
        .args(["--show-keys", "--with-colons"])
        .arg(&public));
    let fingerprint = shown
        .lines()
        .find_map(|line| line.strip_prefix("fpr:::::::::"))
        .expect("a fingerprint")
        .trim_end_matches(':');
    pacman_key(&["--add", path(&public)]);
    pacman_key(&["--lsign-key", fingerprint]);
    let installed = pacman(&["-Sy", "connectivity", "connectivity-drive"]);
    assert!(
        installed.status.success(),
        "{}",
        String::from_utf8_lossy(&installed.stderr)
    );
    let versions = String::from_utf8(pacman(&["-Q"]).stdout).expect("text");
    assert_eq!(versions, "connectivity 6-1\nconnectivity-drive 6-1\n");

    // The dropped app can't be installed by name, but its file is still there.
    let listed = String::from_utf8(pacman(&["-Slq"]).stdout).expect("text");
    assert_eq!(listed, "connectivity\nconnectivity-drive\n");
    let old = "x86_64/connectivity-old-5-1-x86_64.pkg.tar.zst";
    assert!(live.join(old).exists());

    // Only Drive is new: the other package is not signed or replaced again.
    let new = tempfile::tempdir().expect("a folder");
    make_package(new.path(), "connectivity-drive", 7);
    let unchanged = "connectivity-6-1-x86_64.pkg.tar.zst";
    fs::write(new.path().join(unchanged), "built again").expect("the package");
    fs::write(new.path().join("inputs"), "made of 7\n").expect("the inputs");
    let out = tempfile::tempdir().expect("a folder");
    let done = publish(
        &["site", &address, path(new.path()), path(out.path())],
        &key,
    );
    assert!(done.status.success(), "{done:?}");
    for file in [unchanged.to_owned(), format!("{unchanged}.sig")] {
        let read = |site: &Path| fs::read(site.join("x86_64").join(&file)).expect("the file");
        assert_eq!(read(out.path()), read(&live), "{file}");
    }
    deploy(out.path(), &live);
    let updated = pacman(&["-Syu"]);
    assert!(updated.status.success(), "{updated:?}");
    let versions = String::from_utf8(pacman(&["-Q"]).stdout).expect("text");
    assert_eq!(versions, "connectivity 6-1\nconnectivity-drive 7-1\n");
    let inputs = fs::read_to_string(live.join("x86_64/inputs")).expect("the inputs");
    assert_eq!(inputs, "made of 7\n");

    // A package changed after it was signed is refused, by pacman and by us.
    let drive = "x86_64/connectivity-drive-7-1-x86_64.pkg.tar.zst";
    fs::write(live.join(drive), "changed").expect("the package");
    fs::remove_dir_all(of("cache")).expect("the cache goes");
    fs::create_dir(of("cache")).expect("a folder");
    assert!(!pacman(&["-S", "connectivity-drive"]).status.success());
    let checked = publish(&["check", &address, path(out.path())], "");
    assert!(
        !checked.status.success(),
        "a changed package passes the check"
    );
}
