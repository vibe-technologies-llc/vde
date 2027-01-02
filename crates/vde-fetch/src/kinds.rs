use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sort {
    Pictures,
    Music,
    Videos,
    Documents,
    Archives,
    Programs,
}

impl Sort {
    pub const ALL: [Self; 6] = [
        Self::Pictures,
        Self::Music,
        Self::Videos,
        Self::Documents,
        Self::Archives,
        Self::Programs,
    ];

    pub fn of(name: &str) -> Option<Self> {
        let ending = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();

        Self::ALL
            .into_iter()
            .find(|sort| sort.endings().contains(&ending.as_str()))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Pictures => words::sort_pictures(),
            Self::Music => words::sort_music(),
            Self::Videos => words::sort_videos(),
            Self::Documents => words::sort_documents(),
            Self::Archives => words::sort_archives(),
            Self::Programs => words::sort_programs(),
        }
    }

    const fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Pictures => &[
                "avif", "bmp", "gif", "heic", "jpeg", "jpg", "jxl", "png", "raw", "svg", "tif",
                "tiff", "webp",
            ],
            Self::Music => &[
                "aac", "aiff", "flac", "m4a", "mid", "mp3", "oga", "ogg", "opus", "wav", "wma",
            ],
            Self::Videos => &[
                "avi", "flv", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "ts", "webm", "wmv",
            ],
            Self::Documents => &[
                "csv", "doc", "docx", "epub", "md", "odp", "ods", "odt", "pdf", "ppt", "pptx",
                "rtf", "txt", "xls", "xlsx",
            ],
            Self::Archives => &[
                "7z", "bz2", "cab", "gz", "iso", "img", "lz", "lzma", "rar", "tar", "tbz2", "tgz",
                "txz", "xz", "zip", "zst",
            ],
            Self::Programs => &[
                "appimage",
                "apk",
                "deb",
                "exe",
                "flatpak",
                "flatpakref",
                "jar",
                "msi",
                "rpm",
                "run",
                "snap",
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Sort;

    #[test]
    fn what_a_name_ends_in_says_of_which_kind_it_is() {
        assert_eq!(Sort::of("Lighthouse.JPG"), Some(Sort::Pictures));
        assert_eq!(Sort::of("Seagulls.mp3"), Some(Sort::Music));
        assert_eq!(Sort::of("Storm.mkv"), Some(Sort::Videos));
        assert_eq!(Sort::of("Tides.pdf"), Some(Sort::Documents));
        assert_eq!(Sort::of("tiles.tar.zst"), Some(Sort::Archives));
        assert_eq!(Sort::of("tidepool_3.2_amd64.deb"), Some(Sort::Programs));
        assert_eq!(Sort::of("README"), None);
        assert_eq!(Sort::of("notes.xyz"), None);
    }
}
