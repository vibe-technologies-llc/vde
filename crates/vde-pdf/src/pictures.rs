use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers, Secret};
use vde_paged::stand_ins::handbook;
use vde_picture::write_a_png;
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    Offscreen,
    config::{PageColours, PageFit, PageLayout, Settings},
    render::Renderer,
    theme::Appearance,
};
use vde_words::Language;

use crate::{
    app::{Message, Reader, Side},
    paper::{Paper, State, Zoom},
    places::Lately,
    view,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/pdf");

struct Look<'a> {
    name: &'a str,
    settings: Settings,
    size: (u32, u32),
}

fn settings(appearance: Appearance, change: impl Fn(&mut Settings)) -> Settings {
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    change(&mut settings);
    settings
}

fn waits(window: &mut Offscreen<Reader>, until: impl Fn(&Paper) -> bool) {
    let latest = Instant::now() + Duration::from_secs(60);

    while !window.app().paper().is_some_and(&until) {
        assert!(Instant::now() < latest);

        std::thread::sleep(Duration::from_millis(1));
        window.hears_what_is_posted();
    }
}

fn window(renderer: &Renderer, look: &Look<'_>, path: Option<&PathBuf>) -> Offscreen<Reader> {
    let mut reader = Reader::opening(Vec::new());

    reader.places_at = None;

    let measure = Offscreen::<Reader>::measure_of(renderer, &look.settings);
    let mut window = Offscreen::of(reader, &look.settings, measure);

    window.is_sized(look.size.0, look.size.1);

    if let Some(path) = path {
        window.says(Message::ToOpen(vec![path.clone()]));
        waits(&mut window, |paper| {
            !matches!(paper.state, State::Reading)
                && (paper.contents.is_some() || !paper.is_ready())
        });
    }

    window
}

fn kept(renderer: &Renderer, look: &Look<'_>, window: &mut Offscreen<Reader>) {
    let pixels = window.pictured(renderer).unwrap();
    let into = Path::new(INTO).join(format!("{}.png", look.name));

    write_a_png(&pixels, File::create(into).unwrap()).unwrap();

    if let Some(raised) = window.pictured_raised(renderer).unwrap() {
        let into = Path::new(INTO).join(format!("{}-leaf.png", look.name));

        write_a_png(&raised, File::create(into).unwrap()).unwrap();
    }
}

fn is_drawn(paper: &Paper) -> bool {
    !paper.is_ready() || paper.has_all_it_needs()
}

#[test]
#[ignore = "needs a GPU and draws into target/look"]
fn what_the_reader_looks_like() {
    let folder = std::env::temp_dir().join("vde-pdf-pictures");
    let (book, letter) = (
        folder.join("Harbour handbook.pdf"),
        folder.join("Letter.pdf"),
    );
    let mut locked = handbook(1);

    locked.password = Some("lighthouse".to_owned());
    fs::create_dir_all(INTO).unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(&book, handbook(340).written()).unwrap();
    fs::write(&letter, locked.written()).unwrap();
    vde_words::settle(Some(Language::English));

    let renderer = Renderer::open_to_draw().unwrap();
    let with_the_side = |settings: &mut Settings| settings.pdf.shows_the_side = true;
    let (dark, light) = (Appearance::Dark, Appearance::Light);
    let size = (980, 860);

    let took =
        |name, settings, size, path: Option<&PathBuf>, does: &dyn Fn(&mut Offscreen<Reader>)| {
            let look = Look {
                name,
                settings,
                size,
            };
            let mut window = window(&renderer, &look, path);

            does(&mut window);

            if path.is_some() {
                waits(&mut window, is_drawn);
            }

            kept(&renderer, &look, &mut window);
        };
    let goes_to = |window: &mut Offscreen<Reader>, page: u32| {
        window.says(Message::PageTyped(page.to_string()));
        window.says(Message::GoThere);
    };

    took("1-dark", settings(dark, |_| {}), size, Some(&book), &|_| {});
    took(
        "2-light",
        settings(light, |_| {}),
        size,
        Some(&book),
        &|window| {
            goes_to(window, 3);
        },
    );
    took(
        "3-contents",
        settings(dark, with_the_side),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Unfolds(0));
            goes_to(window, 6);
        },
    );
    took(
        "4-contents-light",
        settings(light, with_the_side),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Unfolds(0));
            goes_to(window, 6);
        },
    );
    took(
        "5-thumbs",
        settings(dark, with_the_side),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Side(Side::Pages));
            goes_to(window, 30);
        },
    );
    took(
        "6-search",
        settings(dark, |_| {}),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Find);
            window.says(Message::Seek("harbour".to_owned()));
            waits(window, |paper| !paper.finding.is_seeking());
            window.says(Message::FindNext);
            waits(window, is_drawn);
        },
    );
    took(
        "7-search-light",
        settings(light, |_| {}),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Find);
            window.says(Message::Seek("harbour".to_owned()));
            waits(window, |paper| !paper.finding.is_seeking());
            window.says(Message::FindNext);
            waits(window, is_drawn);
        },
    );
    took(
        "8-narrow",
        settings(dark, with_the_side),
        (400, 640),
        Some(&book),
        &|window| {
            goes_to(window, 3);
        },
    );
    took(
        "9-narrow-search",
        settings(dark, |_| {}),
        (400, 640),
        Some(&book),
        &|window| {
            window.says(Message::Find);
            window.says(Message::Seek("harbour".to_owned()));
            waits(window, |paper| !paper.finding.is_seeking());
        },
    );
    took(
        "10-narrow-side",
        settings(dark, |_| {}),
        (400, 640),
        Some(&book),
        &|window| {
            window.raises_what_opens();
            window.raises(view::SIDE);
        },
    );
    took(
        "11-dark-pages",
        settings(dark, |settings| settings.pdf.colours = PageColours::Dark),
        size,
        Some(&book),
        &|window| goes_to(window, 3),
    );
    took(
        "12-two-pages",
        settings(dark, |settings| {
            settings.pdf.layout = PageLayout::TwoAfterTheCover;
            settings.pdf.fit = PageFit::Page;
        }),
        (1180, 820),
        Some(&book),
        &|window| {
            goes_to(window, 14);
            window.raises_what_opens();
            window.raises(view::LOOKS);
        },
    );
    took(
        "13-zoom",
        settings(dark, |_| {}),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Zoom(Zoom::At(2.0)));
            window.raises_what_opens();
            window.raises(view::ZOOMS);
        },
    );
    took(
        "14-go-to",
        settings(dark, |_| {}),
        size,
        Some(&book),
        &|window| {
            window.raises_what_opens();
            window.says(Message::GoTo);
        },
    );
    took(
        "15-locked",
        settings(dark, |_| {}),
        size,
        Some(&letter),
        &|window| {
            window.says(Message::Password(Secret::of("lantern")));
            window.says(Message::Unlock);
            waits(window, |paper| {
                matches!(
                    paper.state,
                    State::Locked {
                        was_wrong: true,
                        ..
                    }
                )
            });
        },
    );
    took(
        "20-dark-search",
        settings(dark, |settings| settings.pdf.colours = PageColours::Dark),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Find);
            window.says(Message::Seek("harbour".to_owned()));
            waits(window, |paper| !paper.finding.is_seeking());
        },
    );
    took(
        "16-chosen",
        settings(light, |_| {}),
        size,
        Some(&book),
        &|window| {
            waits(window, is_drawn);
            window.says(Message::SelectAll);
        },
    );
    took("17-start", settings(dark, |_| {}), size, None, &|window| {
        window.app_mut().big_icon = vde_programs::icon_of(own_icons::PDF, &Dress::default(), 96);
        window.app_mut().lately = ["Harbour handbook.pdf", "Ferry timetable.pdf", "Letter.pdf"]
            .map(|name| Lately {
                path: PathBuf::from("/lake").join(name),
                name: name.to_owned(),
                folder: "~/Documents".to_owned(),
                when: "Today, 14:20".to_owned(),
                picture: None,
            })
            .to_vec();
        window.says(Message::PageTyped(String::new()));
    });
    took(
        "18-settings",
        settings(dark, |_| {}),
        size,
        None,
        &|window| {
            window.says(Message::Own(vde_toolkit::OwnAsked::Open));
        },
    );
    took(
        "19-large-text",
        settings(dark, |settings| {
            settings.pdf.shows_the_side = true;
            settings.text.size = 1.5;
        }),
        size,
        Some(&book),
        &|window| {
            window.says(Message::Unfolds(0));
            window.says(Message::Find);
        },
    );
}

#[test]
#[ignore = "needs a GPU and measures: run with --release and --nocapture"]
fn how_long_it_takes() {
    const SIZE: (u32, u32) = (1280, 1000);
    const FRAMES: usize = 1000;
    const A_NOTCH: f64 = 90.0;

    let folder = std::env::temp_dir().join("vde-pdf-speed");
    let made = folder.join("book.pdf");

    fs::create_dir_all(&folder).unwrap();
    fs::write(&made, handbook(1000).written()).unwrap();

    let path = std::env::var_os("DOCUMENT").map_or(made, PathBuf::from);
    let renderer = Renderer::open_to_draw().unwrap();

    for (name, shows) in [("alone", false), ("with the contents", true)] {
        let look = Look {
            name,
            settings: settings(Appearance::Dark, |settings| {
                settings.pdf.shows_the_side = shows;
            }),
            size: SIZE,
        };
        let begun = Instant::now();
        let mut window = window(&renderer, &look, Some(&path));
        let opened = begun.elapsed();

        waits(&mut window, |paper| !paper.drawn()[0].pictures.is_empty());

        let first = begun.elapsed();

        waits(&mut window, Paper::is_sharp);

        let sharp = begun.elapsed();
        let pages = window.app().paper().map_or(0, Paper::pages);

        println!(
            "{name}: {pages} pages, opened {opened:.1?}, first page {first:.1?}, sharp {sharp:.1?}"
        );

        for (way, notches, pause) in [("calmly", 1.0, 7), ("fast", 12.0, 7)] {
            let mut took = Vec::with_capacity(FRAMES);
            let mut blurred = 0;
            let mut empty = 0;

            window.types(&KeyEvent::pressed(Key::Home, Modifiers::NONE));

            for _ in 0..FRAMES {
                let begun = Instant::now();

                window.hears_what_is_posted();

                if let Some(paper) = window.app_mut().paper_mut() {
                    paper.scrolls_by(0.0, A_NOTCH * notches);
                }

                window.says(Message::SeenThumbs);
                took.push(begun.elapsed());

                let paper = window.app().paper().unwrap();

                blurred += usize::from(!paper.is_sharp());
                empty += usize::from(paper.drawn().iter().any(|drawn| drawn.pictures.is_empty()));
                std::thread::sleep(Duration::from_millis(pause));
            }

            took.sort_unstable();
            println!(
                "  {way}: median {:.2?}, 99 of 100 {:.2?}, longest {:.2?}; of {FRAMES} frames {blurred} had a blurred page, {empty} an empty one",
                took[FRAMES / 2],
                took[FRAMES * 99 / 100],
                took[FRAMES - 1],
            );
        }

        println!(
            "  {}",
            fs::read_to_string("/proc/self/status")
                .unwrap()
                .lines()
                .filter(|line| line.starts_with("VmHWM") || line.starts_with("VmRSS"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    let _ = fs::remove_dir_all(&folder);
}
