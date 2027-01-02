use std::{
    fs::File,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use vde_apart::held;

use crate::{
    Cut, Document, Goal, Job, Needle, Numbered, Tint, Trouble, Words,
    stand_ins::{LeadsTo, Made, Sheet, handbook},
};

struct Tried {
    document: Document,
    told: Receiver<Numbered>,
}

impl Tried {
    fn of(bytes: &[u8]) -> Self {
        Self::of_a_file(held(bytes).unwrap(), 2)
    }

    fn of_a_file(file: File, hands: u8) -> Self {
        let (tells, told) = channel();
        let document = Document::opened(file, hands, move |said| {
            let _ = tells.send(said);
        });

        Self { document, told }
    }

    fn hears<T>(&self, wanted: impl Fn(Numbered) -> Option<T>) -> T {
        let until = Instant::now() + Duration::from_secs(60);

        loop {
            let left = until.saturating_duration_since(Instant::now());
            let said = self.told.recv_timeout(left).expect("an answer");

            if let Some(found) = wanted(said) {
                return found;
            }
        }
    }

    fn sizes(&self) -> Vec<(f32, f32)> {
        self.hears(|said| match said {
            Numbered::Opened(opened) => Some(opened.sizes.clone()),
            _ => None,
        })
    }

    fn drawn(&self, cut: Cut) -> vde_core::Picture {
        self.document.wants(0, vec![Job::Draw(cut)]);
        self.hears(|said| match said {
            Numbered::Drawn(_, drawn, picture) if drawn == cut => Some(picture),
            _ => None,
        })
    }

    fn words(&self, page: u32) -> std::sync::Arc<Words> {
        self.document.wants(0, vec![Job::Words(page)]);
        self.hears(|said| match said {
            Numbered::Words(_, known, words) if known == page => Some(words),
            _ => None,
        })
    }
}

fn whole(page: u32, size: (u32, u32), tint: Tint) -> Cut {
    Cut {
        page,
        whole: size,
        from: (0, 0),
        size,
        tint,
    }
}

fn one_sheet(draws: impl FnOnce(&mut Sheet)) -> Made {
    let mut sheet = Sheet {
        size: (200.0, 100.0),
        ..Sheet::default()
    };

    draws(&mut sheet);
    Made {
        sheets: vec![sheet],
        ..Made::default()
    }
}

#[test]
fn a_page_is_drawn_in_pieces_that_fit_together_as_one() {
    let made = one_sheet(|sheet| {
        sheet.fills([0.0, 0.0, 100.0, 50.0], [1.0, 0.0, 0.0]);
        sheet.says(1, 30.0, (20.0, 80.0), "Across");
    });
    let tried = Tried::of(&made.written());

    assert_eq!(tried.sizes(), [(200.0, 100.0)]);

    let size = (400, 200);
    let drawn = tried.drawn(whole(0, size, Tint::AsWritten));
    let piece = Cut {
        from: (150, 90),
        size: (170, 70),
        ..whole(0, size, Tint::AsWritten)
    };
    let part = tried.drawn(piece);
    let cut = drawn.cut(vde_core::Rect::new(150, 90, 170, 70));

    let farthest = cut
        .bytes
        .iter()
        .zip(part.bytes.iter())
        .map(|(one, other)| one.abs_diff(*other))
        .max();

    assert_eq!(drawn.bytes[..4], [0, 0, 255, 255]);
    assert!(farthest <= Some(2), "{farthest:?}");
}

#[test]
fn the_words_of_a_page_are_heard_with_their_places() {
    let made = one_sheet(|sheet| {
        sheet.says(1, 10.0, (20.0, 30.0), "North quay");
        sheet.says(1, 10.0, (20.0, 50.0), "South");
        sheet.says(1, 10.0, (60.0, 50.0), "shore");
    });
    let words = Tried::of(&made.written()).words(0);

    assert_eq!(words.text(0, usize::MAX), "North quay\nSouth shore");

    let (from, to) = words.word_around((75.0, 47.0)).unwrap();

    assert_eq!(words.text(from, to), "shore");

    let (from, to) = words.line_around((25.0, 27.0)).unwrap();

    assert_eq!(words.text(from, to), "North quay");

    let bands = words.bands(0, words.letters.len());

    assert_eq!(bands.len(), 2, "{bands:?}");
    assert!((bands[0].left - 20.0).abs() < 1.0);
    assert!(bands[0].top > 19.0 && bands[0].bottom < 34.0, "{bands:?}");
}

#[test]
fn links_lead_to_pages_to_names_and_to_addresses_and_a_turned_page_turns_them_too() {
    let mut made = one_sheet(|sheet| {
        sheet.links = vec![
            ([10.0, 20.0, 60.0, 30.0], LeadsTo::Sheet(1, 40.0)),
            ([10.0, 40.0, 60.0, 50.0], LeadsTo::Named("last".to_owned())),
            (
                [10.0, 60.0, 60.0, 70.0],
                LeadsTo::Address("https://example.org/".to_owned()),
            ),
        ];
    });

    made.sheets.push(Sheet {
        turned: 90,
        ..made.sheets[0].clone()
    });

    let tried = Tried::of(&made.written());

    assert_eq!(tried.sizes(), [(200.0, 100.0), (100.0, 200.0)]);

    let links = &tried.words(0).links;
    let goals: Vec<&Goal> = links.iter().map(|link| &link.goal).collect();

    assert!(matches!(
        goals[0],
        Goal::Page {
            page: 1,
            top: Some(_)
        }
    ));
    assert!(matches!(
        goals[1],
        Goal::Page {
            page: 1,
            top: Some(_)
        }
    ));
    assert_eq!(goals[2], &Goal::Address("https://example.org/".to_owned()));
    assert!((links[0].spot.top - 20.0).abs() < 0.5);

    let turned = tried.words(1).links[0].spot;

    assert!((turned.left - 70.0).abs() < 0.5, "{turned:?}");
    assert!((turned.top - 10.0).abs() < 0.5, "{turned:?}");
}

#[test]
fn the_contents_keep_what_lies_in_what() {
    let tried = Tried::of(&handbook(30).written());
    let chapters = tried.hears(|said| match said {
        Numbered::Chapters(chapters) => Some(chapters),
        _ => None,
    });
    let depths: Vec<u16> = chapters.iter().map(|chapter| chapter.depth).collect();

    assert_eq!(depths, [0, 1, 1, 1, 0, 1, 1, 1, 0, 1, 1]);
    assert_eq!(chapters[0].title, "1. Arriving at the harbour");
    assert_eq!(chapters[4].page, Some(12));
    assert_eq!(chapters[4].top, Some(66.0));
}

#[test]
fn words_are_sought_through_every_page_from_the_one_in_sight_on() {
    let mut made = Made::default();

    for text in ["a harbour", "nothing", "Harbour and harbour"] {
        made.sheets
            .extend(one_sheet(|sheet| sheet.says(1, 10.0, (20.0, 30.0), text)).sheets);
    }

    let tried = Tried::of(&made.written());
    let needle = Needle {
        text: "harbour".to_owned(),
        ..Needle::default()
    };

    tried.document.seeks(7, needle, 2);

    let mut found: Vec<(u32, usize)> = (0..3)
        .map(|_| {
            tried.hears(|said| match said {
                Numbered::Found {
                    number: 7,
                    page,
                    hits,
                } => Some((page, hits.len())),
                _ => None,
            })
        })
        .collect();

    found.sort_unstable();

    assert_eq!(found, [(0, 1), (1, 0), (2, 2)]);
}

#[test]
fn a_locked_document_opens_with_its_password_alone() {
    let mut made = one_sheet(|sheet| sheet.says(1, 10.0, (20.0, 30.0), "Secret quay"));

    made.password = Some("lighthouse".to_owned());

    let tried = Tried::of(&made.written());
    let is_locked = || {
        tried.hears(|said| match said {
            Numbered::Locked => Some(true),
            Numbered::Opened(_) => Some(false),
            _ => None,
        })
    };

    assert!(is_locked());

    tried.document.unlock("lantern");

    assert!(is_locked());

    tried.document.unlock("lighthouse");

    assert!(!is_locked());
    assert_eq!(tried.words(0).text(0, usize::MAX), "Secret quay");
}

#[test]
fn what_is_no_document_says_so() {
    let trouble = |bytes: &[u8]| {
        Tried::of(bytes).hears(|said| match said {
            Numbered::Unreadable(trouble) => Some(trouble),
            _ => None,
        })
    };

    assert_eq!(trouble(b"no document at all"), Trouble::Damaged);
    assert_eq!(trouble(b""), Trouble::Damaged);
}

#[test]
fn a_dark_page_is_drawn_on_dark_paper() {
    let tint = Tint::Dark {
        paper: [30, 31, 32],
        ink: [220, 220, 220],
    };
    let tried = Tried::of(&one_sheet(|_| {}).written());

    assert_eq!(
        tried.drawn(whole(0, (20, 10), tint)).bytes[..4],
        [32, 31, 30, 255]
    );
}

#[test]
#[ignore = "measures, and says nothing of right or wrong"]
fn how_long_a_large_document_takes() {
    let bytes = match std::env::var_os("DOCUMENT") {
        Some(path) => std::fs::read(path).unwrap(),
        None => handbook(1000).written(),
    };
    let begun = Instant::now();
    let passed = || begun.elapsed().as_secs_f64() * 1000.0;
    let tried = Tried::of_a_file(held(&bytes).unwrap(), 4);
    let sizes = tried.sizes();

    println!(
        "{} KiB, {} pages opened in {:.1} ms",
        bytes.len() / 1024,
        sizes.len(),
        passed()
    );

    for (wide, name) in [(256, "small"), (1200, "fitted"), (2400, "sharp")] {
        let jobs: Vec<Job> = (0..sizes.len().min(40) as u32)
            .map(|page| {
                let (width, height) = sizes[page as usize];

                let tall = (height / width * wide as f32) as u32;

                Job::Draw(whole(page, (wide, tall.min(4096)), Tint::AsWritten))
            })
            .collect();
        let count = jobs.len();
        let from = passed();

        tried.document.wants(0, jobs);

        for place in 0..count {
            tried.hears(|said| matches!(said, Numbered::Drawn(..)).then_some(()));

            if place == 0 {
                println!("{name}: the first after {:.1} ms", passed() - from);
            }
        }

        println!("{name}: {:.2} ms a page", (passed() - from) / count as f64);
    }

    let from = passed();

    tried.document.seeks(
        1,
        Needle {
            text: "harbour".to_owned(),
            ..Needle::default()
        },
        0,
    );

    for _ in 0..sizes.len() {
        tried.hears(|said| matches!(said, Numbered::Found { .. }).then_some(()));
    }

    println!("sought through in {:.1} ms", passed() - from);
}
