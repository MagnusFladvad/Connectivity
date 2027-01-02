//! `connectivity-drive opened`: a file is there for as long as a program that
//! opened it runs, and not longer.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A program started while another test writes one holds that file open for
/// writing, and then it can't be run ("Text file busy"): one at a time.
static STARTING: Mutex<()> = Mutex::new(());

/// Opens "notes.txt" with `script` as the desktop's way to open files.
fn open(folder: &Path, script: &str) -> Child {
    let bin = folder.join("bin");
    std::fs::create_dir_all(&bin).expect("makes");
    let opener = bin.join("xdg-open");
    let starting = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    std::fs::write(&opener, format!("#!/bin/sh\n{script}")).expect("writes");
    std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o700)).expect("may run");
    let mut copy = tempfile::tempfile_in(folder).expect("a file");
    copy.write_all(b"some words").expect("writes");
    let path = std::env::var("PATH").expect("a path");
    let mut drive = Command::new(env!("CARGO_BIN_EXE_connectivity-drive"))
        .arg("opened")
        .arg(folder.join("open"))
        .arg("notes.txt")
        .env("PATH", format!("{}:{path}", bin.display()))
        .env("OUT", folder)
        .stdin(copy)
        .stdout(Stdio::piped())
        .spawn()
        .expect("starts");
    drop(starting);
    let mut said = String::new();
    let out = drive.stdout.take().expect("is piped");
    BufReader::new(out).read_line(&mut said).expect("reads");
    assert_eq!(said, "ready\n");
    drive
}

/// Waits for a file that a script makes, and returns what is in it.
fn wait(file: &Path) -> String {
    let started = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(file)
            && text.ends_with('\n')
        {
            return text;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{}",
            file.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_file_is_gone_soon_after_its_program_ended() {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path();
    // As most desktops do it: something passes the file to a program that goes
    // on by itself. That one reads the file once, and lets go of it.
    let mut drive = open(
        at,
        "sh -c 'read words < \"$1\"; echo x 2>/dev/null > \"$1\" || echo \"$words\" > \"$OUT/got\"
        echo \"$1\" > \"$OUT/place\"; while [ ! -e \"$OUT/close\" ]; do sleep .1; done' x \"$1\" &",
    );
    let place = wait(&at.join("place"));
    let place = Path::new(place.trim());
    assert_eq!(wait(&at.join("got")), "some words\n");
    assert_eq!(place.file_name().expect("a name"), "notes.txt");
    // Longer than a file stays at least.
    std::thread::sleep(Duration::from_secs(13));
    assert!(place.exists(), "it is still shown");
    std::fs::write(at.join("close"), "").expect("closes");
    let closed = Instant::now();
    assert!(drive.wait().expect("ends").success());
    assert!(closed.elapsed() < Duration::from_secs(5));
    let left = std::fs::read_dir(at.join("open")).expect("lists").count();
    assert_eq!(left, 0);
}

#[test]
fn it_tells_when_there_is_no_program_for_a_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut drive = open(folder.path(), "exit 3");
    assert_eq!(drive.wait().expect("ends").code(), Some(3));
}

#[test]
fn what_a_crash_left_is_cleaned_away() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut crashed = open(folder.path(), "sleep 5");
    crashed.kill().expect("stops");
    crashed.wait().expect("ends");
    let left = || {
        std::fs::read_dir(folder.path().join("open"))
            .expect("lists")
            .count()
    };
    assert_eq!(left(), 1);
    let mut drive = open(folder.path(), "exit 3");
    drive.wait().expect("ends");
    assert_eq!(left(), 0);
}
