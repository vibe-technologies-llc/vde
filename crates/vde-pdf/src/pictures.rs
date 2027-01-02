use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers, Picture, Pixels, Secret, Size};
use vde_paged::stand_ins::{Made, Sheet, handbook};
use vde_picture::write_a_png;
use vde_toolkit::{
    Offscreen, PlaneMoved, Stroke as PadStroke,
    config::{PageColours, PageFit, PageLayout, Settings},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;

use crate::{
    app::{Message, Reader},
    layout::Anchor,
    paper::{Chosen, Mark, Paper, State},
    places::{Lately, Left},
    view,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/pdf");
const USUAL: (u32, u32) = (1000, 780);
const NARROW: (u32, u32) = (480, 700);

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

fn window(renderer: &Renderer, look: &Look<'_>, paths: &[PathBuf]) -> Offscreen<Reader> {
    let mut reader = Reader::opening(Vec::new());

    reader.places_at = None;
    reader.covers_at = None;

    let measure = Offscreen::<Reader>::measure_of(renderer, &look.settings);
    let mut window = Offscreen::of(reader, &look.settings, measure);

    window.is_sized(look.size.0, look.size.1);

    for path in paths {
        window.says(Message::ToOpen(vec![path.clone()]));
        waits(&mut window, |paper| !matches!(paper.state, State::Reading));
    }

    if paths.len() > 1 {
        let first = window.app().tabs.open()[0].id;

        window.says(Message::ToOpen(vec![paths[0].clone()]));

        if window.app().focused() != first {
            window.app_mut().tabs.focus(first);
        }
    }

    window
}

fn kept(renderer: &Renderer, look: &Look<'_>, window: &mut Offscreen<Reader>) {
    let pixels = window.pictured(renderer).unwrap();
    let into = Path::new(INTO).join(format!("{}.png", look.name));

    write_a_png(&pixels, File::create(into).unwrap()).unwrap();
}

fn is_drawn(paper: &Paper) -> bool {
    !paper.is_ready() || paper.has_all_it_needs()
}

fn goes_to(window: &mut Offscreen<Reader>, page: u32) {
    window.says(Message::PageTyped(page.to_string()));
    window.says(Message::GoThere);
}

fn drawing_handbook() -> Made {
    const HITS: [usize; 16] = [
        12, 40, 66, 121, 133, 171, 173, 178, 188, 194, 199, 214, 240, 266, 301, 330,
    ];

    let mut made = Made {
        title: "Harbour handbook".to_owned(),
        sheets: Vec::with_capacity(340),
        chapters: vec![
            ("1 Arriving at the harbour".to_owned(), 0, 60.0),
            (" 1.1 Approach".to_owned(), 2, 60.0),
            ("2 Berths and mooring".to_owned(), 60, 60.0),
            (" 2.1 Outer quay".to_owned(), 62, 60.0),
            ("3 Signals by day and night".to_owned(), 117, 60.0),
            (" 3.1 Mast lights".to_owned(), 120, 60.0),
            ("4 Tides and currents".to_owned(), 169, 60.0),
            (" 4.1 Why the water rises".to_owned(), 171, 60.0),
            (" 4.2 Reading the tide table".to_owned(), 183, 60.0),
            (" 4.3 Currents in the entrance".to_owned(), 186, 60.0),
            (" 4.4 Wind against tide".to_owned(), 192, 60.0),
            ("5 Weather and storm warnings".to_owned(), 201, 60.0),
            (" 5.1 Gale cones".to_owned(), 205, 60.0),
            ("6 Cranes and loading".to_owned(), 230, 60.0),
            (" 6.3 Lifting heavy parts".to_owned(), 243, 60.0),
            ("7 Fuel, water and waste".to_owned(), 261, 60.0),
            (" 7.1 Bunkering".to_owned(), 264, 60.0),
            ("8 Customs and papers".to_owned(), 283, 60.0),
            (" 8.1 Crew lists".to_owned(), 286, 60.0),
            ("9 Repairs and slipway".to_owned(), 302, 60.0),
            (" 9.1 Dry dock".to_owned(), 305, 60.0),
            ("10 Fire and first aid".to_owned(), 320, 60.0),
            (" 10.1 Fire stations".to_owned(), 322, 60.0),
        ],
        password: None,
    };

    for index in 0..340 {
        let page = index + 1;
        let mut sheet = Sheet::default();

        sheet.says(1, 9.5, (72.0, 48.0), "Harbour handbook");

        if page == 186 {
            sheet.says(1, 9.5, (425.0, 48.0), "4 Tides and currents");
            sheet.says(2, 21.0, (72.0, 108.0), "4.2 Reading the tide table");
            sheet.says(
                3,
                12.5,
                (72.0, 142.0),
                "The table gives the time and height of each high and low water at the",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 162.0),
                "outer quay. Heights are above chart datum, so the depth on the day is",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 182.0),
                "the charted depth and the height of the tide together.",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 214.0),
                "Add one hour in summer. A strong wind from the west can hold the",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 234.0),
                "water in the basin and raise it by as much as half a metre. High pressure",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 254.0),
                "keeps it lower than the table says.",
            );
            sheet.says(2, 13.5, (72.0, 294.0), "A day in January");
            sheet.fills([72.0, 320.0, 451.0, 1.0], [0.85, 0.85, 0.87]);
            sheet.fills([72.0, 354.0, 451.0, 1.0], [0.85, 0.85, 0.87]);
            sheet.fills([72.0, 388.0, 451.0, 1.0], [0.85, 0.85, 0.87]);
            sheet.fills([72.0, 422.0, 451.0, 1.0], [0.85, 0.85, 0.87]);
            sheet.fills([100.0, 336.0, 390.0, 2.5], [0.29, 0.50, 0.69]);
            sheet.says(
                2,
                11.0,
                (72.0, 468.0),
                "Time         Height        Water                     Depth at berth 4",
            );
            sheet.fills([72.0, 476.0, 451.0, 1.2], [0.22, 0.22, 0.25]);
            sheet.says(
                1,
                11.0,
                (72.0, 498.0),
                "02:41        5.6 m         High                                9.8 m",
            );
            sheet.fills([72.0, 506.0, 451.0, 0.8], [0.84, 0.84, 0.86]);
            sheet.says(
                1,
                11.0,
                (72.0, 526.0),
                "08:58        0.9 m         Low                                 5.1 m",
            );
            sheet.fills([72.0, 534.0, 451.0, 0.8], [0.84, 0.84, 0.86]);
            sheet.says(
                1,
                11.0,
                (72.0, 554.0),
                "15:06        5.4 m         High                                9.6 m",
            );
            sheet.fills([72.0, 562.0, 451.0, 0.8], [0.84, 0.84, 0.86]);
            sheet.says(
                1,
                11.0,
                (72.0, 582.0),
                "21:20        1.1 m         Low                                 5.3 m",
            );
        } else if page == 187 {
            sheet.says(1, 9.5, (425.0, 48.0), "4 Currents and entrance");
            sheet.says(2, 21.0, (72.0, 108.0), "4.3 Currents in the entrance");
            sheet.says(
                3,
                12.5,
                (72.0, 142.0),
                "At the entrance the current runs across the channel. It is strongest about",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 162.0),
                "two hours after high water and sets towards the north mole.",
            );
            sheet.shows_the_picture([72.0, 184.0, 451.0, 240.0]);
            sheet.says(
                1,
                9.5,
                (72.0, 440.0),
                "The entrance at dusk, seen from the signal mast.",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 470.0),
                "Keep the leading lights in line and allow for the set before the first buoy.",
            );
        } else if page == 244 {
            sheet.says(2, 20.0, (72.0, 108.0), "6.3 Lifting heavy parts");

            for row in 0..10 {
                sheet.says(
                    3,
                    12.0,
                    (72.0, 144.0 + row as f32 * 22.0),
                    "Lines are made fast at the bow first and then at the stern.",
                );
            }
        } else {
            sheet.says(2, 18.0, (72.0, 108.0), &format!("Section on page {page}"));

            if HITS.contains(&page) {
                sheet.says(
                    3,
                    12.5,
                    (72.0, 148.0),
                    "The pilot station confirms the tide by radio on channel 12.",
                );
            } else {
                sheet.says(
                    3,
                    12.5,
                    (72.0, 148.0),
                    "Lines are made fast at the bow first and then at the stern.",
                );
            }
        }

        sheet.says(1, 9.5, (286.0, 804.0), &page.to_string());
        made.sheets.push(sheet);
    }

    made
}

fn very_full_book() -> Made {
    let mut made = Made {
        title: "International regulations".to_owned(),
        sheets: Vec::with_capacity(2016),
        chapters: vec![
            ("Part I: General provisions for vessels".to_owned(), 0, 60.0),
            (
                "Part II: Regulations for vessels over 500 tonnes".to_owned(),
                1200,
                60.0,
            ),
            (
                " 14.12.3 Carriage of dangerous goods in packaged form through the inner basin"
                    .to_owned(),
                1481,
                60.0,
            ),
            ("Part III: Pilotage and towage".to_owned(), 1700, 60.0),
        ],
        password: None,
    };

    for index in 0..2016 {
        let mut sheet = Sheet::default();

        if index == 1481 {
            sheet.says(1, 9.5, (72.0, 48.0), "Harbour handbook");
            sheet.says(1, 9.5, (425.0, 48.0), "14 Dangerous goods");
            sheet.says(
                2,
                20.0,
                (72.0, 108.0),
                "14.12.3 Carriage of dangerous goods in packaged form",
            );
            sheet.says(
                3,
                12.5,
                (72.0, 152.0),
                "The table gives the time and height of each high and low water at the outer quay.",
            );
        } else {
            sheet.says(3, 12.0, (72.0, 108.0), &format!("Page {}", index + 1));
        }

        made.sheets.push(sheet);
    }

    made
}

fn cover_picture(top: [u8; 3], bottom: [u8; 3]) -> Picture {
    let (width, height) = (220_i32, 310_i32);

    let mut pixels = Pixels::clear(Size { width, height });

    for y in 0..height {
        let split = height * 55 / 100;

        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            let colour = if y < split {
                let share = y as f32 / split as f32;

                [
                    (f32::from(top[0]) * (1.0 - share * 0.35)) as u8,
                    (f32::from(top[1]) * (1.0 - share * 0.35)) as u8,
                    (f32::from(top[2]) * (1.0 - share * 0.2)) as u8,
                ]
            } else {
                bottom
            };

            pixels.bytes[offset..offset + 4]
                .copy_from_slice(&[colour[2], colour[1], colour[0], 255]);
        }
    }

    Picture::from(pixels)
}

#[test]
#[ignore = "needs a GPU and draws into target/look"]
fn what_the_reader_looks_like() {
    let folder = std::env::temp_dir().join("vde-pdf-pictures");
    let book = folder.join("Harbour handbook.pdf");
    let second = folder.join("Berth plan 2027.pdf");
    let locked_path = folder.join("Salaries 2026.pdf");
    let full_path = folder.join("International regulations for the prevention of collisions.pdf");

    let mut locked = handbook(1);

    locked.password = Some("lighthouse".to_owned());

    fs::create_dir_all(INTO).unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(&book, drawing_handbook().written()).unwrap();
    fs::write(&second, handbook(12).written()).unwrap();
    fs::write(&locked_path, locked.written()).unwrap();
    fs::write(&full_path, very_full_book().written()).unwrap();

    let extra_tabs: Vec<PathBuf> = [
        "Навигационные карты.pdf",
        "潮汐表.pdf",
        "Insurance.pdf",
        "Tariffs.pdf",
        "Crew list.pdf",
    ]
    .iter()
    .map(|name| {
        let path = folder.join(name);

        fs::write(&path, handbook(4).written()).unwrap();
        path
    })
    .collect();

    vde_words::settle(Some(Language::English));

    let renderer = Renderer::open_to_draw().unwrap();
    let (dark, light) = (Appearance::Dark, Appearance::Light);
    let pair = vec![book.clone(), second.clone()];

    let took = |name, settings, size, paths: &[PathBuf], does: &dyn Fn(&mut Offscreen<Reader>)| {
        let look = Look {
            name,
            settings,
            size,
        };
        let mut window = window(&renderer, &look, paths);

        if !paths.is_empty() {
            waits(&mut window, |paper| {
                paper.contents.is_some() || !paper.is_ready()
            });
        }

        does(&mut window);

        if !paths.is_empty() {
            waits(&mut window, is_drawn);
        }

        kept(&renderer, &look, &mut window);
    };

    took(
        "a-reading-dark",
        settings(dark, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
        },
    );
    took(
        "a-reading-light",
        settings(light, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
        },
    );
    took(
        "a-contents-dark",
        settings(dark, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
            window.raises(view::CONTENTS);
        },
    );
    took(
        "a-contents-light",
        settings(light, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
            window.raises(view::CONTENTS);
        },
    );
    took(
        "a-edge-dark",
        settings(dark, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
            waits(window, is_drawn);

            let edge = window.lies_where("pdf-edge").unwrap();
            let fraction = 243.0 / 339.0;

            let down = (view::edge::MARGIN + fraction * (edge.height - 2.0 * view::edge::MARGIN))
                / edge.height;

            window.says(Message::EdgeStroked(PadStroke::Over { across: 0.5, down }));

            let page = window
                .app()
                .paper()
                .unwrap()
                .page_of_fraction(window.app().edge_hover.unwrap());

            waits(window, |paper| paper.small_picture(page).is_some());
        },
    );
    took(
        "a-search-dark",
        settings(dark, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
            window.says(Message::Find);
            window.says(Message::Seek("tide".to_owned()));
            waits(window, |paper| !paper.finding.is_seeking());
            waits(window, is_drawn);
        },
    );
    took(
        "a-view-dark",
        settings(dark, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
            waits(window, is_drawn);

            if let Some(rect) = window.lies_at("View") {
                let (x, y) =
                    window.on_the_surface((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0));

                window.points(Pointed::Moved { x, y });
                window.points(Pointed::Pressed {
                    button: PointerButton::Left,
                    at: 0,
                });
                window.points(Pointed::Released {
                    button: PointerButton::Left,
                });
            }
        },
    );
    took(
        "a-dark-pages-dark",
        settings(dark, |settings| settings.pdf.colours = PageColours::Dark),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
        },
    );
    took(
        "a-two-pages-dark",
        settings(dark, |settings| {
            settings.pdf.layout = PageLayout::TwoAfterTheCover;
            settings.pdf.fit = PageFit::Page;
        }),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
        },
    );
    took(
        "a-right-click-dark",
        settings(dark, |_| {}),
        USUAL,
        &pair,
        &|window| {
            goes_to(window, 186);
            waits(window, is_drawn);

            let range = window
                .app()
                .paper()
                .and_then(|paper| {
                    let (_, words) = paper
                        .words_in_sight()
                        .into_iter()
                        .find(|(page, _)| *page == 185)?;
                    let full = words.text(0, words.letters.len());
                    let start_byte = full.find("Add one hour")?;
                    let end_byte = full.find("half a metre.")? + "half a metre.".len();

                    let from = full[..start_byte].chars().count();
                    let to = full[..end_byte].chars().count();

                    Some((from, to))
                })
                .unwrap_or((180, 290));

            if let Some(paper) = window.app_mut().paper_mut() {
                paper.chosen = Some(Chosen {
                    from: Mark {
                        page: 185,
                        place: range.0,
                    },
                    to: Mark {
                        page: 185,
                        place: range.1,
                    },
                });
            }

            let lies = window.app().lies_at.get();
            let (x, y) = window.on_the_surface((lies.x + lies.width * 0.52, lies.y + 340.0));

            window.points(Pointed::Moved { x, y });
            window.points(Pointed::Pressed {
                button: PointerButton::Right,
                at: 0,
            });
            window.points(Pointed::Released {
                button: PointerButton::Right,
            });
        },
    );

    let mut seven = vec![full_path, second];

    seven.extend(extra_tabs);
    took(
        "a-very-full-dark",
        settings(dark, |_| {}),
        USUAL,
        &seven,
        &|window| {
            goes_to(window, 1482);
        },
    );
    took(
        "a-start-dark",
        settings(dark, |_| {}),
        USUAL,
        &[],
        &|window| {
            let covers = [
                (
                    "Harbour handbook",
                    185,
                    340,
                    cover_picture([160, 140, 175], [31, 66, 87]),
                ),
                (
                    "Berth plan 2027",
                    2,
                    12,
                    cover_picture([115, 165, 210], [122, 90, 44]),
                ),
                (
                    "Festival programme",
                    0,
                    24,
                    cover_picture([215, 130, 115], [77, 43, 82]),
                ),
                (
                    "Weather and storm warnings for small boats",
                    40,
                    96,
                    cover_picture([110, 120, 132], [53, 66, 77]),
                ),
            ];

            window.app_mut().lately = covers
                .into_iter()
                .map(|(title, page, pages, cover)| Lately {
                    path: PathBuf::from(format!("/lake/{title}.pdf")),
                    name: format!("{title}.pdf"),
                    title: title.to_owned(),
                    folder: "~/Documents".to_owned(),
                    when: "Today, 14:02".to_owned(),
                    page,
                    pages,
                    cover: Some(cover),
                    picture: None,
                    left: Left {
                        at: 0,
                        anchor: Anchor {
                            page,
                            across: 0.0,
                            down: 0.0,
                        },
                        zoom: None,
                        pages,
                    },
                })
                .collect();
            window.says(Message::PageTyped(String::new()));
        },
    );
    took(
        "a-locked-dark",
        settings(dark, |_| {}),
        USUAL,
        &[locked_path],
        &|window| {
            window.says(Message::Password(Secret::of("lighthouse")));
        },
    );
    took(
        "a-narrow-dark",
        settings(dark, |_| {}),
        NARROW,
        std::slice::from_ref(&book),
        &|window| {
            goes_to(window, 186);
        },
    );
    took(
        "a-large-text-dark",
        settings(dark, |settings| settings.text.size = 1.5),
        USUAL,
        std::slice::from_ref(&book),
        &|window| {
            goes_to(window, 186);
        },
    );
    took(
        "a-settings-dark",
        settings(dark, |_| {}),
        USUAL,
        &[],
        &|window| {
            window.says(Message::Own(vde_toolkit::OwnAsked::Open));
        },
    );

    let _ = fs::remove_dir_all(&folder);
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

    let look = Look {
        name: "reading",
        settings: settings(Appearance::Dark, |_| {}),
        size: SIZE,
    };
    let begun = Instant::now();
    let mut window = window(&renderer, &look, &[path]);
    let opened = begun.elapsed();

    waits(&mut window, |paper| !paper.drawn()[0].pictures.is_empty());

    let first = begun.elapsed();

    waits(&mut window, Paper::is_sharp);

    let sharp = begun.elapsed();
    let pages = window.app().paper().map_or(0, Paper::pages);

    println!(
        "reading: {pages} pages, opened {opened:.1?}, first page {first:.1?}, sharp {sharp:.1?}"
    );

    for (way, notches, pause) in [("calmly", 1.0, 7), ("fast", 12.0, 7)] {
        let mut took = Vec::with_capacity(FRAMES);
        let mut blurred = 0;
        let mut empty = 0;

        window.types(&KeyEvent::pressed(Key::Home, Modifiers::NONE));

        for _ in 0..FRAMES {
            let begun = Instant::now();

            window.hears_what_is_posted();

            if let Some(paper) = window.app().paper() {
                let down = paper.spans().1.at + A_NOTCH * notches;

                window.says(Message::Moved(PlaneMoved::Down(down)));
            }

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

    let _ = fs::remove_dir_all(&folder);
}
