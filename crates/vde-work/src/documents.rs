use std::{
    env,
    fs::File,
    io::{self, Read},
    ops::ControlFlow,
    path::{Path, PathBuf},
    time::Duration,
};

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use vde_apart::{Reader, Tells};
use vde_core::address_of;
use vde_packing::parts_of_a_zip;

use crate::pdf;

pub const MOST_READ_OF_A_DOCUMENT: u64 = 64 << 20;
pub static DOCUMENTS: Reader = Reader {
    asked: "--reads-documents",
    prepares: || {},
    reads: reads_a_document,
    patience: Duration::from_secs(20),
    seconds_of_work: 600,
    most_told: 2 * MOST_READ_OF_A_DOCUMENT,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Document {
    Open,
    Word,
    Sheet,
    Slides,
    Book,
    Pdf,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
enum Wanted {
    Words { most: u64 },
    Picture,
}

impl Document {
    pub fn called(path: &Path) -> Option<Self> {
        let ending = path.extension()?.to_str()?.to_ascii_lowercase();

        Some(match ending.as_str() {
            "odt" | "ott" | "ods" | "ots" | "odp" | "otp" | "odg" | "otg" => Self::Open,
            "docx" | "dotx" | "docm" => Self::Word,
            "xlsx" | "xltx" | "xlsm" => Self::Sheet,
            "pptx" | "potx" | "pptm" | "ppsx" => Self::Slides,
            "epub" => Self::Book,
            "pdf" => Self::Pdf,
            _ => return None,
        })
    }

    pub fn of_kind(kind: &str) -> Option<Self> {
        const MICROSOFT: &str = "application/vnd.openxmlformats-officedocument.";

        if kind.starts_with("application/vnd.oasis.opendocument.") {
            return Some(Self::Open);
        }

        if kind == "application/epub+zip" {
            return Some(Self::Book);
        }

        match kind.strip_prefix(MICROSOFT)?.split('.').next()? {
            "wordprocessingml" => Some(Self::Word),
            "spreadsheetml" => Some(Self::Sheet),
            "presentationml" => Some(Self::Slides),
            _ => None,
        }
    }

    fn says_in(self, part: &str) -> bool {
        let is_xml_in = |folder: &str| part.starts_with(folder) && part.ends_with(".xml");

        match self {
            Self::Open => part == "content.xml",

            Self::Word => [
                "word/document",
                "word/header",
                "word/footer",
                "word/footnotes",
                "word/endnotes",
                "word/comments",
            ]
            .into_iter()
            .any(is_xml_in),

            Self::Sheet => part == "xl/sharedStrings.xml" || is_xml_in("xl/worksheets/sheet"),
            Self::Slides => is_xml_in("ppt/slides/slide") || is_xml_in("ppt/notesSlides/notes"),

            Self::Book => [".xhtml", ".html", ".htm"]
                .into_iter()
                .any(|ending| part.ends_with(ending)),

            Self::Pdf => false,
        }
    }

    fn is_pictured_by(self, part: &str) -> bool {
        match self {
            Self::Open => part == "Thumbnails/thumbnail.png",

            Self::Word | Self::Sheet | Self::Slides => {
                ["docProps/thumbnail.jpeg", "docProps/thumbnail.png"].contains(&part)
            }

            Self::Book => {
                let part = part.to_ascii_lowercase();
                let name = part.rsplit('/').next().unwrap_or_default();

                name.contains("cover")
                    && [".jpg", ".jpeg", ".png"]
                        .into_iter()
                        .any(|ending| name.ends_with(ending))
            }

            Self::Pdf => false,
        }
    }

    pub fn text(self, file: File, most: u64) -> Option<String> {
        let text = self.read_apart(&file, Wanted::Words { most })?;

        String::from_utf8(text).ok()
    }

    pub fn picture(self, file: File) -> Option<Vec<u8>> {
        self.read_apart(&file, Wanted::Picture)
    }

    fn read_apart(self, file: &File, wanted: Wanted) -> Option<Vec<u8>> {
        let asked = postcard::to_stdvec(&(self, wanted)).ok()?;
        let mut read = Vec::new();

        vde_apart::read(&DOCUMENTS, file, &asked, &|| false, &mut |part| {
            read.extend_from_slice(part);
            ControlFlow::Continue(())
        })
        .ok()?;

        Some(read)
    }

    fn words_in(self, file: File, most: u64) -> Option<String> {
        if self == Self::Pdf {
            let mut bytes = Vec::new();

            file.take(MOST_READ_OF_A_DOCUMENT)
                .read_to_end(&mut bytes)
                .ok()?;
            return pdf::text_of(&bytes, most);
        }

        let parts = parts_of_a_zip(file, |part| self.says_in(part), most)?;
        let mut text = String::new();

        for part in parts {
            text.push_str(&text_in_xml(&String::from_utf8_lossy(&part.bytes)));
            text.push('\n');
        }

        Some(text)
    }

    fn picture_in(self, file: File) -> Option<Vec<u8>> {
        const MOST: u64 = 16 << 20;

        parts_of_a_zip(file, |part| self.is_pictured_by(part), MOST)?
            .into_iter()
            .next()
            .map(|part| part.bytes)
    }
}

fn reads_a_document(file: File, said: &[u8], tells: &mut Tells<'_>) -> io::Result<()> {
    const AT_ONCE: usize = 1 << 20;

    let (document, wanted): (Document, Wanted) =
        postcard::from_bytes(said).map_err(io::Error::other)?;

    let read = match wanted {
        Wanted::Words { most } => document.words_in(file, most).map(String::into_bytes),
        Wanted::Picture => document.picture_in(file),
    };

    read.ok_or(io::ErrorKind::InvalidData)?
        .chunks(AT_ONCE)
        .try_for_each(tells)
}

fn text_in_xml(xml: &str) -> String {
    let mut text = String::with_capacity(xml.len() / 4);
    let mut rest = xml;

    while let Some(at) = rest.find('<') {
        push_said(&mut text, &rest[..at]);

        let tag = &rest[at..];
        let unread = unread_until(tag);
        let end = unread.unwrap_or(">");

        let Some(length) = tag.find(end) else {
            return text;
        };

        if unread.is_none() && parts_words(tag) {
            text.push(' ');
        }

        rest = &tag[length + end.len()..];
    }

    push_said(&mut text, rest);
    text
}

fn unread_until(tag: &str) -> Option<&'static str> {
    if tag.starts_with("<!--") {
        return Some("-->");
    }

    if tag.starts_with("<?") {
        return Some("?>");
    }

    match name_of(tag) {
        "style" if !tag.starts_with("</") => Some("</style>"),
        "script" if !tag.starts_with("</") => Some("</script>"),
        _ => None,
    }
}

fn name_of(tag: &str) -> &str {
    tag.trim_start_matches(['<', '/'])
        .split([' ', '\t', '\r', '\n', '/', '>'])
        .next()
        .unwrap_or_default()
}

fn parts_words(tag: &str) -> bool {
    const WITHIN_A_WORD: [&str; 22] = [
        "a",
        "b",
        "i",
        "u",
        "em",
        "r",
        "rPr",
        "t",
        "span",
        "strong",
        "small",
        "sup",
        "sub",
        "font",
        "lang",
        "proofErr",
        "bookmarkStart",
        "bookmarkEnd",
        "rFonts",
        "sz",
        "soft-page-break",
        "color",
    ];

    let name = name_of(tag).rsplit(':').next().unwrap_or_default();

    !WITHIN_A_WORD.contains(&name)
}

fn push_said(text: &mut String, said: &str) {
    const LONGEST: usize = 10;

    let mut rest = said;

    while let Some(at) = rest.find('&') {
        text.push_str(&rest[..at]);

        let after = &rest[at + 1..];
        let named = after
            .find(';')
            .filter(|end| *end <= LONGEST)
            .and_then(|end| Some((letter_named(&after[..end])?, end)));

        if let Some((letter, end)) = named {
            text.push(letter);
            rest = &after[end + 1..];
        } else {
            text.push('&');
            rest = after;
        }
    }

    text.push_str(rest);
}

fn letter_named(name: &str) -> Option<char> {
    let number = match name.strip_prefix('#') {
        Some(number) => match number.strip_prefix(['x', 'X']) {
            Some(number) => u32::from_str_radix(number, 16).ok()?,
            None => number.parse().ok()?,
        },

        None => {
            return Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => return None,
            });
        }
    };

    char::from_u32(number)
}

pub fn pictures_kept_by_others(path: &Path, side: u32) -> Vec<PathBuf> {
    let kept = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".cache")));

    kept.map_or_else(Vec::new, |kept| {
        pictures_kept_in(&kept.join("thumbnails"), path, side)
    })
}

fn pictures_kept_in(kept: &Path, path: &Path, side: u32) -> Vec<PathBuf> {
    const SIZES: [(u32, &str); 4] = [
        (128, "normal"),
        (256, "large"),
        (512, "x-large"),
        (1024, "xx-large"),
    ];

    let name = Md5::digest(address_of(path).as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
        + ".png";
    let (small, large): (Vec<_>, Vec<_>) = SIZES.into_iter().partition(|(size, _)| *size < side);

    large
        .into_iter()
        .chain(small.into_iter().rev())
        .map(|(_, folder)| kept.join(folder).join(&name))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::Write,
        path::{Path, PathBuf},
    };

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::{DOCUMENTS, Document, Wanted, pictures_kept_in, text_in_xml};
    use crate::scratch::Scratch;

    #[test]
    fn a_word_in_several_pieces_is_one_and_paragraphs_are_apart() {
        let word = "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Hel</w:t></w:r><w:r><w:t>lo</w:t></w:r></w:p>\
                    <w:p><w:r><w:t>there</w:t></w:r></w:p>";

        assert_eq!(
            text_in_xml(word).split_whitespace().collect::<Vec<_>>(),
            ["Hello", "there"]
        );
    }

    #[test]
    fn letters_that_are_named_are_read_and_what_nobody_sees_is_not() {
        let book = "<?xml version='1.0'?><style type='x'>p { a > b }</style><!-- no > no -->\
                    <p>Tom &amp; Jerry &#233;t&#xE9; &unknown; R&D</p>";

        assert_eq!(text_in_xml(book).trim(), "Tom & Jerry été &unknown; R&D");
        assert_eq!(text_in_xml("open <never closed"), "open ");
    }

    #[test]
    fn a_document_says_its_words_and_shows_its_first_page() {
        let scratch = Scratch::new("documents");
        let path = scratch.at("Letter.odt");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());

        for (name, bytes) in [
            ("content.xml", b"<text:p>Dear Mira</text:p>".as_slice()),
            ("styles.xml", b"<a>hidden</a>"),
            ("Thumbnails/thumbnail.png", b"a page"),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }

        zip.finish().unwrap();

        let document = Document::called(&path).unwrap();
        let opened = || File::open(&path).unwrap();

        assert_eq!(document.text(opened(), 1000).unwrap().trim(), "Dear Mira");
        assert_eq!(document.picture(opened()).unwrap(), b"a page");
        assert_eq!(Document::called(Path::new("a.txt")), None);

        let shut_in = |wanted| {
            let asked = postcard::to_stdvec(&(document, wanted)).unwrap();

            vde_apart::read_shut_in(&DOCUMENTS, opened(), &asked)
                .unwrap()
                .concat()
        };

        assert_eq!(
            shut_in(Wanted::Words { most: 1000 }).trim_ascii(),
            b"Dear Mira"
        );
        assert_eq!(shut_in(Wanted::Picture), b"a page");
    }

    #[test]
    fn a_picture_another_program_kept_is_looked_for_where_all_agreed_to_keep_them() {
        let kept = pictures_kept_in(Path::new("/c"), Path::new("/home/jens/photos/me.png"), 200);
        let name = "c6ee772d9e49320e97ec29a7eb5b1697.png";
        let places = ["large", "x-large", "xx-large", "normal"];

        assert_eq!(
            kept,
            places.map(|place| PathBuf::from(format!("/c/{place}/{name}")))
        );
    }
}
