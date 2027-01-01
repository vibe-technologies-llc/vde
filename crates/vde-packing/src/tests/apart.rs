use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use vde_apart::{Handed, Pourer, poured_shut_in};

use super::{Heard as Watched, everything_below};
use crate::{
    Error, Limits, Reading, Result, Unpacked, Why,
    apart::{Heard, Told, framed},
    scratch::Scratch,
    tar::{Sparse, SparseExtent},
    tree::PIECE,
    unpacking::unpacked_by,
    whole::Whole,
};

const HELD_IN_THE_ARCHIVE: &[u8] = b"zero one two three";

static STAND_IN: Pourer = Pourer {
    asked: "--stands-in",
    prepares: || {},
    pours: stands_in,
    patience: Duration::from_millis(500),
};

#[derive(Default)]
struct Script {
    sent: Vec<u8>,
    then_hangs: bool,
}

impl Script {
    fn says(mut self, told: Told) -> Self {
        framed(&mut self.sent, &told);
        self
    }

    fn pours(mut self, bytes: &[u8]) -> Self {
        self = self.says(Told::Bytes(u32::try_from(bytes.len()).unwrap()));
        self.sent.extend_from_slice(bytes);
        self
    }

    fn file(self, place: &str, bytes: &[u8]) -> Self {
        self.says(Told::File {
            place: place.into(),
            changed: None,
            runs: false,
        })
        .pours(bytes)
        .says(Told::Ends)
    }

    fn lent(self, at: u64, length: u64) -> Self {
        self.says(Told::File {
            place: "lent".into(),
            changed: None,
            runs: false,
        })
        .says(Told::Within { at, length })
        .says(Told::Ends)
    }

    fn link(self, place: &str, target: &str) -> Self {
        self.says(Told::Link {
            place: place.into(),
            target: target.into(),
            changed: None,
        })
    }

    fn sparse(self, real_size: u64, extents: &[(u64, u64)], bytes: &[u8]) -> Self {
        let extents = extents
            .iter()
            .map(|&(offset, length)| SparseExtent { offset, length })
            .collect();

        self.says(Told::Sparse {
            place: "holes".into(),
            changed: None,
            runs: false,
            sparse: Sparse { real_size, extents },
        })
        .pours(bytes)
        .says(Told::Ends)
    }

    fn unpacked(&self, scratch: &Scratch, reading: &Reading) -> Result<Unpacked> {
        self.unpacked_where_asked_for(scratch, reading, None)
    }

    fn unpacked_where_asked_for(
        &self,
        scratch: &Scratch,
        reading: &Reading,
        chosen: Option<&[PathBuf]>,
    ) -> Result<Unpacked> {
        let archive = scratch.written("said.bin", HELD_IN_THE_ARCHIVE);
        let into = scratch.at("out");
        let said = postcard::to_stdvec(&(&self.sent, self.then_hangs)).unwrap();
        let files = [File::open(&archive).unwrap()];

        let asks = || {
            let poured = poured_shut_in(&STAND_IN, &files, None, &said).unwrap();

            Ok(
                Heard::over(poured, &archive, Path::new(""), reading.watching)
                    .lending(Whole::at(&archive).unwrap()),
            )
        };

        unpacked_by(asks, &archive, &into, reading, chosen)
    }
}

fn stands_in(handed: Handed) -> io::Result<()> {
    let Handed {
        said,
        mut fed,
        mut out,
        ..
    } = handed;
    let (sent, then_hangs): (Vec<u8>, bool) =
        postcard::from_bytes(&said).map_err(io::Error::other)?;

    out.write_all(&sent)?;

    if then_hangs {
        fed.read_exact(&mut [0])?;
    }

    Ok(())
}

fn refused(script: &Script, limits: Limits) -> Error {
    let scratch = Scratch::new("stand-in");
    let reading = Reading {
        limits,
        ..Reading::default()
    };

    let error = script.unpacked(&scratch, &reading).unwrap_err();
    let left: Vec<_> = everything_below(&scratch.at(".")).into_keys().collect();

    assert_eq!(left, [PathBuf::from("said.bin")], "{error}");
    error
}

#[test]
fn a_reader_that_keeps_to_the_rules_makes_what_it_says() {
    let scratch = Scratch::new("stand-in-good");
    let script = Script::default()
        .says(Told::Folder {
            place: "folder".into(),
            changed: None,
        })
        .file("folder/a", b"hello")
        .sparse(10, &[(2, 3)], b"abc")
        .says(Told::Done(0));

    script.unpacked(&scratch, &Reading::default()).unwrap();

    assert_eq!(fs::read(scratch.at("out/folder/a")).unwrap(), b"hello");
    assert_eq!(
        fs::read(scratch.at("out/holes")).unwrap(),
        b"\0\0abc\0\0\0\0\0"
    );
}

#[test]
fn a_name_that_would_leave_the_folder_or_is_not_clean_is_refused_whoever_says_it() {
    for place in ["../x", "a/../../x", "/etc/passwd", "a//b", "a/./b", "", "."] {
        let file = Script::default().file(place, b"x").says(Told::Done(0));
        let link = Script::default().link(place, "a").says(Told::Done(0));
        let hard_link = Script::default()
            .file("a", b"x")
            .says(Told::HardLink {
                place: "b".into(),
                target: Some(place.into()),
            })
            .says(Told::Done(0));

        for script in [file, link, hard_link] {
            let error = refused(&script, Limits::default());

            assert!(
                matches!(error, Error::UnsafeName { .. }),
                "{place:?}: {error:?}"
            );
        }
    }
}

#[test]
fn links_and_hard_links_that_a_reader_names_do_not_lead_out() {
    let scratch = Scratch::new("stand-in-links");
    let outside = scratch.written("outside", b"kept");
    let script = Script::default()
        .link("away", scratch.at("outside").to_str().unwrap())
        .link("up", "..")
        .link("through", "up/outside")
        .says(Told::HardLink {
            place: "hard".into(),
            target: Some("outside".into()),
        })
        .says(Told::Done(0));

    let unpacked = script.unpacked(&scratch, &Reading::default()).unwrap();
    let left_out: Vec<Why> = unpacked.left_out.iter().map(|left| left.why).collect();

    assert_eq!(
        left_out,
        [
            Why::HardLinkOutside,
            Why::LinkOutside,
            Why::LinkOutside,
            Why::LinkOutside
        ]
    );
    assert_eq!(fs::read(&outside).unwrap(), b"kept");
    assert!(everything_below(&scratch.at("out")).is_empty());
}

#[test]
fn sizes_that_lie_are_caught() {
    let too_large = u32::try_from(PIECE + 1).unwrap();
    let lies = [
        Script::default().sparse(2, &[(0, 3)], b"abc"),
        Script::default().sparse(9, &[(3, 3), (0, 3)], b"abcdef"),
        Script::default().sparse(9, &[(0, u64::MAX), (1, 2)], b"ab"),
        Script::default().sparse(9, &[(0, 3)], b"ab"),
        Script::default().sparse(9, &[(0, 3)], b"abcd"),
        Script::default()
            .says(Told::File {
                place: "a".into(),
                changed: None,
                runs: false,
            })
            .says(Told::Bytes(too_large)),
        Script::default()
            .says(Told::File {
                place: "a".into(),
                changed: None,
                runs: false,
            })
            .says(Told::Bytes(0)),
    ];

    for (number, script) in lies.into_iter().enumerate() {
        let error = refused(&script.says(Told::Done(0)), Limits::default());

        assert!(
            matches!(error, Error::ReaderGarbled { .. }),
            "{number}: {error:?}"
        );
    }
}

#[test]
fn what_lies_in_the_archive_as_it_is_is_copied_out_of_it_and_nothing_beyond_its_end() {
    let scratch = Scratch::new("stand-in-lent");
    let reading = Reading::default();

    Script::default()
        .lent(5, 7)
        .says(Told::Done(0))
        .unpacked(&scratch, &reading)
        .unwrap();

    assert_eq!(fs::read(scratch.at("out/lent")).unwrap(), b"one two");

    let whole = HELD_IN_THE_ARCHIVE.len() as u64;

    for (at, length) in [(0, whole + 1), (whole, 1), (3, 0), (u64::MAX, 2)] {
        let error = refused(&Script::default().lent(at, length), Limits::default());

        assert!(
            matches!(error, Error::ReaderGarbled { .. }),
            "{at} {length} {error:?}"
        );
    }
}

#[test]
fn a_reader_that_goes_on_without_end_is_held_to_the_limits() {
    let mut script = Script::default();

    for number in 0..20 {
        script = script.file(&number.to_string(), b"x");
    }

    let few = Limits {
        most_entries: 10,
        ..Limits::default()
    };
    let full = Limits {
        keeps_free: u64::MAX,
        free_share: 1,
        ..Limits::default()
    };

    assert!(matches!(refused(&script, few), Error::TooMany { .. }));
    assert!(matches!(refused(&script, full), Error::NoRoom { .. }));
}

#[test]
fn a_reader_that_says_nonsense_is_not_believed() {
    let nonsense = [
        Script {
            sent: vec![0xff; 64],
            then_hangs: false,
        },
        Script {
            sent: [&16_u32.to_le_bytes()[..], &[0xee; 16]].concat(),
            then_hangs: false,
        },
        Script::default().says(Told::Wants),
        Script::default().says(Told::Begins),
        Script::default().pours(b"unasked"),
        Script::default().says(Told::Ends),
    ];

    for script in nonsense {
        let error = refused(&script, Limits::default());

        assert!(matches!(error, Error::ReaderGarbled { .. }), "{error:?}");
    }
}

#[test]
fn only_what_was_asked_for_is_taken_from_a_reader() {
    let scratch = Scratch::new("stand-in-chosen");
    let script = Script::default()
        .file("wanted/a", b"a")
        .file("more", b"b")
        .says(Told::Done(0));
    let chosen = [PathBuf::from("wanted")];

    let error = script
        .unpacked_where_asked_for(&scratch, &Reading::default(), Some(&chosen))
        .unwrap_err();

    assert!(matches!(error, Error::ReaderGarbled { .. }), "{error:?}");
    assert!(!scratch.at("out").exists());
}

#[test]
fn a_reader_that_ends_early_leaves_nothing_that_looks_whole() {
    let mid_file = Script::default().says(Told::File {
        place: "a".into(),
        changed: None,
        runs: false,
    });
    let mid_piece = Script {
        sent: [mid_file.sent.clone(), {
            let mut cut = Script::default().pours(b"whole piece").sent;

            cut.truncate(cut.len() - 4);
            cut
        }]
        .concat(),
        then_hangs: false,
    };
    let not_done = Script::default().file("a", b"all of it");

    for script in [Script::default(), mid_file, mid_piece, not_done] {
        let error = refused(&script, Limits::default());

        assert!(matches!(error, Error::ReaderEnded { .. }), "{error:?}");
    }
}

#[test]
fn a_reader_that_hangs_is_given_up_or_stopped() {
    let hangs = Script {
        then_hangs: true,
        ..Script::default().says(Told::File {
            place: "a".into(),
            changed: None,
            runs: false,
        })
    };

    let began = Instant::now();
    let error = refused(&hangs, Limits::default());

    assert!(matches!(error, Error::ReaderSilent { .. }), "{error:?}");
    assert!(began.elapsed() >= STAND_IN.patience);

    let scratch = Scratch::new("stand-in-stopped");
    let watched = Watched::default();
    let reading = Reading {
        watching: &watched,
        ..Reading::default()
    };

    watched.is_stopped.store(true, Ordering::Relaxed);

    assert!(matches!(
        hangs.unpacked(&scratch, &reading),
        Err(Error::Stopped)
    ));
    assert!(!scratch.at("out").exists());
}
