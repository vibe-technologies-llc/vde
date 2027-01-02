use std::{collections::BTreeSet, str::FromStr};

use vde_core::{Chord, Key, KeyEvent, Keypad, Modifiers, Rgb};
use vde_theme::{Appearance, Theme};

use super::{
    Around, Asked, Book, Card, Cards, Control, Field, Form, Kinds, Number, Panel, Pick, Preset,
    Reach, Said, Section, Tick, Ticks, Told, changed, steps, track_of,
};
use crate::{Chrome, ChromeLook, Icon, Measure, Moving, Rect, Room, Shape, Sketch, Wear};

const WINDOW: Rect = Rect::new(0.0, 0.0, 1140.0, 680.0);
const LOOK: usize = 0;
const TEXT: usize = 1;
const KEYS: usize = 2;
const FILE: &str = "file";

#[derive(Clone, Debug)]
struct Settings {
    theme: String,
    is_loud: bool,
    opacity: f64,
    family: String,
    bold: String,
    size: f64,
    copy: Vec<Chord>,
    hides: Vec<String>,
}

struct Stand {
    settings: Settings,
    families: Vec<String>,
    measure: Measure,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "night".to_owned(),
            is_loud: false,
            opacity: 1.0,
            family: "Mono One".to_owned(),
            bold: "the same".to_owned(),
            size: 12.0,
            copy: vec![Chord::from_str("ctrl+c").unwrap()],
            hides: Vec::new(),
        }
    }
}

impl Settings {
    fn controls(&self, families: &[String]) -> Vec<(usize, &'static str, &'static str, Control)> {
        const CHOICES: Pick = Pick {
            options: Vec::new(),
            chosen: String::new(),
            sought: "Find a font",
            nothing: "No font is called that",
            heading: "Fonts",
            are_families: false,
            is_beside: false,
        };

        let card = |name: &str, kind| Card {
            name: name.to_owned(),
            kind,
            when: (self.theme == name).then_some("Worn"),
            ground: Rgb::new(10, 10, 10),
            ink: Rgb::new(240, 240, 240),
            words: Vec::new(),
            said: Said::Text(name.to_owned()),
        };
        let number = |value, least, most, step, unit, is_slid| {
            Control::Number(Number {
                value,
                least,
                most,
                step,
                unit,
                is_whole: false,
                is_slid,
                is_said_at_the_end: false,
            })
        };
        let tick = |key: &'static str| Tick {
            key,
            name: key,
            about: "",
            icon: Icon::Copy,
            is_on: !self.hides.iter().any(|hidden| hidden == key),
            shown_with: None,
        };

        vec![
            (
                LOOK,
                "Colours",
                "theme",
                Control::Cards(Cards {
                    cards: vec![card("day", 2), card("night", 1), card("dusk", 1)],
                    chosen: self.theme.clone(),
                    kinds: Some(Kinds {
                        label: "Kind",
                        about: "Which themes are shown",
                        names: &["All", "Dark", "Light"],
                    }),
                    can_be_copied: false,
                }),
            ),
            (
                LOOK,
                "Window",
                "opacity",
                number(self.opacity, 0.1, 1.0, 0.05, "%", true),
            ),
            (LOOK, "Window", "loud", Control::switch(self.is_loud)),
            (
                LOOK,
                "Menu",
                "hides",
                Control::Ticks(Ticks {
                    ticks: vec![tick("cut"), tick("copy"), tick("paste")],
                    presets: vec![
                        Preset {
                            name: "Whole",
                            leaves_out: Vec::new(),
                        },
                        Preset {
                            name: "Short",
                            leaves_out: vec![0, 2],
                        },
                    ],
                    chips: &["Everywhere"],
                    groups: vec![vec![0, 1, 2]],
                }),
            ),
            (
                TEXT,
                "Font",
                "size",
                number(self.size, 4.0, 96.0, 0.5, "pt", false),
            ),
            (
                TEXT,
                "Font",
                "bold",
                Control::Pick(Pick {
                    options: families.to_vec(),
                    chosen: self.bold.clone(),
                    ..CHOICES
                }),
            ),
            (
                TEXT,
                "Font",
                "family",
                Control::Pick(Pick {
                    options: families.to_vec(),
                    chosen: self.family.clone(),
                    is_beside: true,
                    ..CHOICES
                }),
            ),
            (KEYS, "Editing", "copy", Control::Chords(self.copy.clone())),
        ]
    }
}

impl Book for Stand {
    fn sections(&self) -> Vec<Section> {
        let section = |name, icon, groups| Section {
            name,
            icon,
            groups,
            head: None,
        };

        vec![
            section("Look", Icon::Look, vec!["Colours", "Window", "Menu"]),
            section("Text", Icon::Font, vec!["Font"]),
            section("Keys", Icon::Keys, vec!["Editing"]),
        ]
    }

    fn fields(&self) -> Vec<Field> {
        self.settings
            .controls(&self.families)
            .into_iter()
            .zip(Settings::default().controls(&self.families))
            .map(|((section, group, key, control), (.., as_made))| Field {
                section,
                group,
                ..Field::new(key, key, "What it does", control, &as_made)
            })
            .collect()
    }

    fn foot(&self, _: bool) -> Option<Field> {
        let open = Control::Button("Open");

        Some(Field {
            is_a_change: false,
            ..Field::new(FILE, "The file", "Where they are kept", open.clone(), &open)
        })
    }
}

impl Stand {
    fn new() -> Self {
        Self {
            settings: Settings::default(),
            families: ["Iosevka", "Mono One", "Mono Two"]
                .map(str::to_owned)
                .to_vec(),
            measure: Measure::like(1.0, 8.0, 17.0),
        }
    }

    fn around(&self) -> Around<'_> {
        self.around_in(WINDOW)
    }

    fn around_in(&self, window: Rect) -> Around<'_> {
        let chrome = Chrome::titled(window, &self.measure, ChromeLook::default());

        Around {
            room: Room::within(Some(&chrome), window, chrome.body),
            book: self,
            measure: &self.measure,
        }
    }

    fn take(&mut self, asked: &[Asked]) {
        let as_made = Settings::default();

        for asked in asked {
            let Asked::Change { key, said } = asked else {
                panic!("{asked:?} changes nothing");
            };
            let settings = &mut self.settings;

            match (key.as_str(), said) {
                ("theme", Said::Text(name)) => settings.theme.clone_from(name),
                ("loud", Said::Yes(is_loud)) => settings.is_loud = *is_loud,
                ("loud", Said::AsMade) => settings.is_loud = as_made.is_loud,
                ("opacity", Said::Fraction(opacity)) => settings.opacity = *opacity,
                ("size", Said::Fraction(size)) => settings.size = *size,
                ("size", Said::AsMade) => settings.size = as_made.size,
                ("hides", Said::Several(hidden)) => settings.hides.clone_from(hidden),
                ("hides", Said::AsMade) => settings.hides.clear(),
                other => panic!("{other:?} is not to be said"),
            }
        }
    }

    fn press(&self, panel: &mut Panel, key: Key) -> Vec<Asked> {
        self.press_with(panel, key, Modifiers::NONE)
    }

    fn press_with(&self, panel: &mut Panel, key: Key, held: Modifiers) -> Vec<Asked> {
        let text = match key {
            Key::Letter(letter) if held.is_empty() => letter.to_string(),
            _ => String::new(),
        };
        let event = KeyEvent {
            text,
            ..KeyEvent::pressed(key, held)
        };

        panel.typed(&event, &self.around())
    }

    fn write(&self, panel: &mut Panel, text: &str) {
        for letter in text.chars() {
            assert_eq!(self.press(panel, Key::Letter(letter)), []);
        }
    }

    fn place(&self, panel: &Panel, key: &str) -> usize {
        panel
            .fields(&self.around())
            .iter()
            .position(|field| field.key == key)
            .unwrap()
    }

    fn keys(&self, panel: &Panel) -> Vec<String> {
        panel
            .fields(&self.around())
            .into_iter()
            .map(|field| field.key)
            .collect()
    }

    fn panel_at(&self, section: usize) -> Panel {
        let mut panel = Panel::default();

        panel.go_to(section);
        panel
    }

    fn panel_on(&self, key: &str) -> Panel {
        let section = self
            .fields()
            .into_iter()
            .find(|field| field.key == key)
            .map_or(LOOK, |field| field.section);
        let mut panel = self.panel_at(section);

        panel.focused = Some(self.place(&panel, key));
        panel.show_the_focused(&self.around());
        panel
    }

    fn control(&self, panel: &Panel, key: &str) -> Rect {
        let around = self.around();
        let page = panel.page(&panel.fields(&around), &around);

        page.items[self.place(panel, key)].control
    }

    fn middle_of(&self, panel: &Panel, key: &str) -> (f32, f32) {
        let control = self.control(panel, key);

        (
            control.x + control.width / 2.0,
            control.y + control.height / 2.0,
        )
    }
}

#[test]
fn every_setting_is_reached_by_the_keyboard_and_seen_when_it_is() {
    let stand = Stand::new();
    let around = stand.around();
    let mut reached = BTreeSet::new();

    for section in [LOOK, TEXT, KEYS] {
        let mut panel = stand.panel_at(section);

        for _ in 0..20 {
            stand.press(&mut panel, Key::Down);

            let fields = panel.fields(&around);
            let page = panel.page(&fields, &around);

            let Some(place) = panel.focused else {
                continue;
            };
            let shown = if panel.is_among_the_cards {
                page.cards_of(place).rect(panel.card)
            } else {
                page.items[place].row
            };

            assert!(
                shown.y >= page.view.y - 0.5 && shown.bottom() <= page.view.bottom() + 0.5,
                "{}: {shown:?} in {:?}",
                fields[place].key,
                page.view
            );

            reached.insert(fields[place].key.clone());
        }
    }

    for field in stand.fields() {
        assert!(reached.contains(&field.key), "{}", field.key);
    }
}

#[test]
fn a_setting_is_found_by_a_word_of_it_and_escape_shows_all_again() {
    let stand = Stand::new();
    let mut panel = stand.panel_at(TEXT);

    stand.write(&mut panel, "opac");

    assert_eq!(stand.keys(&panel), ["opacity"]);
    assert_eq!(stand.press(&mut panel, Key::Escape), []);
    assert!(stand.keys(&panel).len() > 1);
    assert_eq!(stand.press(&mut panel, Key::Escape), [Asked::Leave]);

    stand.write(&mut panel, "dusk");

    let fields = panel.fields(&stand.around());

    assert!(matches!(&fields[0].control, Control::Cards(cards) if cards.cards.len() == 1));

    stand.write(&mut panel, " no such thing");

    assert_eq!(stand.keys(&panel), Vec::<String>::new());
}

#[test]
fn a_key_is_found_by_striking_it_and_bound_by_pressing_another() {
    let stand = Stand::new();
    let mut panel = Panel::default();

    stand.press_with(&mut panel, Key::Letter('c'), Modifiers::CONTROL);

    assert_eq!(stand.keys(&panel), ["copy"]);

    let mut panel = stand.panel_on("copy");

    stand.press(&mut panel, Key::Enter);

    assert!(panel.is_typing());
    assert_eq!(
        stand.press(&mut panel, Key::Function(9)),
        [changed("copy", Said::Text("f9".to_owned()))]
    );
    assert!(!panel.is_typing());
}

#[test]
fn the_number_block_walks_the_settings_and_is_still_itself_where_a_key_is_recorded() {
    let stand = Stand::new();
    let mut panel = stand.panel_on("copy");

    stand.press(&mut panel, Key::Keypad(Keypad::Enter));

    assert!(panel.is_typing());
    assert_eq!(stand.press(&mut panel, Key::Keypad(Keypad::Left)), []);

    let mut panel = Panel::default();

    stand.write(&mut panel, "abc");
    stand.press(&mut panel, Key::Keypad(Keypad::Home));
    stand.press(&mut panel, Key::Keypad(Keypad::Delete));
    stand.press_with(&mut panel, Key::Keypad(Keypad::End), Modifiers::SHIFT);

    assert_eq!(panel.marked(), Some("bc"));
}

#[test]
fn a_click_does_what_it_is_on_and_what_is_changed_can_be_put_back() {
    let mut stand = Stand::new();

    let mut panel = stand.panel_on("loud");

    let (x, y) = stand.middle_of(&panel, "loud");

    let asked = panel.pressed(x, y, &stand.around());

    stand.take(&asked);

    assert!(stand.settings.is_loud);

    let around = stand.around();
    let page = panel.page(&panel.fields(&around), &around);
    let undo = page.items[stand.place(&panel, "loud")].undo;

    let asked = panel.pressed(undo.x + 5.0, undo.y + 5.0, &around);

    assert_eq!(asked, [changed("loud", Said::AsMade)]);

    stand.take(&asked);

    assert!(!stand.settings.is_loud);
}

fn slid_up_to(most: f64, unit: &'static str) -> Number {
    Number {
        value: 0.5,
        least: 0.0,
        most,
        step: 0.5,
        unit,
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: false,
    }
}

#[test]
fn a_slider_leaves_room_for_the_longest_number_it_can_say() {
    let measure = Measure::like(1.0, 8.0, 17.0);
    let rect = Rect::new(10.0, 0.0, 240.0, 30.0);

    let short = slid_up_to(1.0, "%");
    let long = slid_up_to(12_000.0, "px");

    let room_beside = |number: &Number| rect.right() - track_of(rect, number, &measure).right();

    assert!(room_beside(&long) > measure.width_of(&long.at(12_000.0).shown()));
    assert!(room_beside(&long) > room_beside(&short));

    assert_eq!(room_beside(&long), room_beside(&long.at(12_000.0)));
    assert_eq!(
        room_beside(&short),
        room_beside(&slid_up_to(100.0, "%").at(1.0))
    );
}

#[test]
fn a_slider_follows_the_pointer_until_it_lets_go() {
    let mut stand = Stand::new();

    let mut panel = stand.panel_on("opacity");

    let track = track_of(
        stand.control(&panel, "opacity"),
        &slid_up_to(1.0, "%"),
        &stand.measure,
    );
    let y = track.y + 1.0;

    assert!(panel.is_a_slider_at(track.x + 5.0, y, &stand.around()));

    let asked = panel.pressed(track.x + track.width / 2.0, y, &stand.around());

    stand.take(&asked);

    assert!(panel.is_sliding());
    assert_eq!(stand.settings.opacity, 0.55);

    let asked = panel.slid(track.x - 400.0, &stand.around());

    stand.take(&asked);

    assert_eq!(stand.settings.opacity, 0.1);
    assert_eq!(panel.let_go(&stand.around()), []);
    assert_eq!(panel.slid(track.right(), &stand.around()), []);
}

#[test]
fn a_step_held_goes_on_and_is_said_once_it_is_let_go_of() {
    let stand = Stand::new();
    let around = stand.around();
    let mut panel = stand.panel_at(TEXT);

    let (_, more) = steps(stand.control(&panel, "size"));

    assert_eq!(panel.pressed(more.x + 5.0, more.y + 5.0, &around), []);

    for _ in 0..3 {
        assert!(panel.step_on(&around));
    }

    assert_eq!(
        panel.let_go(&around),
        [changed("size", Said::Fraction(14.0))]
    );
    assert!(!panel.step_on(&around));
}

#[test]
fn a_number_is_written_over_the_one_that_was_there() {
    let stand = Stand::new();
    let around = stand.around();

    for (written, wanted) in [
        ("13,25 pt", vec![changed("size", Said::Fraction(13.25))]),
        ("9000", vec![changed("size", Said::Fraction(96.0))]),
        ("large", Vec::new()),
    ] {
        let mut panel = stand.panel_on("size");

        let (x, y) = stand.middle_of(&panel, "size");

        assert_eq!(panel.pressed(x, y, &around), []);

        stand.write(&mut panel, written);

        assert_eq!(stand.press(&mut panel, Key::Enter), wanted, "{written}");
    }
}

#[test]
fn an_open_list_is_scrolled_and_never_the_page_behind_it() {
    let mut stand = Stand::new();

    stand.families = (0..60).map(|nth| format!("Mono {nth}")).collect();

    let around = stand.around();
    let mut panel = stand.panel_on("bold");

    let was_scrolled = panel.scrolled;
    let (x, y) = stand.middle_of(&panel, "bold");
    let listed = |panel: &Panel| {
        let fields = panel.fields(&around);

        panel
            .listed(&fields, &panel.page(&fields, &around), &around)
            .unwrap()
    };

    panel.pressed(x, y, &around);

    let open = listed(&panel);
    let row = open.rows.rows.rect(2);

    panel.scroll(200.0, (row.x + 9.0, row.y + 9.0), true, &around);

    assert_eq!(listed(&panel).rows.scrolled, 200.0);
    assert_eq!(panel.scrolled, was_scrolled);

    panel.pressed(open.search.x + 9.0, open.search.y + 9.0, &around);
    stand.write(&mut panel, "mono 42");

    let found = listed(&panel);
    let only = found.rows.rows.rect(0);

    assert_eq!((found.rows.rows.count, found.whole), (1, open.whole));
    assert_eq!(
        panel.pressed(only.x + 9.0, only.y + 9.0, &around),
        [changed("bold", Said::Text("Mono 42".to_owned()))]
    );
}

#[test]
fn an_option_is_sought_beside_the_page_and_taken_with_enter() {
    let stand = Stand::new();
    let around = stand.around();
    let mut panel = stand.panel_at(TEXT);

    let search = panel.page(&panel.fields(&around), &around).search.unwrap();

    panel.pressed(search.x + 9.0, search.y + 9.0, &around);
    stand.write(&mut panel, "two");

    let beside = panel.page(&panel.fields(&around), &around).beside.unwrap();

    assert_eq!(beside.rows.count, 1);
    assert_eq!(
        stand.press(&mut panel, Key::Enter),
        [changed("family", Said::Text("Mono Two".to_owned()))]
    );
}

#[test]
fn only_cards_of_the_kind_asked_for_are_shown() {
    let stand = Stand::new();
    let mut panel = stand.panel_on("kind theme");
    let shown = |panel: &Panel| -> Vec<String> {
        panel
            .fields(&stand.around())
            .into_iter()
            .find_map(|field| match field.control {
                Control::Cards(cards) => Some(cards.cards),
                _ => None,
            })
            .unwrap()
            .into_iter()
            .map(|card| card.name)
            .collect()
    };

    assert_eq!(shown(&panel), ["day", "night", "dusk"]);

    stand.press(&mut panel, Key::Right);

    assert_eq!(shown(&panel), ["night", "dusk"]);

    stand.press(&mut panel, Key::Right);

    assert_eq!(shown(&panel), ["day"]);
}

#[test]
fn a_tick_is_turned_by_a_press_and_several_by_what_is_offered() {
    let mut stand = Stand::new();

    let mut panel = stand.panel_on("hides");
    let around = stand.around();

    let page = panel.page(&panel.fields(&around), &around);
    let item = page.items[stand.place(&panel, "hides")];
    let row = item.cards.rect(1);

    let asked = panel.pressed(row.x + 9.0, row.y + 9.0, &around);

    stand.take(&asked);

    assert_eq!(stand.settings.hides, ["copy"]);

    let short = (item.control.right() - 9.0, item.control.y + 9.0);
    let asked = panel.pressed(short.0, short.1, &stand.around());

    stand.take(&asked);

    assert_eq!(stand.settings.hides, ["cut", "paste"]);
}

#[test]
fn only_what_is_changed_is_listed_with_what_the_book_ends_with() {
    let mut stand = Stand::new();
    let mut panel = Panel::default();

    stand.press_with(&mut panel, Key::Tab, Modifiers::SHIFT);

    assert_eq!(stand.keys(&panel), [FILE]);

    stand.settings.size = 20.0;
    stand.settings.is_loud = true;

    assert_eq!(stand.keys(&panel), ["loud", "size", FILE]);

    let (x, y) = stand.middle_of(&panel, FILE);

    assert_eq!(
        panel.pressed(x, y, &stand.around()),
        [Asked::Press {
            key: FILE.to_owned()
        }]
    );
}

#[test]
fn a_group_pressed_at_the_side_is_gone_to() {
    let stand = Stand::new();
    let around = stand.around_in(Rect::new(0.0, 0.0, 820.0, 420.0));
    let mut panel = stand.panel_at(LOOK);

    for group in 0..stand.sections()[LOOK].groups.len() {
        let page = panel.page(&panel.fields(&around), &around);
        let (_, rect) = page.nav.groups[group];

        panel.pressed(rect.x + 4.0, rect.y + 4.0, &around);

        let page = panel.page(&panel.fields(&around), &around);
        let heading = page.headings[group].rect;

        assert_eq!(page.active, group);
        assert!(heading.y >= page.view.y - 0.5 && heading.bottom() <= page.view.bottom());
    }
}

#[test]
fn at_every_size_of_the_window_each_control_is_whole_and_apart_from_the_others() {
    let stand = Stand::new();

    for (width, height) in [(1140.0, 680.0), (640.0, 420.0), (1900.0, 1000.0)] {
        let around = stand.around_in(Rect::new(0.0, 0.0, width, height));

        for section in [LOOK, TEXT, KEYS] {
            let panel = stand.panel_at(section);
            let page = panel.page(&panel.fields(&around), &around);
            let controls: Vec<Rect> = page
                .items
                .iter()
                .map(|item| item.control)
                .filter(|control| control.width > 0.0)
                .collect();

            for (nth, control) in controls.iter().enumerate() {
                assert!(
                    control.x >= page.whole.x && control.right() <= page.whole.right() + 0.5,
                    "{control:?} at {width}"
                );

                for other in &controls[nth + 1..] {
                    let shared = control.shared_with(other);

                    assert!(shared.width * shared.height < 1.0, "{control:?} {other:?}");
                }
            }
        }
    }
}

#[test]
fn the_focus_is_shown_to_who_uses_the_keys_and_not_after_a_click() {
    const AROUND_THE_CARD_WORN: usize = 1;

    let stand = Stand::new();
    let around = stand.around();
    let wear = Wear::of(Theme::of(Appearance::Dark));
    let mut panel = stand.panel_on("loud");

    let rings = |panel: &Panel| {
        let mut sketch = Sketch::new(&wear, &stand.measure);

        panel.draw(&around, &mut sketch);
        sketch
            .shapes
            .iter()
            .filter(|shape| {
                matches!(shape, Shape::Border { tint, .. } if tint.colour == wear.accent_ink)
                    || matches!(shape, Shape::Moving(Moving::Ring { .. }))
            })
            .count()
    };
    let (x, y) = stand.middle_of(&panel, "loud");

    panel.pressed(x, y, &around);

    assert_eq!(rings(&panel), AROUND_THE_CARD_WORN);

    stand.press(&mut panel, Key::Down);

    assert_eq!(rings(&panel), AROUND_THE_CARD_WORN + 1);
}

fn walked(all: &[Told]) -> Vec<&Told> {
    all.iter()
        .flat_map(|told| std::iter::once(told).chain(walked(&told.parts)))
        .collect()
}

fn with_the_keys(all: &[Told]) -> Vec<&str> {
    walked(all)
        .into_iter()
        .filter(|told| told.has_the_keys)
        .map(|told| told.name.as_str())
        .collect()
}

#[test]
fn the_whole_page_of_a_book_is_told_with_its_sections_headings_and_what_each_setting_holds() {
    let stand = Stand::new();
    let panel = stand.panel_at(LOOK);

    let told = panel.told(&stand.around());
    let all = walked(&told);

    let sections: Vec<String> = all
        .iter()
        .filter(|told| matches!(told.reach, Some(Reach::Section(_) | Reach::Changed)))
        .map(|told| format!("{} {:?} {}", told.name, told.place, told.is_chosen))
        .collect();

    assert_eq!(
        sections,
        [
            "Look Some((1, 4)) true",
            "Text Some((2, 4)) false",
            "Keys Some((3, 4)) false",
            "Changed Some((4, 4)) false",
        ]
    );

    let headings: Vec<&str> = all
        .iter()
        .filter(|told| told.form == Form::Heading)
        .map(|told| told.name.as_str())
        .collect();

    assert_eq!(headings, ["Look", "Colours", "Window", "Menu"]);

    let named: Vec<&str> = all.iter().map(|told| told.name.as_str()).collect();

    for wanted in ["day", "night", "dusk", "loud", "cut", "copy", "paste"] {
        assert!(named.contains(&wanted), "{wanted}: {named:?}");
    }

    let night = all.iter().find(|told| told.name == "night").unwrap();

    assert!(night.is_chosen);
    assert_eq!(night.place, Some((2, 3)));
    assert!(
        all.iter()
            .any(|told| told.form == Form::Switch { is_on: false })
    );
    assert_eq!(with_the_keys(&told), ["Search settings"]);
}

#[test]
fn the_keys_of_a_book_are_told_where_they_are_and_what_is_told_can_be_pressed() {
    let mut stand = Stand::new();

    let mut panel = stand.panel_on("loud");

    assert_eq!(with_the_keys(&panel.told(&stand.around())), ["loud"]);

    let loud = stand.place(&panel, "loud");
    let asked = panel.reaches(Reach::Row(loud), true, &stand.around());

    stand.take(&asked);

    assert!(stand.settings.is_loud);

    panel.reaches(Reach::Section(TEXT), true, &stand.around());

    let told = panel.told(&stand.around());
    let option = walked(&told)
        .into_iter()
        .find(|told| told.name == "Iosevka")
        .unwrap();

    assert_eq!(option.place, Some((1, 3)));

    let bold = stand.place(&panel, "bold");

    assert_eq!(panel.reaches(Reach::Row(bold), true, &stand.around()), []);

    let told = panel.told(&stand.around());

    assert_eq!(with_the_keys(&told), ["Iosevka"]);
    assert!(
        walked(&told)
            .into_iter()
            .any(|told| told.reach == Some(Reach::Listed(2)) && told.name == "Mono Two")
    );

    let asked = panel.reaches(Reach::Listed(2), true, &stand.around());

    assert_eq!(asked, [changed("bold", Said::Text("Mono Two".to_owned()))]);

    let size = stand.place(&panel, "size");

    panel.reaches(Reach::Row(size), true, &stand.around());

    let told = panel.told(&stand.around());
    let written = walked(&told)
        .into_iter()
        .find(|told| told.has_the_keys)
        .unwrap();

    assert_eq!(written.form, Form::Entry("12".to_owned()));
}
