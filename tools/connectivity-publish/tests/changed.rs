//! Finds which packages of a small repository have to be built, against a
//! site served on this computer.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::{run, serve};

/// Writes a file of the repository, with its folders.
fn put(root: &Path, file: &str, text: &str) {
    let file = root.join(file);
    fs::create_dir_all(file.parent().expect("a folder")).expect("the folder");
    fs::write(file, text).expect("the file");
}

/// Commits everything.
fn commit(root: &Path) {
    let git = |args: &[&str]| {
        run(Command::new("git")
            .current_dir(root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args))
    };
    git(&["add", "--all"]);
    git(&["commit", "--quiet", "--message", "Test"]);
}

/// Two apps, one of which uses the library.
fn make_repository(root: &Path) {
    put(
        root,
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"apps/*\", \"lib\"]\n",
    );
    for (folder, dependencies) in [
        ("lib", ""),
        ("apps/one", ""),
        ("apps/two", "lib = { path = \"../../lib\" }\n"),
    ] {
        let name = folder.trim_start_matches("apps/");
        put(
            root,
            &format!("{folder}/Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nedition = \"2024\"\n\
                 [dependencies]\n{dependencies}"
            ),
        );
        put(root, &format!("{folder}/src/lib.rs"), "");
        put(root, &format!("{folder}/tests/it.rs"), "");
    }
    put(root, "LICENSE", "Free");
    put(root, "README.md", "Hello");
    put(
        root,
        "packaging/arch/PKGBUILD",
        "_apps=(two)\npkgname=(one \"${_apps[@]}\")\npkgrel=1\narch=(x86_64)\nurl=x\n\
         license=(x)\ndepends=(glibc)\nmakedepends=(cargo)\noptions=()\nsource=()\n\
         build() { true; }\npackage_one() { depends+=(\"${_apps[@]}\"); }\n\
         package_two() { true; }\n",
    );
    run(Command::new("git").current_dir(root).args(["init", "-q"]));
    run(Command::new("cargo")
        .current_dir(root)
        .args(["generate-lockfile", "--offline"]));
    commit(root);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_a_package_is_made_from_changes_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let live = folder.path().join("live");
    let root = folder.path().join("repository");
    fs::create_dir_all(live.join("x86_64")).expect("the site");
    make_repository(&root);
    let address = serve(live.clone()).await;

    // Returns the changed packages, and the files that are ready.
    let look = || {
        let new = tempfile::tempdir().expect("a folder");
        let changed = run(Command::new(env!("CARGO_BIN_EXE_connectivity-publish"))
            .args(["changed", &address])
            .args([&root, new.path()]));
        let mut ready: Vec<String> = fs::read_dir(new.path())
            .expect("the folder")
            .map(|file| {
                file.expect("a file")
                    .file_name()
                    .into_string()
                    .expect("text")
            })
            .collect();
        ready.sort();
        let inputs = fs::read_to_string(new.path().join("inputs")).expect("the inputs");
        (changed.trim().to_owned(), ready.join(" "), inputs)
    };
    let one = "one-1-1-x86_64.pkg.tar.zst";
    let two = "two-1-1-x86_64.pkg.tar.zst";

    let (changed, ready, inputs) = look();
    assert_eq!((&*changed, &*ready), ("one two", "inputs"), "an empty site");

    put(&live, "x86_64/inputs", &inputs);
    put(
        &live,
        "x86_64/history",
        &format!("one-0-1-x86_64.pkg.tar.zst\n{one}\n{two}\n"),
    );
    put(&live, &format!("x86_64/{one}"), "one");
    put(&live, &format!("x86_64/{two}"), "two");
    let all = format!("inputs {one} {two}");
    assert_eq!(look().0, "", "nothing changed");
    assert_eq!(look().1, all);

    put(&root, "README.md", "Changed");
    put(&root, "lib/tests/it.rs", "// Changed");
    commit(&root);
    assert_eq!(look().0, "", "only texts and tests changed");

    put(&root, "apps/one/src/lib.rs", "// Changed");
    commit(&root);
    let (changed, ready, inputs) = look();
    assert_eq!(changed, "one");
    assert_eq!(ready, format!("inputs {two}"));

    put(&live, "x86_64/inputs", &inputs);
    put(&root, "lib/src/lib.rs", "// Changed");
    commit(&root);
    assert_eq!(look().0, "two", "the one that uses the library");

    put(&live, "x86_64/inputs", &look().2);
    let recipe = fs::read_to_string(root.join("packaging/arch/PKGBUILD")).expect("the recipe");
    let own = recipe.replace("package_two() { true; }", "package_two() { false; }");
    put(&root, "packaging/arch/PKGBUILD", &own);
    assert_eq!(look().0, "two", "its own part of the recipe");
    let shared = recipe.replace("pkgrel=1", "pkgrel=2");
    put(&root, "packaging/arch/PKGBUILD", &shared);
    assert_eq!(look().0, "one two", "what the recipe says for all");
}
