//! Building the site, and checking it once it is live.
//!
//! The site has the public key and one folder, [`FOLDER`], with the packages,
//! their signatures, pacman's database, and three lists of our own: `history`
//! (the packages, oldest first), `inputs` (what the newest ones were made from,
//! see [`crate::changes`]) and `index` (every file in the folder, which
//! is how the next run knows what to copy, as Pages lists no folders).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::Result;
use crate::changes::INPUTS;
use crate::gpg::{Gpg, run};
use crate::live::Live;

/// The repository's name in `pacman.conf`, and its database's.
const REPOSITORY: &str = "connectivity";
/// The repository's folder on the site. Only this architecture is built.
pub const FOLDER: &str = "x86_64";
/// The public half of the signing key, on the site.
const PUBLIC_KEY: &str = "connectivity-packages.asc";
/// What every package's file name ends in.
const PACKAGE_END: &str = ".pkg.tar.zst";
/// How many versions of each package are kept, so users can go back.
const KEEP: usize = 5;
/// How many times `check` looks for the new packages before it gives up.
const LOOKS: usize = 10;

/// Builds the whole site in `out`: the packages of the `live` site and the
/// ones in `new` that aren't there yet, all signed with `key`.
pub async fn build(live: &Live, new: &Path, out: &Path, key: &str) -> Result<()> {
    if key.trim().is_empty() {
        return Err("No signing key (SIGNING_KEY): nothing is published.".to_owned());
    }
    let packages = packages_in(new)?;
    let inputs = read(&new.join(INPUTS))?;
    let gpg = Gpg::new("connectivity-publish-sign")?;
    gpg.run(&["--import"], key.as_bytes())?;
    let signer = gpg.fingerprint()?;

    let folder = out.join(FOLDER);
    fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    write(
        &out.join(PUBLIC_KEY),
        &gpg.run(&["--armor", "--export", &signer], &[])?,
    )?;
    copy_live(live, &folder).await?;
    add(&gpg, &signer, &folder, &packages)?;
    write(&folder.join(INPUTS), inputs.as_bytes())?;
    let index = names_in(&folder)?
        .into_iter()
        .filter(|name| name != "index");
    write(&folder.join("index"), lines(index).as_bytes())
}

/// Checks that the live site has what is in `out`, signed with the key the
/// site itself gives out, waiting `retry_after` between looks for it to arrive.
pub async fn check(live: &Live, out: &Path, retry_after: Duration) -> Result<()> {
    let index = read(&out.join(FOLDER).join("index"))?;
    let mut looks = 1;
    while live.get(&format!("{FOLDER}/index")).await?.as_deref() != Some(index.as_bytes()) {
        if looks == LOOKS {
            return Err("The live site never got the new packages.".to_owned());
        }
        looks += 1;
        tokio::time::sleep(retry_after).await;
    }

    let gpg = Gpg::new("connectivity-publish-check")?;
    let key = live.need(PUBLIC_KEY).await?;
    if key != fs::read(out.join(PUBLIC_KEY)).map_err(|e| format!("{PUBLIC_KEY}: {e}"))? {
        return Err("The live site has another public key.".to_owned());
    }
    gpg.run(&["--import"], &key)?;
    for (signature, signed) in index
        .lines()
        .filter_map(|n| Some((n, n.strip_suffix(".sig")?)))
    {
        let mut files = Vec::new();
        for name in [signature, signed] {
            let file = gpg.home().join(name);
            write(&file, &live.need(&format!("{FOLDER}/{name}")).await?)?;
            files.push(file);
        }
        gpg.run(&[Path::new("--verify"), &files[0], &files[1]], &[])
            .map_err(|e| format!("{signed}: {e}"))?;
    }
    println!(
        "Published and signed:\n{}",
        read(&out.join(FOLDER).join("history"))?.trim_end()
    );
    Ok(())
}

/// Copies the live site's packages into `folder`. Only a missing index means
/// the site is empty; any other failure stops, so nothing published is lost.
async fn copy_live(live: &Live, folder: &Path) -> Result<()> {
    let Some(index) = live.get(&format!("{FOLDER}/index")).await? else {
        println!("The live site is empty.");
        return Ok(());
    };
    for name in String::from_utf8_lossy(&index).lines() {
        if name.is_empty() || name.contains('/') || name.starts_with('.') {
            return Err(format!(
                "The live index names {name:?}, which is no file of its folder."
            ));
        }
        write(
            &folder.join(name),
            &live.need(&format!("{FOLDER}/{name}")).await?,
        )?;
    }
    Ok(())
}

/// Adds the packages `new` to `folder`: signs those that aren't published
/// yet, drops versions past [`KEEP`], and makes a new signed database of `new`. A package that is no
/// longer built is then gone from pacman, though its last versions stay.
fn add(gpg: &Gpg, signer: &str, folder: &Path, new: &[PathBuf]) -> Result<()> {
    let history_file = folder.join("history");
    let mut history: Vec<String> = if history_file.exists() {
        read(&history_file)?.lines().map(str::to_owned).collect()
    } else {
        Vec::new()
    };
    let mut current = Vec::new();
    for package in new {
        let name = file_name(package)?;
        let copy = folder.join(name);
        // A published file never changes: pacman may have it already.
        if !history.iter().any(|published| published == name) {
            fs::copy(package, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
            let sign = ["--yes", "--detach-sign", "--local-user", signer].map(Path::new);
            gpg.run(&[&sign[..], &[&copy]].concat(), &[])?;
            history.push(name.to_owned());
        }
        current.push(copy);
    }
    let history = kept(&history);
    write(&history_file, lines(&history).as_bytes())?;

    for name in names_in(folder)? {
        let package = name.trim_end_matches(".sig");
        let dropped = package.ends_with(PACKAGE_END) && !history.iter().any(|h| h == package);
        let database = [".db", ".files"].iter().any(|end| name.contains(end));
        if dropped || database && name.starts_with(REPOSITORY) && !package.ends_with(PACKAGE_END) {
            fs::remove_file(folder.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        }
    }

    run(
        Command::new("repo-add")
            .args(["--sign", "--key", signer])
            .arg(folder.join(format!("{REPOSITORY}.db.tar.gz")))
            .args(&current)
            .env("GNUPGHOME", gpg.home()),
        &[],
    )?;
    // repo-add makes links, but Pages serves only files.
    for name in names_in(folder)? {
        let link = folder.join(&name);
        if link.is_symlink() {
            let data = fs::read(&link).map_err(|e| format!("{name}: {e}"))?;
            fs::remove_file(&link).map_err(|e| format!("{name}: {e}"))?;
            write(&link, &data)?;
        }
    }
    Ok(())
}

/// The package files in `folder`, by name.
fn packages_in(folder: &Path) -> Result<Vec<PathBuf>> {
    let found: Vec<PathBuf> = names_in(folder)?
        .into_iter()
        .filter(|name| name.ends_with(PACKAGE_END))
        .map(|name| folder.join(name))
        .collect();
    if found.is_empty() {
        return Err(format!("{} has no packages.", folder.display()));
    }
    Ok(found)
}

/// A package's name from its file name: `<name>-<version>-<release>-<arch>…`,
/// where only the name can have dashes.
fn package_name(file: &str) -> &str {
    file.rsplitn(4, '-').nth(3).unwrap_or(file)
}

/// The last [`KEEP`] versions of each package, in the same order.
fn kept(history: &[String]) -> Vec<String> {
    let mut left: HashMap<&str, usize> = HashMap::new();
    let mut kept: Vec<String> = history
        .iter()
        .rev()
        .filter(|file| {
            let seen = left.entry(package_name(file)).or_default();
            *seen += 1;
            *seen <= KEEP
        })
        .cloned()
        .collect();
    kept.reverse();
    kept
}

/// The newest file of `package` in `history`, the text of the site's list.
pub fn newest<'a>(history: &'a str, package: &str) -> Option<&'a str> {
    history
        .lines()
        .rev()
        .find(|file| package_name(file) == package)
}

/// The names of the files in `folder`, sorted.
fn names_in(folder: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", folder.display()))?;
        names.push(file_name(&entry.path())?.to_owned());
    }
    names.sort();
    Ok(names)
}

/// A path's last part, as text.
fn file_name(file: &Path) -> Result<&str> {
    file.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} has no readable name.", file.display()))
}

/// One name per line.
pub fn lines(names: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    names
        .into_iter()
        .fold(String::new(), |text, name| text + name.as_ref() + "\n")
}

fn read(file: &Path) -> Result<String> {
    fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

pub fn write(file: &Path, data: &[u8]) -> Result<()> {
    fs::write(file, data).map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(app: &str, version: usize) -> String {
        format!("connectivity-{app}-0.1.0_alpha.r{version}.gabc1234-1-x86_64.pkg.tar.zst")
    }

    #[test]
    fn a_package_name_can_have_dashes() {
        assert_eq!(package_name(&package("drive", 7)), "connectivity-drive");
    }

    #[test]
    fn each_package_keeps_its_own_newest_versions() {
        let mut history: Vec<String> = (1..=7).map(|v| package("accounts", v)).collect();
        history.push(package("drive", 1));
        let kept = kept(&history);
        assert_eq!(kept.len(), KEEP + 1);
        assert_eq!(kept[0], package("accounts", 3));
        assert_eq!(kept[KEEP], package("drive", 1));
        assert_eq!(
            newest(&lines(&kept), "connectivity-accounts"),
            Some(package("accounts", 7).as_str())
        );
    }

    #[test]
    fn a_folder_without_packages_is_refused() {
        let folder = tempfile::tempdir().expect("a folder");
        fs::write(folder.path().join("notes.txt"), "x").expect("a file");
        assert!(packages_in(folder.path()).is_err());
    }

    #[tokio::test]
    async fn nothing_is_built_without_a_key() {
        let folder = tempfile::tempdir().expect("a folder");
        let live = Live::new("http://127.0.0.1:1");
        let error = build(&live, folder.path(), folder.path(), " \n")
            .await
            .expect_err("no key");
        assert!(error.contains("SIGNING_KEY"), "{error}");
    }
}
