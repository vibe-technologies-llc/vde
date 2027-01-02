use std::{
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::fs::{FallocateFlags, Mode, OFlags, StatVfsMountFlags, fallocate, open, statvfs};
use vde_status::Crossing;

const MEGABYTE: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Kind {
    SharedMemory,
    Temporary,
    Disk,
    GraphicsMemory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: Kind,
    pub at: PathBuf,
    pub left: u64,
    device: u64,
    least: u64,
    is_full: bool,
    is_quota_used_up: bool,
}

#[derive(Debug, Default)]
pub struct Places(Vec<Place>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Measured {
    left: u64,
    whole: u64,
    has_names_left: bool,
}

impl Kind {
    pub const fn is_sure_at_once(self) -> bool {
        !matches!(self, Self::GraphicsMemory)
    }

    const fn most_kept_free(self) -> u64 {
        match self {
            Self::Disk => 256 * MEGABYTE,
            _ => 64 * MEGABYTE,
        }
    }
}

impl Place {
    pub const fn at(kind: Kind, at: PathBuf, device: u64) -> Self {
        Self {
            kind,
            at,
            left: u64::MAX,
            device,
            least: 0,
            is_full: false,
            is_quota_used_up: false,
        }
    }

    fn is_measured(&mut self, measured: Measured) {
        let least = (measured.whole / 100).min(self.kind.most_kept_free());
        let wanted = if self.is_full { least * 2 } else { least };

        self.left = measured.left;
        self.least = least;
        self.is_full = measured.left < wanted || !measured.has_names_left;
    }

    const fn is_out_of_room(&self) -> bool {
        self.is_full || self.is_quota_used_up
    }
}

impl Places {
    pub fn here() -> Self {
        let shared_memory = [(Kind::SharedMemory, Some(PathBuf::from("/dev/shm")))];
        let disks = [
            (Kind::Disk, env::home_dir()),
            (Kind::Disk, Some(PathBuf::from("/"))),
        ];
        let temporary = [
            (Kind::Temporary, Some(env::temp_dir())),
            (
                Kind::Temporary,
                env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
            ),
        ];

        let all = shared_memory.into_iter().chain(disks).chain(temporary);

        Self::among(
            all.filter_map(|(kind, at)| Some((kind, at?)))
                .filter_map(|(kind, at)| {
                    let device = fs::metadata(&at).ok()?.dev();

                    Some(Place::at(kind, at, device))
                }),
        )
    }

    fn among(all: impl Iterator<Item = Place>) -> Self {
        let mut places: Vec<Place> = Vec::new();

        for place in all {
            if !places.iter().any(|known| known.device == place.device) {
                places.push(place);
            }
        }

        Self(places)
    }

    pub fn are_measured(&mut self) {
        for place in &mut self.0 {
            if let Some(measured) = measured(&place.at) {
                place.is_measured(measured);
            }

            if place.is_quota_used_up {
                place.is_quota_used_up = !takes_a_little_more(&place.at);
            }
        }
    }

    pub fn hear_of_quotas(&mut self, crossings: &[Crossing]) {
        for crossing in crossings {
            for place in &mut self.0 {
                if place.device == crossing.device {
                    place.is_quota_used_up = crossing.is_used_up;
                }
            }
        }
    }

    pub fn full(&self) -> Vec<Kind> {
        let mut kinds: Vec<Kind> = Vec::new();

        for place in self.0.iter().filter(|place| place.is_out_of_room()) {
            if !kinds.contains(&place.kind) {
                kinds.push(place.kind);
            }
        }

        kinds
    }

    pub fn full_one(&self, kind: Kind) -> Option<&Place> {
        self.0
            .iter()
            .find(|place| place.kind == kind && place.is_out_of_room())
    }

    pub fn is_any_full(&self) -> bool {
        self.0.iter().any(Place::is_out_of_room)
    }

    pub fn is_little_left(&self) -> bool {
        const LITTLE: u64 = 10;

        self.0
            .iter()
            .any(|place| place.left < place.least.saturating_mul(LITTLE))
    }
}

fn measured(at: &Path) -> Option<Measured> {
    let told = statvfs(at).ok()?;
    let is_read_only = told.f_flag.contains(StatVfsMountFlags::RDONLY);

    (!is_read_only && told.f_blocks > 0).then(|| Measured {
        left: told.f_bavail.saturating_mul(told.f_frsize),
        whole: told.f_blocks.saturating_mul(told.f_frsize),
        has_names_left: told.f_files == 0 || told.f_favail > 0,
    })
}

fn takes_a_little_more(folder: &Path) -> bool {
    const A_LITTLE: u64 = 16 * MEGABYTE;

    let nameless = OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC;

    open(folder, nameless, Mode::RUSR | Mode::WUSR)
        .and_then(|file| fallocate(file, FallocateFlags::empty(), 0, A_LITTLE))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use std::{env, path::PathBuf};

    use vde_status::Crossing;

    use super::{Kind, MEGABYTE, Measured, Place, Places};

    const SHARED: u64 = 7;
    const HOME: u64 = 8;

    fn places() -> Places {
        Places::among(
            [
                (Kind::SharedMemory, "/dev/shm", SHARED),
                (Kind::Disk, "/home/me", HOME),
                (Kind::Disk, "/", HOME),
            ]
            .into_iter()
            .map(|(kind, at, device)| Place::at(kind, PathBuf::from(at), device)),
        )
    }

    const fn with_left(left: u64) -> Measured {
        Measured {
            left,
            whole: 16_000 * MEGABYTE,
            has_names_left: true,
        }
    }

    #[test]
    fn folders_of_one_file_system_are_one_place() {
        assert_eq!(places().0.len(), 2);
        assert_eq!(places().full(), []);
    }

    #[test]
    fn a_place_is_full_shortly_before_nothing_is_left_and_until_there_is_twice_as_much() {
        let mut places = places();

        let shared = &mut places.0[0];

        shared.is_measured(with_left(80 * MEGABYTE));

        assert!(!shared.is_out_of_room());

        shared.is_measured(with_left(60 * MEGABYTE));

        assert!(shared.is_out_of_room());

        shared.is_measured(with_left(80 * MEGABYTE));

        assert!(shared.is_out_of_room());

        shared.is_measured(with_left(200 * MEGABYTE));

        assert!(!shared.is_out_of_room());
        assert!(places.is_little_left());
    }

    #[test]
    fn a_place_that_takes_no_more_files_is_full_however_much_is_left() {
        let mut places = places();

        places.0[1].is_measured(Measured {
            has_names_left: false,
            ..with_left(9_000 * MEGABYTE)
        });

        assert_eq!(places.full(), [Kind::Disk]);
    }

    #[test]
    fn a_quota_that_is_used_up_fills_its_place_though_others_have_room_there() {
        let mut places = places();
        let crossed = |is_used_up| {
            [Crossing {
                device: SHARED,
                is_used_up,
            }]
        };

        places.0[0].is_measured(with_left(9_000 * MEGABYTE));
        places.hear_of_quotas(&crossed(true));

        assert_eq!(places.full(), [Kind::SharedMemory]);
        assert!(places.is_any_full());

        places.hear_of_quotas(&crossed(false));

        assert_eq!(places.full(), []);
    }

    #[test]
    fn a_quota_nobody_says_has_room_again_is_tried_and_found_to_have_some() {
        let after_a_look_at = |folder: PathBuf| {
            let place = Place::at(Kind::Temporary, folder, SHARED);
            let mut places = Places::among(std::iter::once(place));

            places.hear_of_quotas(&[Crossing {
                device: SHARED,
                is_used_up: true,
            }]);
            places.are_measured();
            places.full()
        };

        assert_eq!(after_a_look_at(env::temp_dir()), []);
        assert_eq!(
            after_a_look_at(PathBuf::from("/nowhere")),
            [Kind::Temporary]
        );
    }
}
