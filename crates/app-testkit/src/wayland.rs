//! A Wayland desktop on a screen that nobody sees, for tests of the real window:
//! `sway` without a screen. Apps are for Wayland only.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use tokio::process::Command;

/// A shell function for [`on_wayland`]'s scripts: succeeds once a window with
/// this ID is there.
pub const SHOWN: &str = "shown() { swaymsg -t get_tree | grep -q \"\\\"app_id\\\": \\\"$1\\\"\"; }";

/// Runs the shell script `script` on such a desktop, with `program` as its
/// `$0` and these variables. `swaymsg` moves and presses the pointer there.
/// `None` without `sway`: then nothing is tested.
///
/// # Panics
///
/// If the desktop can't be started, or doesn't end in time.
pub async fn on_wayland(
    script: &str,
    program: &Path,
    variables: &[(&str, &OsStr)],
) -> Option<Result<(), String>> {
    let folder = tempfile::tempdir().expect("a folder");
    let file = |name: &str| folder.path().join(name);
    std::fs::write(file("script"), format!("{SHOWN}\n{script}\n")).expect("writes");
    // Not `exit 1` but the script's own end is told in a file.
    let config = format!(
        "xwayland disable\noutput * resolution 1280x800\n\
         exec sh -c 'sh \"{}\" \"{}\" >\"{}\" 2>&1; echo $? >\"{}\"; swaymsg exit'\n",
        file("script").display(),
        program.display(),
        file("said").display(),
        file("ended").display(),
    );
    std::fs::write(file("config"), config).expect("writes");
    let mut desktop = Command::new("sway");
    desktop
        .arg("-c")
        .arg(file("config"))
        .env("XDG_RUNTIME_DIR", folder.path())
        .env("WLR_BACKENDS", "headless")
        .env("WLR_LIBINPUT_NO_DEVICES", "1")
        .env("WLR_RENDERER", "pixman")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .kill_on_drop(true);
    for (name, value) in variables {
        desktop.env(name, value);
    }
    let run = tokio::time::timeout(Duration::from_secs(90), desktop.output()).await;
    let Ok(run) = run.expect("the desktop ends in time") else {
        eprintln!("NOT TESTED: the window, because there is no sway");
        return None;
    };
    let said = std::fs::read_to_string(file("said")).unwrap_or_default();
    match std::fs::read_to_string(file("ended")).as_deref() {
        Ok("0\n") => Some(Ok(())),
        _ => Some(Err(format!(
            "{said}{}",
            String::from_utf8_lossy(&run.stderr)
        ))),
    }
}
