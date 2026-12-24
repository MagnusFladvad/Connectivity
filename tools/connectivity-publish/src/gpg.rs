//! Running `gpg` and other programs.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::Result;

/// `gpg` with a throwaway keyring, deleted when this is dropped.
pub struct Gpg {
    home: PathBuf,
}

impl Gpg {
    /// A new, empty keyring that only this user can read.
    pub fn new(name: &str) -> Result<Self> {
        let home = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        // Not recursive: a folder that is already there isn't ours to use.
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&home)
            .map_err(|e| format!("{}: {e}", home.display()))?;
        Ok(Self { home })
    }

    /// The keyring's folder, for programs that run `gpg` themselves.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Runs `gpg --batch` with `args`, feeding it `input`; returns its output.
    pub fn run<S: AsRef<OsStr>>(&self, args: &[S], input: &[u8]) -> Result<Vec<u8>> {
        run(
            Command::new("gpg")
                .arg("--batch")
                .args(args)
                .env("GNUPGHOME", &self.home),
            input,
        )
    }

    /// The fingerprint of the first private key in the keyring.
    pub fn fingerprint(&self) -> Result<String> {
        let keys = self.run(&["--with-colons", "--list-secret-keys"], &[])?;
        fingerprint(&String::from_utf8_lossy(&keys))
            .ok_or_else(|| "The signing key has no fingerprint.".to_owned())
    }
}

impl Drop for Gpg {
    fn drop(&mut self) {
        // The keyring's agent would otherwise outlive it. Failing here only
        // leaves files in CI's temporary folder.
        let _ = Command::new("gpgconf")
            .args(["--kill", "all"])
            .env("GNUPGHOME", &self.home)
            .status();
        let _ = fs::remove_dir_all(&self.home);
    }
}

/// The first fingerprint in `gpg --with-colons` output.
fn fingerprint(colons: &str) -> Option<String> {
    let line = colons.lines().find(|l| l.starts_with("fpr:"))?;
    line.split(':')
        .nth(9)
        .filter(|f| !f.is_empty())
        .map(str::to_owned)
}

/// Runs a program, feeding it `input`; returns its output, or why it failed.
pub fn run(command: &mut Command, input: &[u8]) -> Result<Vec<u8>> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    if let Some(mut stdin) = child.stdin.take()
        && !input.is_empty()
    {
        stdin
            .write_all(input)
            .map_err(|e| format!("{program}: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(format!("{program} failed ({}): {}", out.status, why.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fingerprint_is_the_first_fpr_line() {
        let colons = "sec:u:255:22:0123456789ABCDEF:1:::::::scESC:::+:::ed25519:::0:\n\
                      fpr:::::::::00112233445566778899AABBCCDDEEFF00112233:\n\
                      fpr:::::::::0000:\n";
        assert_eq!(
            fingerprint(colons).as_deref(),
            Some("00112233445566778899AABBCCDDEEFF00112233")
        );
        assert_eq!(fingerprint("sec:u\n"), None);
    }

    #[test]
    fn a_failing_program_says_why() {
        let error = run(
            Command::new("sh").args(["-c", "echo broken >&2; exit 3"]),
            &[],
        )
        .expect_err("it exits with 3");
        assert!(error.contains("broken") && error.contains('3'), "{error}");
    }
}
