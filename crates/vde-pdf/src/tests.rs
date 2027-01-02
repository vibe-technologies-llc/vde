use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers, Secret};
use vde_paged::stand_ins::{LeadsTo, Made, Sheet, handbook};
use vde_toolkit::{
    App, Offscreen, Pick, Stroke as PadStroke, TabAsked, Wish,
    config::{PageColours, PageFit, PageLayout, Settings},
    wayland::{Pointed, PointerButton},
    widgets::Measure,
};

use crate::{
    app::{Message, Reader},
    paper::{Paper, State, Zoom},
    places::Places,
    view::{self, tally_of},
};

struct Window {
    face: Offscreen<Reader>,
    folder: PathBuf,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Window {
    fn empty(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("vde-pdf-tests-{name}-{}", std::process::id()));

        fs::create_dir_all(&folder).unwrap();

        let mut reader = Reader::opening(Vec::new());

        reader.places_at = Some(folder.join("state/places"));
        reader.covers_at = Some(folder.join("cache/covers"));

        let mut face = Offscreen::of(reader, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

        face.is_sized(900, 700);
        Self { face, folder }
    }

    fn reading(name: &str, made: &Made) -> Self {
        let mut window = Self::empty(name);

        let path = window.writes("handbook.pdf", &made.written());

        window.says(Message::ToOpen(vec![path]));
        window.waits(|paper| paper.is_ready() && paper.contents.is_some());
        window
    }

    fn writes(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.folder.join(name);

        fs::write(&path, bytes).unwrap();
        path
    }

    fn says(&mut self, message: Message) {
        self.face.says(message);
    }

    fn settles(&mut self, settings: &Settings) {
        let mut desk = vde_toolkit::Desk::default();

        self.face.app_mut().settled(settings, &mut desk);
        self.face.hears_what_is_posted();
    }

    fn app(&self) -> &Reader {
        self.face.app()
    }

    fn paper(&self) -> &Paper {
        self.app().paper().unwrap()
    }

    fn waits(&mut self, until: impl Fn(&Paper) -> bool) {
        let latest = Instant::now() + Duration::from_secs(60);

        while !self.app().paper().is_some_and(&until) {
            assert!(Instant::now() < latest, "{:?}", self.app().paper());

            std::thread::sleep(Duration::from_millis(1));
            self.face.hears_what_is_posted();
        }
    }

    fn strikes(&mut self, key: Key, modifiers: Modifiers) {
        self.face.types(&KeyEvent::pressed(key, modifiers));
    }

    fn sought(&mut self, text: &str) {
        self.says(Message::Find);
        self.says(Message::Seek(text.to_owned()));
        self.waits(|paper| !paper.finding.is_seeking());
    }

    fn copied(&mut self) -> Option<String> {
        self.face.wishes().into_iter().find_map(|wish| match wish {
            Wish::Copy(text) => Some(text),
            _ => None,
        })
    }

    fn lies_on(&self, page: u32, (across, down): (f32, f32)) -> (f64, f64) {
        let paper = self.paper();
        let drawn = paper
            .drawn()
            .into_iter()
            .find(|drawn| drawn.page == page)
            .unwrap();
        let (width, height) = paper.opened.sizes[page as usize];
        let lies_at = self.app().lies_at.get();

        self.face.on_the_surface((
            lies_at.x + drawn.left + across / width * drawn.width,
            lies_at.y + drawn.top + down / height * drawn.height,
        ))
    }

    fn points(&mut self, page: u32, at: (f32, f32)) {
        let (x, y) = self.lies_on(page, at);

        self.face.points(Pointed::Moved { x, y });
    }

    fn clicks(&mut self, page: u32, at: (f32, f32)) {
        let button = PointerButton::Left;

        self.points(page, at);
        self.face.points(Pointed::Pressed { button, at: 0 });
        self.face.points(Pointed::Released { button });
    }
}

fn saying(all: &[&str]) -> Made {
    Made {
        sheets: all
            .iter()
            .map(|text| {
                let mut sheet = Sheet::default();

                sheet.says(1, 20.0, (72.0, 120.0), text);
                sheet
            })
            .collect(),
        ..Made::default()
    }
}

#[test]
fn a_document_opens_at_its_first_page_and_becomes_sharp() {
    let mut window = Window::reading("sharp", &handbook(40));

    window.waits(Paper::is_sharp);

    let paper = window.paper();

    assert_eq!((paper.pages(), paper.page()), (40, 0));
    assert_eq!(window.app().title(), "handbook.pdf");
    assert!(!paper.drawn()[0].pictures.is_empty());
}

#[test]
fn nothing_is_left_to_do_once_all_that_is_near_is_drawn() {
    let mut window = Window::reading("rests", &handbook(40));

    window.waits(Paper::has_all_it_needs);

    assert_eq!(window.app().catches_up_at(), None);
}

#[test]
fn the_keys_go_through_the_pages() {
    let mut window = Window::reading("keys", &handbook(40));

    window.says(Message::Zoom(Zoom::Fit(PageFit::Page)));

    let mut pages = Vec::new();
    let keys = [
        (Key::Right, Modifiers::NONE),
        (Key::Right, Modifiers::NONE),
        (Key::Left, Modifiers::NONE),
        (Key::End, Modifiers::NONE),
        (Key::Home, Modifiers::NONE),
    ];

    for (key, held) in keys {
        window.strikes(key, held);
        window.waits(|paper| paper.goes_on_at_last(Instant::now()).is_none());
        pages.push(window.paper().page());
    }

    assert_eq!(pages, [1, 2, 1, 39, 0]);
}

#[test]
fn a_page_whose_number_is_typed_is_gone_to_and_back_leads_to_where_it_was() {
    let mut window = Window::reading("typed", &handbook(40));

    window.says(Message::GoTo);

    assert!(window.app().is_editing_page);

    window.says(Message::PageTyped("40".to_owned()));
    window.says(Message::GoThere);

    assert!(!window.app().is_editing_page);
    assert_eq!(window.paper().page(), 39);

    window.says(Message::PageTyped("12".to_owned()));
    window.says(Message::GoThere);
    window.says(Message::PageTyped("0".to_owned()));
    window.says(Message::GoThere);

    assert_eq!(window.paper().page(), 11);

    window.says(Message::Back);

    assert_eq!(window.paper().page(), 39);

    window.says(Message::Back);

    assert_eq!(window.paper().page(), 0);
}

#[test]
fn the_title_follows_the_page() {
    let mut window = Window::reading("title-follows", &handbook(40));

    let first = window.paper().heading();

    assert_eq!(first.0, None);
    assert!(first.1.starts_with("1."));

    window.says(Message::PageTyped("14".to_owned()));
    window.says(Message::GoThere);

    let nested = window.paper().heading();

    assert_eq!(nested.0.as_deref(), Some("Berths and moorings"));
    assert!(nested.1.starts_with("2.1"));

    let plain = Window::reading("title-plain", &saying(&["first", "second"]));

    assert_eq!(plain.paper().heading(), (None, "handbook.pdf".to_owned()));
}

#[test]
fn a_press_in_the_middle_of_the_edge_goes_to_the_middle_page() {
    let mut window = Window::reading("edge-middle", &handbook(40));

    window.waits(Paper::is_sharp);

    let edge = window.face.lies_where("pdf-edge").unwrap();
    let (x, y) = window
        .face
        .on_the_surface((edge.x + edge.width / 2.0, edge.y + edge.height / 2.0));

    window.face.points(Pointed::Moved { x, y });
    window.face.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
    window.face.points(Pointed::Released {
        button: PointerButton::Left,
    });

    let page = window.paper().page();

    assert!(
        (18..=21).contains(&page),
        "expected middle page, got {page}"
    );
}

#[test]
fn a_chapter_is_gone_to_and_marked_even_where_the_last_pages_cannot_be_at_the_top() {
    let mut window = Window::reading("chapters", &handbook(40));

    window.face.raises(view::CONTENTS);

    let last = window.paper().contents.as_ref().unwrap().rows.len() - 1;

    for row in [1, last] {
        window.says(Message::PickedChapter(Pick::Only(row)));

        let paper = window.paper();
        let contents = paper.contents.as_ref().unwrap();
        let chapter = contents.rows[row];

        assert_eq!(paper.chapter(), Some(chapter));
        assert_eq!(Some(paper.page()), contents.chapters[chapter].page);
    }

    window.says(Message::Back);

    assert_eq!(window.paper().page(), 0);
}

#[test]
fn every_hit_is_counted_and_gone_through() {
    let mut window = Window::reading(
        "found",
        &saying(&["a quay", "nothing", "Quay and quay", "end"]),
    );

    window.sought("quay");

    assert_eq!(tally_of(window.paper()), "1 of 3");

    window.says(Message::FindNext);

    assert_eq!(tally_of(window.paper()), "2 of 3");
    assert_eq!(window.paper().page(), 2);

    window.waits(|paper| paper.drawn().iter().any(|drawn| !drawn.hit.is_empty()));
    window.says(Message::MatchCase(true));
    window.waits(|paper| !paper.finding.is_seeking());

    assert_eq!(window.paper().finding.count(), 2);

    window.says(Message::Seek("pier".to_owned()));
    window.waits(|paper| !paper.finding.is_seeking());

    assert_eq!(tally_of(window.paper()), "No results");

    window.says(Message::Dismiss);

    assert!(!window.paper().finding.is_open);

    window.says(Message::FindText("quay".to_owned()));
    window.waits(|paper| !paper.finding.is_seeking());

    assert!(window.paper().finding.is_open);
    assert_eq!(window.paper().finding.count(), 2);
}

#[test]
fn a_word_is_chosen_by_two_presses_and_everything_by_its_command() {
    let mut window = Window::reading("copied", &saying(&["north quay", "south shore"]));

    window.waits(|paper| paper.words_in_sight().iter().any(|(page, _)| *page == 0));
    window.clicks(0, (135.0, 114.0));
    window.clicks(0, (135.0, 114.0));
    window.says(Message::Copy);

    assert_eq!(window.copied().as_deref(), Some("quay"));

    window.says(Message::SelectAll);
    window.says(Message::Copy);

    let latest = Instant::now() + Duration::from_secs(60);
    let all = loop {
        if let Some(text) = window.copied() {
            break text;
        }

        assert!(Instant::now() < latest);

        window.face.hears_what_is_posted();
    };

    assert_eq!(all, "north quay\nsouth shore");
}

#[test]
fn a_link_leads_to_the_page_it_names() {
    let mut made = saying(&["one", "two", "three", "four"]);

    made.sheets[0]
        .links
        .push(([72.0, 100.0, 200.0, 130.0], LeadsTo::Sheet(2, 40.0)));

    let mut window = Window::reading("link", &made);

    window.waits(|paper| paper.words_in_sight().iter().any(|(page, _)| *page == 0));
    window.points(0, (100.0, 115.0));

    assert!(window.paper().pointed_link.is_some());

    window.clicks(0, (100.0, 115.0));

    assert_eq!(window.paper().page(), 2);
    assert!(window.paper().pointed_link.is_none());

    window.says(Message::Back);

    assert_eq!(window.paper().page(), 0);
}

#[test]
fn a_document_opens_where_it_was_left() {
    let mut window = Window::reading("left", &handbook(40));

    let path = window.paper().path.clone();

    window.says(Message::Zoom(Zoom::At(1.5)));
    window.says(Message::PageTyped("21".to_owned()));
    window.says(Message::GoThere);
    window.says(Message::CloseTheTab);

    assert!(window.app().is_at_the_start());

    window.says(Message::ToOpen(vec![path.clone()]));
    window.waits(Paper::is_ready);

    assert_eq!(window.paper().page(), 20);
    assert_eq!(window.paper().zoom, Zoom::At(1.5));

    let places = Places::load_from(&window.folder.join("state/places"));

    assert_eq!(places.of(&path).unwrap().anchor.page, 20);
    assert_eq!(places.of(&path).unwrap().pages, 40);
}

#[test]
fn a_locked_document_asks_for_its_password_until_it_is_right() {
    let made = Made {
        password: Some("lighthouse".to_owned()),
        ..saying(&["secret"])
    };
    let mut window = Window::empty("locked");

    let path = window.writes("letter.pdf", &made.written());

    window.says(Message::ToOpen(vec![path]));
    window.waits(|paper| matches!(paper.state, State::Locked { .. }));

    window.says(Message::Password(Secret::of("lantern")));
    window.says(Message::Unlock);
    window.waits(|paper| {
        matches!(
            paper.state,
            State::Locked {
                was_wrong: true,
                ..
            }
        )
    });

    window.says(Message::Password(Secret::of("lighthouse")));
    window.says(Message::Unlock);
    window.waits(Paper::is_ready);

    assert!(window.paper().typed.is_empty());
}

#[test]
fn the_cover_of_a_protected_document_is_not_kept() {
    let made = Made {
        password: Some("lighthouse".to_owned()),
        ..saying(&["secret cover"])
    };
    let mut window = Window::empty("protected-cover");

    let covers_dir = window.folder.join("cache/covers");
    let locked_path = window.writes("secret.pdf", &made.written());

    window.says(Message::ToOpen(vec![locked_path]));
    window.waits(|paper| matches!(paper.state, State::Locked { .. }));
    window.says(Message::Password(Secret::of("lighthouse")));
    window.says(Message::Unlock);
    window.waits(Paper::is_sharp);

    std::thread::sleep(Duration::from_millis(80));

    let count_covers = || {
        fs::read_dir(&covers_dir)
            .map(|entries| entries.count())
            .unwrap_or(0)
    };

    assert_eq!(count_covers(), 0);
    assert!(window.paper().was_locked);

    let open_path = window.writes("open.pdf", &saying(&["public cover"]).written());

    window.says(Message::ToOpen(vec![open_path]));
    window.waits(|paper| paper.is_ready() && paper.is_sharp());

    let latest = Instant::now() + Duration::from_secs(5);

    while count_covers() == 0 {
        assert!(Instant::now() < latest);

        std::thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(count_covers(), 1);
}

#[test]
fn what_is_no_document_says_so_and_can_be_tried_again() {
    let mut window = Window::empty("damaged");

    let path = window.writes("letter.pdf", b"not a document");

    window.says(Message::ToOpen(vec![path]));
    window.waits(|paper| matches!(paper.state, State::Unreadable(_)));

    window.writes("letter.pdf", &saying(&["whole again"]).written());
    window.says(Message::Again);
    window.waits(Paper::is_ready);
}

#[test]
fn a_document_that_is_written_anew_is_read_anew_where_it_was() {
    let mut window = Window::reading("anew", &handbook(30));

    window.says(Message::PageTyped("20".to_owned()));
    window.says(Message::GoThere);
    window.writes("handbook.pdf", &handbook(40).written());
    window.says(Message::Changed(window.folder.clone()));
    window.waits(|paper| paper.pages() == 40);

    assert_eq!(window.paper().page(), 19);
}

#[test]
fn a_document_that_is_open_is_turned_to_and_another_lies_beside_it() {
    let mut window = Window::reading("tabs", &handbook(20));

    let first = window.app().focused();
    let path = window.paper().path.clone();
    let other = window.writes("other.pdf", &saying(&["other"]).written());

    window.says(Message::ToOpen(vec![other]));
    window.waits(Paper::is_ready);

    assert_eq!(window.app().tabs.open().len(), 2);

    window.says(Message::ToOpen(vec![path]));

    assert_eq!(window.app().focused(), first);
    assert_eq!(window.app().tabs.open().len(), 2);
}

#[test]
fn a_tab_that_moves_to_another_window_goes_on_there() {
    let mut from = Window::reading("from", &handbook(40));
    let mut into = Window::empty("into");
    let tab = from.app().focused();

    from.says(Message::PageTyped("15".to_owned()));
    from.says(Message::GoThere);

    let mut desk = vde_toolkit::Desk::default();

    let parcel = from.face.app_mut().tab_leaves(tab, &mut desk).unwrap();

    assert!(from.app().is_at_the_start());

    into.face.app_mut().tab_arrives(parcel, 0, &mut desk);

    assert_eq!(into.paper().page(), 14);
    assert_eq!(into.app().tabs.open().len(), 1);

    let latest = Instant::now() + Duration::from_secs(60);

    while !into.paper().is_sharp() {
        assert!(Instant::now() < latest);

        if let Some(message) = desk.next_posted(Duration::from_millis(50)) {
            into.face.app_mut().update(message, &mut desk);
        }
    }
}

#[test]
fn dark_pages_two_pages_and_the_edge_are_used_and_what_is_read_stays() {
    let mut window = Window::reading("looks", &handbook(40));

    window.says(Message::PageTyped("21".to_owned()));
    window.says(Message::GoThere);

    let mut settings = Settings::default();

    for change in [
        |settings: &mut Settings| settings.pdf.colours = PageColours::Dark,
        |settings: &mut Settings| settings.pdf.layout = PageLayout::Two,
    ] {
        change(&mut settings);
        window.settles(&settings);

        assert_eq!(window.paper().page(), 20);
    }

    assert!(window.app().dark_paper().is_some());

    window.says(Message::EdgeStroked(PadStroke::Over {
        across: 0.5,
        down: 0.25,
    }));

    assert!(window.app().edge_hover.is_some());

    window.says(Message::EdgeLookedAt(false));

    assert!(window.app().edge_hover.is_none());

    window.waits(Paper::has_all_it_needs);
}

#[test]
fn zooming_by_the_wheel_keeps_what_lies_under_the_pointer() {
    let mut window = Window::reading("zoom", &handbook(40));

    window.says(Message::PageTyped("9".to_owned()));
    window.says(Message::GoThere);

    let spot = (300.0, 300.0);
    let before = window.lies_on(8, spot);

    window.says(Message::Moved(vde_toolkit::PlaneMoved::Zoomed {
        at: {
            let lies_at = window.app().lies_at.get();
            let (left, top) = window.face.on_the_surface((lies_at.x, lies_at.y));

            ((before.0 - left) as f32, (before.1 - top) as f32)
        },
        notches: 3.0,
    }));

    let after = window.lies_on(8, spot);

    assert!((before.0 - after.0).abs() < 2.0, "{before:?} {after:?}");
    assert!((before.1 - after.1).abs() < 2.0, "{before:?} {after:?}");
    assert!(window.paper().share() > 1.5);
}

#[test]
fn a_screen_reader_hears_the_lines_in_sight() {
    let mut window = Window::reading("voiced", &saying(&["north quay", "south shore"]));

    window.waits(|paper| !paper.words_in_sight().is_empty());

    let lines: Vec<String> = window
        .paper()
        .lines_in_sight()
        .into_iter()
        .map(|(_, line)| line)
        .collect();

    assert_eq!(lines[0], "north quay");
}

#[test]
fn closing_the_last_tab_leads_to_the_start_and_closing_that_closes_the_window() {
    let mut window = Window::reading("closing", &saying(&["one"]));

    let tab = window.app().focused();
    let mut desk = vde_toolkit::Desk::default();

    window
        .face
        .app_mut()
        .tab_asked(TabAsked::Close(tab), &mut desk);

    assert!(window.app().is_at_the_start());
    assert!(desk.take_wishes().is_empty());

    let tab = window.app().focused();

    window
        .face
        .app_mut()
        .tab_asked(TabAsked::Close(tab), &mut desk);

    assert!(matches!(desk.take_wishes()[..], [Wish::Close]));
}

#[test]
fn a_file_that_is_not_there_says_why() {
    let mut window = Window::empty("gone");

    window.says(Message::ToOpen(vec![
        Path::new("/nowhere/letter.pdf").to_path_buf(),
    ]));
    window.waits(|paper| matches!(paper.state, State::NotThere(_)));
}

#[test]
fn pdf_reader_passes_the_window_check() {
    let mut empty = Window::empty("window_check");

    empty.face.check().assert_clean();
}
