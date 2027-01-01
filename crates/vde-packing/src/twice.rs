use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufReader, Seek, SeekFrom, Write},
};

use zip::{ZipArchive, result::ZipResult};

const MARKED_AS_UTF8: u16 = 1 << 11;

#[derive(Default)]
pub(crate) struct StandIns {
    known: HashSet<Vec<u8>>,
    stand_for: HashMap<Vec<u8>, Real>,
    next: HashMap<usize, u64>,
    renamed: HashSet<Vec<u8>>,
    ran_out: bool,
}

struct Real {
    name: Vec<u8>,
    is_new: bool,
}

struct PutBack {
    places: [u64; 2],
    name: Vec<u8>,
    flags: u16,
}

impl StandIns {
    pub(crate) fn listed(&mut self, name: &mut [u8]) {
        if self.known.insert(name.to_vec()) {
            return;
        }

        if let Some(stand_in) = self.another_for(name, false) {
            name.copy_from_slice(&stand_in);
        }
    }

    pub(crate) fn real<'a>(&'a self, name: &'a [u8]) -> &'a [u8] {
        self.stand_for.get(name).map_or(name, |real| &real.name)
    }

    pub(crate) fn renamed_to(&mut self, name: &str) -> Option<String> {
        if self.renamed.insert(name.as_bytes().to_vec()) {
            return Some(name.to_owned());
        }

        self.another_for(name.as_bytes(), true)
            .and_then(|stand_in| String::from_utf8(stand_in).ok())
    }

    pub(crate) fn ran_out(&self) -> bool {
        self.ran_out
    }

    pub(crate) fn give_way(&self, made: &File) -> ZipResult<()> {
        if self.stand_for.is_empty() {
            return Ok(());
        }

        let mut made = made;

        made.rewind()?;

        for back in self.put_back(made)? {
            let [local, listed] = back.places;

            for (header, flags_at, name_at) in [(local, 6, 30), (listed, 8, 46)] {
                made.seek(SeekFrom::Start(header + flags_at))?;
                made.write_all(&back.flags.to_le_bytes())?;
                made.seek(SeekFrom::Start(header + name_at))?;
                made.write_all(&back.name)?;
            }
        }

        Ok(())
    }

    fn put_back(&self, made: &File) -> ZipResult<Vec<PutBack>> {
        let mut zip = ZipArchive::new(BufReader::new(made))?;
        let mut all = Vec::new();

        for at in 0..zip.len() {
            let entry = zip.by_index_raw(at)?;
            let Some(real) = self.stand_for.get(entry.name_raw()) else {
                continue;
            };
            let flags = entry.flags().as_u16();

            all.push(PutBack {
                places: [entry.header_start(), entry.central_header_start()],
                name: real.name.clone(),
                flags: if real.is_new && !real.name.is_ascii() {
                    flags | MARKED_AS_UTF8
                } else {
                    flags
                },
            });
        }

        Ok(all)
    }

    fn another_for(&mut self, name: &[u8], is_new: bool) -> Option<Vec<u8>> {
        let room = name
            .strip_suffix(b"/")
            .or_else(|| name.strip_suffix(b"\\"))
            .map_or(name.len(), <[u8]>::len);

        if room == 0 {
            return None;
        }

        let next = self.next.entry(name.len()).or_default();

        loop {
            let Some(mut stand_in) = in_signs(*next, room) else {
                self.ran_out = true;
                return None;
            };

            stand_in.extend(&name[room..]);
            *next += 1;

            if self.known.insert(stand_in.clone()) {
                let real = Real {
                    name: name.to_vec(),
                    is_new,
                };

                self.stand_for.insert(stand_in.clone(), real);
                return Some(stand_in);
            }
        }
    }
}

fn in_signs(mut number: u64, room: usize) -> Option<Vec<u8>> {
    const SIGNS: u64 = 31;

    let signs = (0..room)
        .map(|_| {
            let sign = (number % SIGNS) as u8 + 1;

            number /= SIGNS;
            sign
        })
        .collect();

    (number == 0).then_some(signs)
}
