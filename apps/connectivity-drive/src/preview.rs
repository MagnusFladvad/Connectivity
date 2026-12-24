//! How a file can be shown inside the app.

use crate::{Item, Kind};

/// How a file can be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    /// As text.
    Text,
    /// As a picture of this type.
    Picture(&'static str),
    /// As a PDF document, where there is a viewer.
    Pdf,
    /// As sound of this type.
    Audio(&'static str),
    /// As video of this type.
    Video(&'static str),
}

impl Preview {
    /// How to show an item, going by the end of its name. What the uploader
    /// said it is isn't used: the browser would believe it.
    #[must_use]
    pub fn of(item: &Item) -> Option<Self> {
        if item.kind != Kind::File {
            return None;
        }
        let (_, ending) = item.name.rsplit_once('.')?;
        Some(match ending.to_lowercase().as_str() {
            "txt" | "md" | "csv" | "tsv" | "log" | "json" | "toml" | "yaml" | "yml" | "ini"
            | "conf" | "xml" | "html" | "css" | "js" | "ts" | "rs" | "py" | "c" | "h" | "cpp"
            | "java" | "go" | "sh" | "sql" | "tex" | "ics" | "vcf" | "srt" => Self::Text,
            "png" => Self::Picture("image/png"),
            "jpg" | "jpeg" => Self::Picture("image/jpeg"),
            "gif" => Self::Picture("image/gif"),
            "webp" => Self::Picture("image/webp"),
            "bmp" => Self::Picture("image/bmp"),
            "avif" => Self::Picture("image/avif"),
            "svg" => Self::Picture("image/svg+xml"),
            "pdf" => Self::Pdf,
            "mp3" => Self::Audio("audio/mpeg"),
            "ogg" | "oga" | "opus" => Self::Audio("audio/ogg"),
            "flac" => Self::Audio("audio/flac"),
            "wav" => Self::Audio("audio/wav"),
            "m4a" => Self::Audio("audio/mp4"),
            "mp4" | "m4v" => Self::Video("video/mp4"),
            "webm" => Self::Video("video/webm"),
            "ogv" => Self::Video("video/ogg"),
            _ => return None,
        })
    }

    /// The type a browser is told.
    #[must_use]
    pub fn media_type(self) -> &'static str {
        match self {
            // Never as HTML: it could be anyone's.
            Self::Text => "text/plain; charset=utf-8",
            Self::Pdf => "application/pdf",
            Self::Picture(kind) | Self::Audio(kind) | Self::Video(kind) => kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::item;

    #[test]
    fn the_name_says_how_a_file_is_shown() {
        for (name, media_type) in [
            ("notes.TXT", "text/plain; charset=utf-8"),
            // Someone's page or script is only ever text.
            ("page.html", "text/plain; charset=utf-8"),
            ("run.js", "text/plain; charset=utf-8"),
            ("a.b.jpeg", "image/jpeg"),
            ("drawing.svg", "image/svg+xml"),
            ("paper.pdf", "application/pdf"),
            ("song.flac", "audio/flac"),
            ("film.mp4", "video/mp4"),
        ] {
            let preview = Preview::of(&item(name, Kind::File));
            assert_eq!(preview.map(Preview::media_type), Some(media_type), "{name}");
        }
        for name in ["program", "archive.zip", ".", "txt"] {
            assert_eq!(Preview::of(&item(name, Kind::File)), None, "{name}");
        }
        assert_eq!(Preview::of(&item("folder.txt", Kind::Folder)), None);
        assert_eq!(Preview::of(&item("letter.txt", Kind::Document)), None);
    }
}
