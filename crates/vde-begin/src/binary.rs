use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MARK: &[u8] = b"\x7fELF";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binary {
    pub is_of_32_bits: bool,
    pub is_an_app_image: bool,
    pub loader: Option<PathBuf>,
    machine: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lacks {
    pub missing: Vec<String>,
    pub too_old: Option<String>,
}

impl Binary {
    pub fn at(path: &Path) -> io::Result<Option<Self>> {
        const APP_IMAGE: &[u8] = b"AI";
        const LONGEST_HEADER: u64 = 64;

        let mut file = File::open(path)?;
        let mut header = Vec::new();

        file.by_ref()
            .take(LONGEST_HEADER)
            .read_to_end(&mut header)?;

        let is_whole = header.len() as u64 == LONGEST_HEADER && header.starts_with(MARK);
        let is_of_32_bits = match header.get(4) {
            Some(1) => true,
            Some(2) => false,
            _ => return Ok(None),
        };

        if !is_whole {
            return Ok(None);
        }

        let fields = Fields {
            is_backwards: header[5] == 2,
        };

        Ok(Some(Self {
            is_of_32_bits,
            is_an_app_image: header[8..].starts_with(APP_IMAGE),
            loader: fields.loader_in(&mut file, &header, is_of_32_bits)?,
            machine: fields.number(&header, 18, 2) as u16,
        }))
    }

    pub fn is_for_this_processor(&self) -> bool {
        const X86: u16 = 3;
        const X86_64: u16 = 62;
        const ARM: u16 = 40;
        const ARM_64: u16 = 183;

        match std::env::consts::ARCH {
            "x86_64" => matches!(self.machine, X86 | X86_64),
            "aarch64" => matches!(self.machine, ARM | ARM_64),
            _ => true,
        }
    }

    pub fn lacks(&self, path: &Path) -> Lacks {
        let Some(loader) = self.loader.as_deref().filter(|loader| lists(loader)) else {
            return Lacks::default();
        };
        let listed = Command::new(loader)
            .arg(path)
            .env("LD_TRACE_LOADED_OBJECTS", "1")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output();

        listed.map_or_else(
            |_| Lacks::default(),
            |listed| {
                Lacks::told_in(
                    &[listed.stdout, listed.stderr]
                        .map(|said| String::from_utf8_lossy(&said).into_owned())
                        .concat(),
                )
            },
        )
    }
}

impl Lacks {
    fn told_in(said: &str) -> Self {
        const MISSING: &str = " => not found";

        let mut missing: Vec<String> = Vec::new();

        for library in said
            .lines()
            .filter_map(|line| line.trim().strip_suffix(MISSING))
        {
            if !missing.iter().any(|known| known == library) {
                missing.push(library.to_owned());
            }
        }

        let too_old = said.lines().find_map(|line| {
            let (told, _) = line.split_once(": version `")?;
            let library = told.rsplit(": ").next()?;

            Some(
                Path::new(library)
                    .file_name()?
                    .to_string_lossy()
                    .into_owned(),
            )
        });

        Self { missing, too_old }
    }
}

struct Fields {
    is_backwards: bool,
}

impl Fields {
    fn number(&self, bytes: &[u8], at: usize, wide: usize) -> u64 {
        let bytes = bytes.get(at..at + wide).unwrap_or_default();
        let taken = |number: u64, byte: &u8| number << 8 | u64::from(*byte);

        if self.is_backwards {
            bytes.iter().fold(0, taken)
        } else {
            bytes.iter().rev().fold(0, taken)
        }
    }

    fn loader_in(
        &self,
        file: &mut File,
        header: &[u8],
        is_of_32_bits: bool,
    ) -> io::Result<Option<PathBuf>> {
        const NAMES_THE_LOADER: u64 = 3;
        const MOST_PARTS: u64 = 128;
        const LONGEST_PATH: u64 = 4096;

        let (table, size, count) = if is_of_32_bits {
            (
                self.number(header, 28, 4),
                self.number(header, 42, 2),
                self.number(header, 44, 2),
            )
        } else {
            (
                self.number(header, 32, 8),
                self.number(header, 54, 2),
                self.number(header, 56, 2),
            )
        };

        let parts = read_at(file, table, size * count.min(MOST_PARTS))?;
        let named = parts
            .chunks_exact((size as usize).max(1))
            .find(|part| self.number(part, 0, 4) == NAMES_THE_LOADER);

        let Some(part) = named else {
            return Ok(None);
        };
        let (from, length) = if is_of_32_bits {
            (self.number(part, 4, 4), self.number(part, 16, 4))
        } else {
            (self.number(part, 8, 8), self.number(part, 32, 8))
        };

        let path = read_at(file, from, length.min(LONGEST_PATH))?;
        let path = path.split(|byte| *byte == 0).next().unwrap_or_default();

        Ok((!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(path))))
    }
}

fn read_at(file: &mut File, from: u64, length: u64) -> io::Result<Vec<u8>> {
    let mut read = Vec::new();

    file.seek(SeekFrom::Start(from))?;
    file.take(length).read_to_end(&mut read)?;
    Ok(read)
}

fn lists(loader: &Path) -> bool {
    const OF_GLIBC: [&str; 2] = ["ld-linux", "ld64"];

    loader
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| OF_GLIBC.iter().any(|known| name.starts_with(known)))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Binary, Lacks};

    #[test]
    fn this_program_is_for_this_processor_and_a_text_is_no_binary() {
        let binary = Binary::at(Path::new("/proc/self/exe")).unwrap().unwrap();
        let text = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");

        assert!(binary.is_for_this_processor());
        assert!(binary.loader.as_deref().is_some_and(Path::is_file));
        assert_eq!(binary.lacks(Path::new("/proc/self/exe")), Lacks::default());
        assert_eq!(Binary::at(&text).unwrap(), None);
    }

    #[test]
    fn what_the_loader_says_is_missing_or_too_old_is_read_once() {
        let said = "\tlinux-vdso.so.1 (0x0000)\n\
                    \tlibgtk-x11-2.0.so.0 => not found\n\
                    \tlibc.so.6 => /usr/lib/libc.so.6 (0x0000)\n\
                    \tlibgdk-x11-2.0.so.0 => not found\n\
                    \tlibgtk-x11-2.0.so.0 => not found\n";
        let old = "./app: /usr/lib/libc.so.6: version `GLIBC_2.99' not found (required by ./app)\n";

        assert_eq!(
            Lacks::told_in(said).missing,
            ["libgtk-x11-2.0.so.0", "libgdk-x11-2.0.so.0"]
        );
        assert_eq!(Lacks::told_in(said).too_old, None);
        assert_eq!(Lacks::told_in(old).too_old.as_deref(), Some("libc.so.6"));
    }
}
