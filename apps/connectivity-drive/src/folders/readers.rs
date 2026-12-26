//! Programs that save on disk what they read: search indexers and makers of
//! previews. They get no content.

const INDEXERS: &[&str] = &["baloo_file", "tracker-", "localsearch"];

/// Whether the program saves copies of what it reads.
pub(super) fn saves_copies(pid: u32) -> bool {
    let command = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    is_one(&command)
}

/// Whether it is one, by a `/proc/<pid>/cmdline`. Of its arguments only the
/// first counts, and only as the part KDE's workers load: `picture-thumbnail.png`
/// opened in an editor is no maker of previews.
fn is_one(command: &[u8]) -> bool {
    let mut words = command
        .split(|&byte| byte == 0)
        .map(|word| String::from_utf8_lossy(word).to_lowercase());
    let program = words.next().unwrap_or_default();
    let program = program.rsplit('/').next().unwrap_or_default();
    let part = words.next().unwrap_or_default();
    INDEXERS.iter().any(|name| program.starts_with(name))
        || program.contains("thumbnail")
        || program.contains("tumbler")
        || (program.starts_with("kio") && part.ends_with("/thumbnail.so"))
}

#[cfg(test)]
mod tests {
    use super::is_one;

    #[test]
    fn indexers_and_makers_of_previews_are_known_by_their_program() {
        for command in [
            "/usr/lib/kf6/baloo_file_extractor\0",
            "/usr/lib/tracker-extract-3\0",
            "/usr/bin/ffmpegthumbnailer\0-i\0a.mp4\0",
            "/usr/lib/tumbler-1/tumblerd\0",
            "/usr/lib/kf6/kioworker\0/usr/lib/qt6/plugins/kf6/kio/thumbnail.so\0thumbnail\0",
        ] {
            assert!(is_one(command.as_bytes()), "{command}");
        }
        for command in [
            "",
            "gimp\0/home/me/thumbnail.png\0",
            "/usr/lib/kf6/kioworker\0/usr/lib/qt6/plugins/kf6/kio/kio_file.so\0file\0",
            "/usr/bin/dolphin\0/run/user/1000/thumbnail.so\0",
        ] {
            assert!(!is_one(command.as_bytes()), "{command}");
        }
    }
}
