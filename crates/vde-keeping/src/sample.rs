use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

use rustix::fs::OFlags;

use crate::{
    error::{Error, Result},
    ids::SnapshotId,
    keys::{Keys, PieceKind},
    listing::{Node, Sort, Span},
    pieces::{Depth, Pieces},
    records::SnapshotData,
    sealed::Sealed,
    store::Store,
};

#[derive(Clone, Debug)]
pub struct SampleCheck {
    pub snapshot_id: SnapshotId,
    pub source_root: PathBuf,
    pub sample_count: usize,
    pub seed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleOutcome {
    Matched,
    OriginalChangedOrMissing,
    ContentMismatch { first_diff_offset: u64 },
    DamagedInStore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleResult {
    pub path: PathBuf,
    pub outcome: SampleOutcome,
}

struct Chance(u64);

impl Chance {
    const fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);

        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);

        mixed ^ (mixed >> 31)
    }
}

pub fn samples<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    pieces: &Pieces<'_, S>,
    sample: &SampleCheck,
) -> Result<Vec<SampleResult>> {
    let snapshot =
        SnapshotData::got(store, keys, sample.snapshot_id).map_err(|error| match error {
            Error::ObjectNotFound { .. } => Error::MissingSnapshot {
                snapshot_id: sample.snapshot_id,
            },
            error => error,
        })?;

    drawn(pieces, &snapshot.top, sample)?
        .into_iter()
        .map(|(path, node)| {
            let outcome = compared(pieces, &sample.source_root.join(&path), &node)?;

            Ok(SampleResult { path, outcome })
        })
        .collect()
}

fn drawn<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    top: &Node,
    sample: &SampleCheck,
) -> Result<Vec<(PathBuf, Node)>> {
    let mut chance = Chance(sample.seed);
    let mut drawn = Vec::new();
    let mut seen = 0;
    let mut waiting = vec![(Depth::default(), PathBuf::new(), top.clone())];

    while let Some((depth, path, node)) = waiting.pop() {
        match &node.sort {
            Sort::Folder { listing } => {
                let read = depth
                    .below(listing)
                    .and_then(|below| Ok((below, pieces.listing(listing)?)));

                match read {
                    Ok((below, nodes)) => waiting.extend(nodes.into_iter().map(|node| {
                        let path = path.join(OsStr::from_bytes(&node.name));

                        (below, path, node)
                    })),

                    Err(error) if error.is_of_the_contents() => {}
                    Err(error) => return Err(error),
                }
            }

            Sort::File { .. } => {
                seen += 1;

                if drawn.len() < sample.sample_count {
                    drawn.push((path, node));
                } else if let Ok(at) = usize::try_from(chance.next() % seen)
                    && let Some(place) = drawn.get_mut(at)
                {
                    *place = (path, node);
                }
            }

            _ => {}
        }
    }

    Ok(drawn)
}

fn compared<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    original: &Path,
    node: &Node,
) -> Result<SampleOutcome> {
    let Sort::File { size, spans, .. } = &node.sort else {
        return Ok(SampleOutcome::OriginalChangedOrMissing);
    };

    let is_as_it_was = || {
        fs::symlink_metadata(original).is_ok_and(|now| {
            now.is_file()
                && now.len() == *size
                && (now.mtime(), now.mtime_nsec()) == (node.mtime.sec, i64::from(node.mtime.nsec))
                && node.is_settled()
        })
    };
    let Some(mut file) = opened(original).filter(|_| is_as_it_was()) else {
        return Ok(SampleOutcome::OriginalChangedOrMissing);
    };
    let mut at = 0;

    for span in spans {
        let kept = match span {
            Span::Piece(piece) => match pieces.piece(PieceKind::Data, *piece) {
                Ok(plain) => Some(plain),

                Err(error) if error.is_of_the_contents() => {
                    return Ok(SampleOutcome::DamagedInStore);
                }

                Err(error) => return Err(error),
            },
            Span::Hole { .. } => None,
        };

        match first_difference(&mut file, kept.as_deref(), span.len()) {
            Ok(None) => at += span.len(),

            Ok(Some(within)) if is_as_it_was() => {
                return Ok(SampleOutcome::ContentMismatch {
                    first_diff_offset: at + within,
                });
            }

            _ => return Ok(SampleOutcome::OriginalChangedOrMissing),
        }
    }

    Ok(SampleOutcome::Matched)
}

fn opened(original: &Path) -> Option<File> {
    let careful = OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::NOCTTY;

    File::options()
        .read(true)
        .custom_flags(careful.bits() as i32)
        .open(original)
        .ok()
}

fn first_difference(file: &mut File, kept: Option<&[u8]>, len: u64) -> io::Result<Option<u64>> {
    const AT_ONCE: u64 = 256 << 10;

    let mut buffer = vec![0; len.min(AT_ONCE) as usize];
    let mut at = 0;

    while at < len {
        let part = (len - at).min(AT_ONCE) as usize;
        let read = &mut buffer[..part];

        file.read_exact(read)?;

        let differs = kept.map_or_else(
            || read.iter().position(|&byte| byte != 0),
            |kept| {
                read.iter()
                    .zip(&kept[at as usize..])
                    .position(|(one, other)| one != other)
            },
        );

        if let Some(within) = differs {
            return Ok(Some(at + within as u64));
        }

        at += part as u64;
    }

    Ok(None)
}
