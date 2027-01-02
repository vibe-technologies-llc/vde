use std::{
    collections::{HashMap, HashSet},
    fs::{self, Metadata},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use vde_load::{Belongs, Program, Reader, Wants};

const BYTES_OF_A_BLOCK: u64 = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    App { name: String, size: u64 },
    Files { name: String, size: u64 },
}

impl Holder {
    const fn size(&self) -> u64 {
        match self {
            Self::App { size, .. } | Self::Files { size, .. } => *size,
        }
    }
}

pub fn most_drawn_by() -> Option<Holder> {
    const LOOKS: usize = 4;
    const BETWEEN_LOOKS: Duration = Duration::from_millis(300);

    let mut reader = Reader::of_this_machine();
    let wants = Wants {
        processes: true,
        graphics: true,
        ..Wants::default()
    };

    for _ in 0..LOOKS {
        let most = reader
            .read(Instant::now(), wants)
            .into_programs()
            .into_iter()
            .filter_map(|program| Some((program.graphics?.memory, program)))
            .max_by_key(|(size, _)| *size)
            .filter(|(size, _)| *size > 0);

        if let Some((size, program)) = most {
            return Some(Holder::App {
                name: called(&program),
                size,
            });
        }

        thread::sleep(BETWEEN_LOOKS);
    }

    None
}

pub fn most_kept_in(folder: &Path) -> Option<Holder> {
    let wants = Wants {
        processes: true,
        ..Wants::default()
    };
    let programs = Reader::of_this_machine()
        .read(Instant::now(), wants)
        .into_programs();

    let mut held = HashSet::new();

    let by_an_app = programs
        .iter()
        .map(|program| {
            let size = program
                .processes
                .iter()
                .map(|process| {
                    held_open(
                        &PathBuf::from(format!("/proc/{}/fd", process.who.pid)),
                        folder,
                        &mut held,
                    )
                })
                .sum();

            (size, program)
        })
        .max_by_key(|(size, _)| *size)
        .map(|(size, program)| Holder::App {
            name: called(program),
            size,
        });

    by_an_app
        .into_iter()
        .chain(most_lying_in(folder, &held))
        .filter(|holder| holder.size() > 0)
        .max_by_key(Holder::size)
}

fn held_open(files: &Path, folder: &Path, known: &mut HashSet<(u64, u64)>) -> u64 {
    let Ok(files) = fs::read_dir(files) else {
        return 0;
    };

    files
        .filter_map(Result::ok)
        .map(|file| file.path())
        .filter(|file| fs::read_link(file).is_ok_and(|to| to.starts_with(folder)))
        .filter_map(|file| fs::metadata(file).ok())
        .filter(|about| about.is_file() && known.insert((about.dev(), about.ino())))
        .map(|about| size_of(&about))
        .sum()
}

fn most_lying_in(folder: &Path, held: &HashSet<(u64, u64)>) -> Option<Holder> {
    const MOST_LOOKED_AT: usize = 50_000;

    let device = fs::metadata(folder).ok()?.dev();
    let mut sizes: HashMap<String, u64> = HashMap::new();
    let mut ahead = vec![(None, folder.to_owned())];
    let mut looked_at = 0;

    while let Some((of, folder)) = ahead.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(about) = entry.metadata() else {
                continue;
            };
            let name = of.clone().unwrap_or_else(|| entry.file_name());

            looked_at += 1;

            if looked_at > MOST_LOOKED_AT {
                break;
            }

            if about.is_dir() && about.dev() == device {
                ahead.push((Some(name), entry.path()));
            } else if about.is_file() && !held.contains(&(about.dev(), about.ino())) {
                *sizes
                    .entry(name.to_string_lossy().into_owned())
                    .or_default() += size_of(&about);
            }
        }
    }

    sizes
        .into_iter()
        .max_by_key(|(_, size)| *size)
        .map(|(name, size)| Holder::Files { name, size })
}

fn size_of(about: &Metadata) -> u64 {
    about.blocks().saturating_mul(BYTES_OF_A_BLOCK)
}

fn called(program: &Program) -> String {
    let leader = program
        .processes
        .iter()
        .find(|process| process.who == program.leads)
        .or(program.processes.first());
    let by_itself = || leader.map_or_else(String::new, |process| process.name.to_string());

    let Belongs::Program { id, .. } = &*program.belongs else {
        return by_itself();
    };

    vde_programs::of_a_window(&vde_programs::all(), id)
        .map_or_else(by_itself, |entry| entry.name.clone())
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        env,
        fs::{self, File},
        os::{fd::AsRawFd, unix::fs::symlink},
        path::PathBuf,
        process,
    };

    use super::{Holder, held_open, most_lying_in};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-room-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_folder_that_holds_most_is_named_with_all_that_lies_below_it() {
        let scratch = Scratch::new("most");
        let below = scratch.0.join("build/deep");

        fs::create_dir_all(&below).unwrap();
        fs::write(scratch.0.join("small"), vec![1; 30_000]).unwrap();
        fs::write(below.join("one"), vec![1; 40_000]).unwrap();
        fs::write(below.join("two"), vec![1; 40_000]).unwrap();

        let most = most_lying_in(&scratch.0, &HashSet::new()).unwrap();

        assert!(
            matches!(&most, Holder::Files { name, size } if name == "build" && *size >= 80_000),
            "{most:?}"
        );
    }

    #[test]
    fn a_file_an_app_has_open_counts_for_the_app_once_also_after_it_was_removed() {
        let scratch = Scratch::new("held");
        let files = scratch.0.join("fd");
        let kept = scratch.0.join("kept");
        let folder = kept.join("memory");

        fs::create_dir_all(&files).unwrap();
        fs::create_dir_all(&kept).unwrap();
        fs::write(&folder, vec![1; 40_000]).unwrap();

        let open = File::open(&folder).unwrap();
        let mut known = HashSet::new();

        symlink(&folder, files.join("3")).unwrap();
        symlink(&folder, files.join("4")).unwrap();
        symlink("/dev/null", files.join("5")).unwrap();

        assert!(held_open(&files, &kept, &mut known) >= 40_000);
        assert_eq!(held_open(&files, &kept, &mut known), 0);
        assert_eq!(most_lying_in(&kept, &known), None);

        fs::remove_file(&folder).unwrap();
        known.clear();

        let own = PathBuf::from(format!("/proc/{}/fd", process::id()));

        assert!(own.join(open.as_raw_fd().to_string()).exists());
        assert!(held_open(&own, &kept, &mut known) >= 40_000);
    }
}
