//! Which packages have to be built: those whose inputs aren't the ones they
//! were last published with.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::gpg::run;
use crate::live::Live;
use crate::site::{FOLDER, lines, newest, write};

/// The file on the site, and next to new packages, with each package's
/// [`inputs`]: `<package> <hash>` per line.
pub const INPUTS: &str = "inputs";

/// The recipe's folder in the repository.
const RECIPE: &str = "packaging/arch";

/// Prints the recipe's package names.
const LIST: &str = r#"source ./PKGBUILD; printf '%s\n' "${pkgname[@]}""#;

/// Prints what the recipe says about the package `$1`: what all packages
/// share, the functions other than the other packages' own, and the list of
/// apps if its function uses that.
const DESCRIBE: &str = r#"
source ./PKGBUILD
own="package_$1"
declare -f "$own" >/dev/null
declare -p pkgrel arch url license depends makedepends options source
while read -r name; do
  [[ $name == package_* && $name != "$own" ]] || declare -f "$name"
done < <(compgen -A function | sort)
if [[ $(declare -f "$own") == *_apps* ]]; then declare -p _apps; fi
"#;

/// Compares the repository at `root`, as committed, with the `live` site.
/// Puts the published file of every unchanged package in `new`, and the
/// inputs of all of them, so that only the changed ones, which it returns,
/// have to be built and added.
pub async fn find(live: &Live, root: &Path, new: &Path) -> Result<Vec<String>> {
    let published = live
        .get(&format!("{FOLDER}/{INPUTS}"))
        .await?
        .unwrap_or_default();
    let published = parse(&String::from_utf8_lossy(&published));
    let history = live
        .get(&format!("{FOLDER}/history"))
        .await?
        .unwrap_or_default();
    let history = String::from_utf8_lossy(&history).into_owned();

    let recipe = root.join(RECIPE);
    let names = bash(&recipe, LIST, "")?;
    let mut inputs_now = Vec::new();
    let mut changed = Vec::new();
    for package in names.lines() {
        let hash = inputs(root, package)?;
        inputs_now.push(format!("{package} {hash}"));
        match newest(&history, package) {
            Some(file) if published.get(package) == Some(&hash) => {
                let data = live.need(&format!("{FOLDER}/{file}")).await?;
                write(&new.join(file), &data)?;
            }
            _ => changed.push(package.to_owned()),
        }
    }
    write(&new.join(INPUTS), lines(inputs_now).as_bytes())?;
    Ok(changed)
}

/// The hash of everything `package` is made from: its crates in this
/// repository without their tests, the versions and features of all others,
/// the build settings, and its part of the recipe.
fn inputs(root: &Path, package: &str) -> Result<String> {
    let tree = run(
        Command::new("cargo").current_dir(root).args([
            "tree",
            "--locked",
            "--package",
            package,
            "--edges",
            "normal,build",
            "--target",
            "x86_64-unknown-linux-gnu",
            "--prefix",
            "none",
            "--format",
            "{p} {f}",
        ]),
        &[],
    )?;
    let root_path = fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let (crates, folders) = crates(&String::from_utf8_lossy(&tree), &root_path);

    let mut all = lines(crates);
    let files = run(
        Command::new("git")
            .current_dir(root)
            // The settings that Cargo and rustup would read, and the license
            // that every package has.
            .args(["ls-tree", "-r", "HEAD", "--", "LICENSE", ".cargo"])
            .args(["rust-toolchain", "rust-toolchain.toml"])
            .args(&folders),
        &[],
    )?;
    let is_test = |line: &&str| {
        let mut tests = folders.iter().map(|folder| format!("\t{folder}/tests/"));
        tests.any(|folder| line.contains(&folder))
    };
    let files = String::from_utf8_lossy(&files);
    all += &lines(files.lines().filter(|line| !is_test(line)));
    let manifest = run(
        Command::new("git")
            .current_dir(root)
            .args(["show", "HEAD:Cargo.toml"]),
        &[],
    )?;
    all += &build_settings(&String::from_utf8_lossy(&manifest));
    all += &bash(&root.join(RECIPE), DESCRIBE, package)?;

    let hash = run(
        Command::new("git").args(["hash-object", "--stdin"]),
        all.as_bytes(),
    )?;
    Ok(String::from_utf8_lossy(&hash).trim().to_owned())
}

/// The crates in `cargo tree`'s output, with paths that don't depend on where
/// the repository is, and the folders of those in the repository.
fn crates(tree: &str, root: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
    let root = format!("({}/", root.display());
    let mut folders = BTreeSet::new();
    let crates = tree
        .lines()
        // Cargo marks a crate that it has already shown.
        .map(|line| line.trim_end_matches("(*)").trim_end())
        .filter(|line| !line.is_empty())
        .map(|line| {
            if let Some((_, rest)) = line.split_once(&root)
                && let Some((folder, _)) = rest.split_once(')')
            {
                folders.insert(folder.to_owned());
            }
            line.replace(&root, "(")
        })
        .collect();
    (crates, folders)
}

/// The workspace's manifest without what doesn't change a build by itself:
/// `cargo tree` says which dependencies are used, and lints only warn.
fn build_settings(manifest: &str) -> String {
    let mut is_kept = true;
    lines(manifest.lines().filter(|line| {
        if line.starts_with('[') {
            is_kept = !line.starts_with("[workspace.dependencies")
                && !line.starts_with("[workspace.lints");
        }
        is_kept && !line.trim().is_empty() && !line.starts_with('#')
    }))
}

/// The lines of an [`INPUTS`] file.
fn parse(inputs: &str) -> BTreeMap<String, String> {
    inputs
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(package, hash)| (package.to_owned(), hash.to_owned()))
        .collect()
}

/// Runs `script` in the recipe's `folder`, for `package`.
fn bash(folder: &Path, script: &str, package: &str) -> Result<String> {
    let out = run(
        Command::new("bash")
            .current_dir(folder)
            // It would leave packages out of the recipe.
            .env_remove("ONLY_PACKAGES")
            .args(["-euc", script, "bash", package]),
        &[],
    )?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crates_are_listed_once_without_where_the_repository_is() {
        let tree = "app v1 (/r/apps/app) \n\
                    lib v1 (/r/crates/lib) extra\n\
                    serde v1.0.1 default,std\n\
                    lib v1 (/r/crates/lib) extra (*)\n";
        let (crates, folders) = crates(tree, Path::new("/r"));
        assert_eq!(
            Vec::from_iter(crates),
            [
                "app v1 (apps/app)",
                "lib v1 (crates/lib) extra",
                "serde v1.0.1 default,std"
            ]
        );
        assert_eq!(Vec::from_iter(folders), ["apps/app", "crates/lib"]);
    }

    #[test]
    fn a_dependency_of_another_app_changes_no_build_settings() {
        let before = "[workspace.package]\nversion = \"1\"\n\n[workspace.dependencies]\na = \"1\"\n\n\
                      [profile.release]\nlto = \"thin\"\n";
        let dependency = before.replace("a = \"1\"", "a = \"1\"\nb = \"1\"");
        let profile = before.replace("thin", "fat");
        assert_eq!(build_settings(before), build_settings(&dependency));
        assert_ne!(build_settings(before), build_settings(&profile));
    }
}
