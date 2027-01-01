use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
};

use crate::zipped::{end_of_the_directory, with_at_most};

pub struct Part {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub fn parts_of_a_zip(
    mut file: File,
    wanted: impl Fn(&str) -> bool,
    most_bytes: u64,
) -> Option<Vec<Part>> {
    const MOST_ENTRIES: u64 = 20_000;

    let entries = end_of_the_directory(&mut file).ok()??;

    if entries > MOST_ENTRIES {
        return None;
    }

    file.seek(SeekFrom::Start(0)).ok()?;

    let mut zip = with_at_most(MOST_ENTRIES, BufReader::new(file)).ok()?;

    let names: Vec<String> = zip
        .file_names()
        .filter_map(|name| Some(name.ok()?.into_owned()))
        .filter(|name| wanted(name))
        .collect();
    let mut left = most_bytes;
    let mut parts = Vec::new();

    for name in names {
        let Ok(entry) = zip.by_name(&name) else {
            continue;
        };
        let mut bytes = Vec::new();

        if entry.take(left + 1).read_to_end(&mut bytes).is_err() {
            continue;
        }

        let Some(after) = left.checked_sub(bytes.len() as u64) else {
            break;
        };

        left = after;
        parts.push(Part { name, bytes });
    }

    Some(parts)
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::Write};

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::parts_of_a_zip;
    use crate::scratch::Scratch;

    #[test]
    fn only_the_parts_that_are_wanted_are_read_and_no_more_than_was_said() {
        let scratch = Scratch::new("parts");
        let path = scratch.at("whole");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());

        for (name, bytes) in [("one.xml", 600), ("two.png", 10), ("three.xml", 600)] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(&vec![b'a'; bytes]).unwrap();
        }

        zip.finish().unwrap();

        let read = |most| {
            parts_of_a_zip(
                File::open(&path).unwrap(),
                |name| name.ends_with(".xml"),
                most,
            )
            .unwrap()
            .into_iter()
            .map(|part| (part.name, part.bytes.len()))
            .collect::<Vec<_>>()
        };

        assert_eq!(
            read(5000),
            [("one.xml".to_owned(), 600), ("three.xml".to_owned(), 600)]
        );
        assert_eq!(read(1000), [("one.xml".to_owned(), 600)]);
        assert!(parts_of_a_zip(File::open("/dev/null").unwrap(), |_| true, 10).is_none());
    }
}
