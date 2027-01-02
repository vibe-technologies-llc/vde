use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use super::{
    Destination, Fault, Given, Giving, HeardGiving, IntoFolder, Item, ItemKind, Landing, Reached,
    Reading, Source, Taking, Took, frames::CarryFrame, gathered,
};
use crate::{
    TransferId,
    coding::Few,
    scratch::Scratch,
    words::{FileOffer, Offering, StopReason},
};

struct Made {
    lies: bool,
}

struct Pattern {
    size: u64,
    lies: bool,
}

const TRANSFER: TransferId = TransferId::new([7; 16]);

impl Source for Made {
    fn open(&mut self, _: u32, item: &Item) -> io::Result<Box<dyn Reading>> {
        Ok(Box::new(Pattern {
            size: item.size(),
            lies: self.lies,
        }))
    }
}

impl Reading for Pattern {
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize> {
        let end = if self.lies { self.size / 2 } else { self.size };
        let length = usize::try_from(end.saturating_sub(at))
            .unwrap()
            .min(into.len());

        for (place, byte) in into[..length].iter_mut().enumerate() {
            *byte = pattern(at + place as u64);
        }

        Ok(length)
    }
}

const fn pattern(at: u64) -> u8 {
    (at ^ at >> 8 ^ at >> 16) as u8
}

fn file(path: &[&str], size: u64) -> Item {
    Item {
        path: path.iter().map(|name| (*name).to_owned()).collect(),
        kind: ItemKind::File { size },
        modified: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
    }
}

fn folder(path: &[&str]) -> Item {
    Item {
        kind: ItemKind::Folder,
        ..file(path, 0)
    }
}

fn offering(items: &[Item]) -> Offering {
    Offering {
        transfer: TRANSFER,
        offered_as: FileOffer::Files,
        count: items.len() as u32,
        bytes: items.iter().map(Item::size).sum(),
        names: Few::default(),
    }
}

fn giving(items: &[Item]) -> Giving {
    Giving::new(items.to_vec(), Box::new(Made { lies: false }))
}

fn taking(items: &[Item], into: &Path) -> Taking {
    Taking::new(&offering(items), Box::new(IntoFolder::new(into, TRANSFER)))
}

fn carried(
    giving: &mut Giving,
    taking: &mut Taking,
    mut frames_until_cut: usize,
) -> Result<Option<Vec<String>>, Fault> {
    let mut frame = Vec::new();

    giving.line_is_gone();
    giving.heard(&taking.begin()?)?;

    while frames_until_cut > 0 {
        frames_until_cut -= 1;

        if giving.next(&mut frame)? == Given::Nothing {
            return Ok(None);
        }

        match taking.heard(&frame)? {
            Took::Nothing => {}

            Took::Piece => {
                giving.heard(&taking.kept_frame())?;
            }

            Took::Again(frame) => {
                giving.heard(&frame)?;
            }

            Took::All { names } => {
                assert_eq!(
                    giving.heard(&CarryFrame::AllKept.written())?,
                    HeardGiving::AllKept
                );

                return Ok(Some(names));
            }

            Took::Stopped(why) => panic!("stopped: {why:?}"),
        }
    }

    Ok(None)
}

fn is_whole(path: &Path, size: u64) -> bool {
    let bytes = fs::read(path).unwrap();

    bytes.len() as u64 == size
        && bytes
            .iter()
            .enumerate()
            .all(|(at, byte)| *byte == pattern(at as u64))
}

fn below(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();

    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();

        if path.is_dir() {
            all.extend(below(&path));
        }

        all.push(path);
    }

    all.sort();
    all
}

#[test]
fn files_and_folders_arrive_as_they_were() {
    let scratch = Scratch::new();
    let items = [
        file(&["photo.jpg"], 300_000),
        folder(&["holiday"]),
        file(&["holiday", "one.txt"], 0),
        folder(&["holiday", "empty"]),
        file(&["holiday", "two", "deep.bin"], 65_518),
    ];
    let mut giving = giving(&items);

    let mut taking = taking(&items, scratch.path());

    let names = carried(&mut giving, &mut taking, usize::MAX).unwrap();

    assert_eq!(
        names,
        Some(vec!["holiday".to_owned(), "photo.jpg".to_owned()])
    );
    assert!(is_whole(&scratch.join("photo.jpg"), 300_000));
    assert!(is_whole(&scratch.join("holiday/two/deep.bin"), 65_518));
    assert!(is_whole(&scratch.join("holiday/one.txt"), 0));
    assert!(scratch.join("holiday/empty").is_dir());
    assert_eq!(below(scratch.path()).len(), 6);
    assert_eq!(taking.kept(), giving.kept());

    let modified = fs::metadata(scratch.join("photo.jpg"))
        .unwrap()
        .modified()
        .unwrap();

    assert_eq!(Some(modified), items[0].modified);
}

#[test]
fn a_sending_that_is_cut_after_every_single_frame_goes_on_where_it_was() {
    let items = [
        file(&["a"], 200_000),
        folder(&["b"]),
        file(&["b", "c"], 70_000),
        file(&["d"], 0),
    ];

    for begins_anew in [false, true] {
        let scratch = Scratch::new();
        let mut giving_side = giving(&items);
        let mut taking_side = taking(&items, scratch.path());
        let mut rounds = 0;

        let names = loop {
            rounds += 1;

            assert!(rounds < 100, "it gets nowhere");

            if let Some(names) = carried(&mut giving_side, &mut taking_side, 2).unwrap() {
                break names;
            }

            if begins_anew {
                giving_side = giving(&items);
                taking_side = taking(&items, scratch.path());
            }
        };

        assert_eq!(names, ["a", "b", "d"]);
        assert!(is_whole(&scratch.join("a"), 200_000));
        assert!(is_whole(&scratch.join("b/c"), 70_000));
        assert_eq!(below(scratch.path()).len(), 4);
    }
}

#[test]
fn a_large_file_goes_on_from_a_mark_and_is_whole() {
    let size = 60 << 20;
    let scratch = Scratch::new();
    let items = [file(&["film.mkv"], size)];
    let mut giving = giving(&items);

    let mut taking = taking(&items, scratch.path());

    for frames in [300, 1, 280, 77] {
        assert_eq!(carried(&mut giving, &mut taking, frames).unwrap(), None);
    }

    assert!(
        carried(&mut giving, &mut taking, usize::MAX)
            .unwrap()
            .is_some()
    );
    assert!(is_whole(&scratch.join("film.mkv"), size));
}

#[test]
fn a_name_that_is_taken_gets_a_number_and_nothing_is_written_over() {
    let scratch = Scratch::new();
    let items = [file(&["a.txt"], 3)];

    fs::write(scratch.join("a.txt"), "mine").unwrap();
    fs::write(scratch.join("a (2).txt"), "mine too").unwrap();

    let names = carried(
        &mut giving(&items),
        &mut taking(&items, scratch.path()),
        usize::MAX,
    )
    .unwrap();

    assert_eq!(names, Some(vec!["a (3).txt".to_owned()]));
    assert_eq!(fs::read(scratch.join("a.txt")).unwrap(), b"mine");
}

#[test]
fn names_that_lead_elsewhere_stay_below_the_folder() {
    let scratch = Scratch::new();
    let inside = scratch.join("inside");
    let items = [
        file(&["..", "..", "up"], 3),
        file(&["/etc/passwd"], 3),
        file(&["a", "..", "b"], 3),
        file(&["."], 3),
        file(&[""], 3),
        file(&["x\0y/../z"], 3),
    ];

    let names = carried(
        &mut giving(&items),
        &mut taking(&items, &inside),
        usize::MAX,
    )
    .unwrap()
    .unwrap();

    for name in names {
        assert!(inside.join(&name).exists(), "{name}");
    }

    assert!(
        below(scratch.path())
            .iter()
            .all(|path| path.starts_with(&inside))
    );
    assert_eq!(
        below(&inside).iter().filter(|path| path.is_file()).count(),
        items.len()
    );
}

#[test]
fn a_file_that_shrinks_while_it_is_sent_ends_the_sending() {
    let scratch = Scratch::new();
    let items = [file(&["log"], 400_000)];
    let mut giving = Giving::new(items.to_vec(), Box::new(Made { lies: true }));

    assert!(matches!(
        carried(&mut giving, &mut taking(&items, scratch.path()), usize::MAX),
        Err(Fault::Changed { index: 0 })
    ));
}

#[test]
fn a_spoilt_file_is_asked_for_again_and_given_up_after_a_few_times() {
    let scratch = Scratch::new();
    let items = [file(&["a"], 3)];

    let mut taking = taking(&items, scratch.path());

    taking.begin().unwrap();

    let begins = CarryFrame::Begins {
        index: 0,
        item: items[0].clone(),
        from: 0,
    }
    .written();

    for round in 0..3 {
        taking.heard(&begins).unwrap();
        taking.heard(&CarryFrame::Piece(b"abc").written()).unwrap();

        let heard = taking.heard(&CarryFrame::Ends([0; 32]).written());

        if round < 2 {
            assert_eq!(
                heard.unwrap(),
                Took::Again(CarryFrame::From(Reached::default()).written())
            );
            assert_eq!(
                taking.heard(&CarryFrame::Piece(b"late").written()).unwrap(),
                Took::Nothing
            );
        } else {
            assert!(matches!(heard, Err(Fault::Spoilt { index: 0 })));
        }
    }
}

#[test]
fn nobody_can_write_more_than_was_offered() {
    let begun = |items: &[Item], said: Item| {
        let scratch = Scratch::new();
        let mut taking = taking(items, scratch.path());

        taking.begin().unwrap();

        let heard = taking.heard(
            &CarryFrame::Begins {
                index: 0,
                item: said,
                from: 0,
            }
            .written(),
        );

        (scratch, taking, heard)
    };
    let offered = [file(&["a"], 10)];

    let (_scratch, _, larger) = begun(&offered, file(&["a"], 11));

    assert!(matches!(larger, Err(Fault::NotAsOffered { .. })));

    let (_scratch, mut taking, as_offered) = begun(&offered, offered[0].clone());

    as_offered.unwrap();

    assert!(matches!(
        taking.heard(&CarryFrame::Piece(&[0; 11]).written()),
        Err(Fault::NotAsOffered { .. })
    ));

    let (_scratch, mut taking, _) = begun(&offered, offered[0].clone());

    taking.heard(&CarryFrame::Piece(&[0; 9]).written()).unwrap();

    assert!(matches!(
        taking.heard(&CarryFrame::Ends([0; 32]).written()),
        Err(Fault::NotAsOffered { .. })
    ));

    let (_scratch, mut taking, _) = begun(&offered, offered[0].clone());

    assert!(matches!(
        taking.heard(&CarryFrame::AllSent.written()),
        Err(Fault::NotAsOffered { .. })
    ));
}

#[test]
fn a_size_that_runs_over_the_largest_number_is_more_than_was_offered() {
    let items = [file(&["a"], 1), file(&["b"], 9)];
    let scratch = Scratch::new();

    let mut taking = taking(&items, scratch.path());

    taking.begin().unwrap();

    for frame in [
        CarryFrame::Begins {
            index: 0,
            item: items[0].clone(),
            from: 0,
        },
        CarryFrame::Piece(&[7]),
        CarryFrame::Ends(*blake3::hash(&[7]).as_bytes()),
    ] {
        taking.heard(&frame.written()).unwrap();
    }

    let larger = taking.heard(
        &CarryFrame::Begins {
            index: 1,
            item: file(&["b"], u64::MAX),
            from: 0,
        }
        .written(),
    );

    assert!(matches!(larger, Err(Fault::NotAsOffered { .. })));
}

#[test]
fn a_place_to_go_on_from_that_does_not_exist_is_refused() {
    let items = [file(&["a"], 10)];

    for reached in [
        Reached {
            index: 2,
            ..Reached::default()
        },
        Reached {
            offset: 11,
            ..Reached::default()
        },
        Reached {
            bytes: 11,
            ..Reached::default()
        },
    ] {
        assert!(matches!(
            giving(&items).heard(&CarryFrame::From(reached).written()),
            Err(Fault::NotAsOffered { .. })
        ));
    }
}

#[test]
fn whatever_comes_in_whatever_order_never_panics() {
    let items = [file(&["a"], 5), folder(&["b"])];
    let frames = [
        CarryFrame::Begins {
            index: 0,
            item: items[0].clone(),
            from: 0,
        },
        CarryFrame::Begins {
            index: 1,
            item: items[1].clone(),
            from: 0,
        },
        CarryFrame::Piece(b"ab"),
        CarryFrame::Ends([1; 32]),
        CarryFrame::AllSent,
        CarryFrame::From(Reached::default()),
        CarryFrame::Kept(Reached::default()),
        CarryFrame::AllKept,
        CarryFrame::Stop(StopReason::CalledOff),
        CarryFrame::Unknown(99),
    ]
    .map(|frame| frame.written());

    for first in &frames {
        for second in &frames {
            for third in &frames {
                let scratch = Scratch::new();
                let mut taking = taking(&items, scratch.path());
                let mut giving = giving(&items);

                taking.begin().unwrap();

                for frame in [first, second, third] {
                    for length in [frame.len(), frame.len() / 2] {
                        let _ = taking.heard(&frame[..length]);
                        let _ = giving.heard(&frame[..length]);
                        let _ = giving.next(&mut Vec::new());
                    }
                }
            }
        }
    }
}

#[test]
fn every_frame_is_read_back_as_it_was_written() {
    for frame in [
        CarryFrame::From(Reached {
            index: 3,
            offset: 1 << 40,
            bytes: 1 << 41,
        }),
        CarryFrame::Begins {
            index: 7,
            item: file(&["a", "b"], 12),
            from: 5,
        },
        CarryFrame::Begins {
            index: 7,
            item: folder(&["a"]),
            from: 0,
        },
        CarryFrame::Piece(b"bytes"),
        CarryFrame::Ends([9; 32]),
        CarryFrame::AllSent,
        CarryFrame::Kept(Reached::default()),
        CarryFrame::AllKept,
        CarryFrame::Stop(StopReason::Spoilt),
        CarryFrame::Still,
    ] {
        assert_eq!(CarryFrame::read(&frame.written()), Ok(frame));
    }
}

#[test]
fn what_lies_on_the_disk_is_gathered_with_its_folders_and_without_its_links() {
    let scratch = Scratch::new();

    fs::create_dir_all(scratch.join("album/inner")).unwrap();
    fs::write(scratch.join("album/b.txt"), "two").unwrap();
    fs::write(scratch.join("album/inner/c.txt"), "three").unwrap();
    fs::write(scratch.join("a.txt"), "one").unwrap();
    std::os::unix::fs::symlink("/", scratch.join("album/root")).unwrap();

    let (items, mut source) = gathered(&[scratch.join("a.txt"), scratch.join("album")]).unwrap();
    let paths: Vec<String> = items.iter().map(|item| item.path.join("/")).collect();

    assert_eq!(
        paths,
        [
            "a.txt",
            "album",
            "album/b.txt",
            "album/inner",
            "album/inner/c.txt"
        ]
    );

    let mut read = [0; 9];

    assert_eq!(
        source
            .open(4, &items[4])
            .unwrap()
            .read_at(0, &mut read)
            .unwrap(),
        5
    );

    fs::write(scratch.join("a.txt"), "changed").unwrap();

    assert!(source.open(0, &items[0]).is_err());
}

#[test]
fn what_is_abandoned_leaves_nothing_behind() {
    let scratch = Scratch::new();
    let items = [file(&["a"], 200_000)];

    let mut taking = taking(&items, scratch.path());

    carried(&mut giving(&items), &mut taking, 2).unwrap();

    assert!(!below(scratch.path()).is_empty());

    taking.abandon().unwrap();

    assert!(below(scratch.path()).is_empty());

    taking.abandon().unwrap();
}

#[test]
fn a_landing_that_is_read_back_holds_what_was_written() {
    let scratch = Scratch::new();
    let mut into = IntoFolder::new(scratch.path(), TRANSFER);

    into.reached().unwrap();

    let mut landing: Box<dyn Landing> = into.begin(0, &file(&["a"], 4)).unwrap();
    let mut read = [0; 8];

    landing.write_at(0, b"abcdef").unwrap();
    landing.cut_to(4).unwrap();

    assert_eq!(landing.read_at(0, &mut read).unwrap(), 4);
    assert_eq!(&read[..4], b"abcd");
}
