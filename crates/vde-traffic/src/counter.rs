use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
};

use aya::{
    Ebpf,
    maps::HashMap as Map,
    programs::{CgroupAttachMode, CgroupSkb, CgroupSkbAttachType},
};
use vde_load::Counted;

use crate::{
    error::{Error, Result},
    program::{INWARD, MAP, OUTWARD, object_that_counts},
};

type Entry = [u64; 2];

#[derive(Debug)]
pub struct Counter {
    kernel: Ebpf,
    quiet: HashMap<Entry, Quiet>,
}

#[derive(Clone, Copy, Debug)]
struct Quiet {
    moved: Entry,
    readings: u32,
}

impl Counter {
    pub fn of_the_programs_of(person: u32) -> Result<Self> {
        Self::of_all_below(&PathBuf::from(format!(
            "/sys/fs/cgroup/user.slice/user-{person}.slice"
        )))
    }

    pub fn of_all_below(folder: &Path) -> Result<Self> {
        let programs = File::open(folder).map_err(|source| Error::NoPrograms {
            path: folder.to_owned(),
            source,
        })?;
        let mut kernel = Ebpf::load(&object_that_counts()?)?;

        for (name, way) in [
            (INWARD, CgroupSkbAttachType::Ingress),
            (OUTWARD, CgroupSkbAttachType::Egress),
        ] {
            let counts: &mut CgroupSkb = kernel
                .program_mut(name)
                .ok_or(Error::Missing { name })?
                .try_into()?;

            counts.load()?;
            counts.attach(&programs, way, CgroupAttachMode::Single)?;
        }

        Ok(Self {
            kernel,
            quiet: HashMap::new(),
        })
    }

    pub fn read(&mut self) -> Result<Vec<Counted>> {
        const FORGOTTEN_AFTER: u32 = 10;

        let map = self
            .kernel
            .map_mut(MAP)
            .ok_or(Error::Missing { name: MAP })?;
        let mut map: Map<_, Entry, Entry> = Map::try_from(map)?;

        let all: Vec<(Entry, Entry)> = map.iter().collect::<std::result::Result<_, _>>()?;

        let mut before = std::mem::take(&mut self.quiet);

        for (entry, moved) in &all {
            let readings = before
                .remove(entry)
                .filter(|quiet| quiet.moved == *moved)
                .map_or(0, |quiet| quiet.readings + 1);

            if readings < FORGOTTEN_AFTER {
                self.quiet.insert(
                    *entry,
                    Quiet {
                        moved: *moved,
                        readings,
                    },
                );
            } else {
                let _ = map.remove(entry);
            }
        }

        Ok(all
            .into_iter()
            .map(|([group, socket], [inward, outward])| Counted {
                group,
                socket,
                inward,
                outward,
            })
            .collect())
    }
}
