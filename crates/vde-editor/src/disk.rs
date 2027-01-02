use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use rustix::fs::OFlags;
use vde_toolkit::{
    document::{
        self, Format, OneByte, Rope, decoded, decoded_as, encoded, first_unwritable,
        is_of_another_encoding,
    },
    syntax::Language,
};
use vde_work::{Asked, Choosing, Stamp, Unsaved, Wanted, saved};

use crate::words;

const MOST_BYTES: u64 = 1 << 30;

#[derive(Debug, thiserror::Error)]
pub enum Unread {
    #[error("{}", words::not_read())]
    Read(#[source] io::Error),
    #[error("{}", words::not_a_file())]
    NotAFile,
    #[error("{}", words::too_large(MOST_BYTES >> 20))]
    TooLarge,
    #[error(transparent)]
    NotText(#[from] document::Error),
    #[error("{}", words::not_utf8_or_utf16())]
    OfAnotherEncoding(Box<Foreign>),
}

#[derive(Debug, thiserror::Error)]
pub enum Unwritten {
    #[error(transparent)]
    Saving(#[from] Unsaved),
    #[error("{}", words::not_saved_no_letter(encoding.name(), letter))]
    NoSuchLetter {
        letter: char,
        at: usize,
        encoding: OneByte,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foreign {
    bytes: Arc<[u8]>,
    sample: Vec<u8>,
    pub guessed: OneByte,
    pub stamp: Stamp,
    pub real: PathBuf,
    pub chosen: Option<Language>,
}

#[derive(Debug, Default)]
pub struct Held {
    pub text: Rope,
    pub format: Format,
    pub stamp: Option<Stamp>,
    pub real: PathBuf,
    pub chosen: Option<Language>,
}

impl Foreign {
    fn of(bytes: Vec<u8>, stamp: Stamp, real: PathBuf) -> Self {
        Self {
            sample: telling_lines(&bytes),
            guessed: OneByte::guessed(&bytes),
            bytes: bytes.into(),
            stamp,
            real,
            chosen: None,
        }
    }

    pub fn would_read(&self, encoding: OneByte) -> String {
        encoding.read(&self.sample)
    }

    pub fn read_as(&self, encoding: OneByte) -> Result<Held, Unread> {
        let (text, format) = decoded_as(&self.bytes, encoding)?;

        Ok(Held {
            text,
            format,
            stamp: Some(self.stamp),
            real: self.real.clone(),
            chosen: self.chosen,
        })
    }
}

impl Unread {
    pub fn told(&self) -> String {
        match std::error::Error::source(self) {
            Some(source) => format!("{self}: {}", vde_words::reason(source)),
            None => self.to_string(),
        }
    }
}

pub fn read(path: &Path, known: Option<OneByte>) -> Result<Held, Unread> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits() as i32)
        .open(path);

    let file = match opened {
        Ok(file) => file,

        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Held {
                real,
                ..Held::default()
            });
        }

        Err(error) => return Err(Unread::Read(error)),
    };
    let about = file.metadata().map_err(Unread::Read)?;

    if !about.is_file() {
        return Err(Unread::NotAFile);
    }

    if about.len() > MOST_BYTES {
        return Err(Unread::TooLarge);
    }

    let stamp = Stamp::of_open(&file).map_err(Unread::Read)?;
    let mut bytes = Vec::with_capacity(about.len() as usize);

    file.take(MOST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(Unread::Read)?;

    if bytes.len() as u64 > MOST_BYTES {
        return Err(Unread::TooLarge);
    }

    let (text, format) = match known {
        Some(encoding) if bytes.is_ascii() || is_of_another_encoding(&bytes) => {
            decoded_as(&bytes, encoding)?
        }

        None if is_of_another_encoding(&bytes) => {
            let foreign = Foreign::of(bytes, stamp, real);

            return Err(Unread::OfAnotherEncoding(Box::new(foreign)));
        }

        _ => decoded(bytes)?,
    };

    Ok(Held {
        text,
        format,
        stamp: Some(stamp),
        real,
        chosen: None,
    })
}

pub fn write(
    path: &Path,
    text: &Rope,
    format: Format,
    expected: Option<Option<Stamp>>,
) -> Result<Stamp, Unwritten> {
    if let document::Encoding::OneByte(encoding) = format.encoding
        && let Some((at, letter)) = first_unwritable(text, format.encoding)
    {
        return Err(Unwritten::NoSuchLetter {
            letter,
            at,
            encoding,
        });
    }

    Ok(saved(path, expected, |mut into: &mut dyn Write| {
        encoded(text, format, &mut into)
    })?)
}

fn telling_lines(bytes: &[u8]) -> Vec<u8> {
    const MOST_LINES: usize = 8;
    const BEFORE_THE_FIRST: usize = 40;
    const LONGEST: usize = 120;

    let lines: Vec<&[u8]> = bytes
        .split(|byte| matches!(byte, b'\n' | b'\r'))
        .filter_map(|line| {
            let first = line.iter().position(|byte| !byte.is_ascii())?;
            let from = first.saturating_sub(BEFORE_THE_FIRST);

            Some(&line[from..line.len().min(from + LONGEST)])
        })
        .take(MOST_LINES)
        .collect();

    lines.join(&b'\n')
}

fn chosen(choosing: &Choosing) -> io::Result<Vec<PathBuf>> {
    let chosen = choosing.put(&Asked::default())?;

    Ok(chosen.map(|chosen| chosen.paths).unwrap_or_default())
}

pub fn files_to_open(folder: Option<PathBuf>, asker: Option<String>) -> io::Result<Vec<PathBuf>> {
    chosen(&Choosing {
        title: words::open_a_text().to_owned(),
        wanted: Wanted::Files { several: true },
        folder,
        parent: asker,
        ..Choosing::default()
    })
}

pub fn place_to_save(
    folder: Option<PathBuf>,
    name: String,
    asker: Option<String>,
) -> io::Result<Option<PathBuf>> {
    let paths = chosen(&Choosing {
        title: words::save_the_text().to_owned(),
        wanted: Wanted::ANewFile { name },
        folder,
        parent: asker,
        ..Choosing::default()
    })?;

    Ok(paths.into_iter().next())
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use vde_toolkit::document::{self, Encoding, Ending, OneByte, Rope};

    use super::{Unread, Unwritten, read, write};

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-editor-disk-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_file_is_read_and_saved_as_it_was_written() {
        let folder = folder("kept");
        let path = folder.join("a.txt");
        let bytes = b"\xef\xbb\xbfone\r\ntwo\r\n";

        fs::write(&path, bytes).unwrap();

        let held = read(&path, None).unwrap();

        assert_eq!(held.format.ending, Ending::CrLf);

        write(&path, &held.text, held.format, Some(held.stamp)).unwrap();

        assert_eq!(fs::read(&path).unwrap(), bytes);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_is_not_there_is_empty_and_what_is_no_text_or_file_is_refused() {
        let folder = folder("refused");
        let program = folder.join("program");

        fs::write(&program, b"\x7fELF\0\0").unwrap();

        let new = read(&folder.join("new.txt"), None).unwrap();

        assert_eq!((new.text.len(), new.stamp), (0, None));
        assert!(matches!(
            read(&program, None),
            Err(Unread::NotText(document::Error::NotText { at: 4 }))
        ));
        assert!(matches!(read(&folder, None), Err(Unread::NotAFile)));
        assert!(matches!(
            read("/dev/zero".as_ref(), None),
            Err(Unread::NotAFile)
        ));

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_file_of_another_encoding_is_read_as_said_and_written_back_in_it_or_not_at_all() {
        let folder = folder("foreign");
        let path = folder.join("a.txt");
        let bytes = b"plain\r\nZa\xbf\xf3\xb3\xe6 g\xea\x9cl\xb9 ja\x9f\xf1\r\n";

        fs::write(&path, bytes).unwrap();

        let Err(Unread::OfAnotherEncoding(foreign)) = read(&path, None) else {
            panic!("it was not asked what the file is written in");
        };

        assert_eq!(foreign.guessed, OneByte::Windows1250);
        assert_eq!(
            foreign.would_read(OneByte::Windows1250),
            "Zażółć gęślą jaźń"
        );

        let held = foreign.read_as(foreign.guessed).unwrap();

        assert_eq!(
            held.format.encoding,
            Encoding::OneByte(OneByte::Windows1250)
        );

        let stamp = write(&path, &held.text, held.format, Some(held.stamp)).unwrap();

        assert_eq!(fs::read(&path).unwrap(), bytes);

        let with_arabic = Rope::from("ب");

        assert!(matches!(
            write(&path, &with_arabic, held.format, Some(Some(stamp))),
            Err(Unwritten::NoSuchLetter {
                letter: 'ب',
                at: 0,
                ..
            })
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);

        let again = read(&path, Some(OneByte::Windows1250)).unwrap();

        assert_eq!(again.format.encoding, held.format.encoding);

        fs::write(&path, "plain").unwrap();

        let plain = read(&path, Some(OneByte::Windows1250)).unwrap();

        assert_eq!(plain.format.encoding, held.format.encoding);

        fs::write(&path, "zażółć").unwrap();

        let made_over = read(&path, Some(OneByte::Windows1250)).unwrap();

        assert_eq!(
            made_over.format.encoding,
            Encoding::Utf8 { has_a_mark: false }
        );

        fs::remove_dir_all(&folder).unwrap();
    }
}
