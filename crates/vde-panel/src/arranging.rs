use std::{
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    Block, Brought, Cell, Desk, Dock, Docked, Element, Half, Heeded, Keys, Knob, Many, Shuffle,
    Sign, Small, Tile, Told, Tone,
    config::{Panel as Taskbar, Part},
    widgets::Icon,
};
use vde_words::common;

use crate::{
    Message, Panel,
    bar::{all_windows, clipboard, keyboard, search, show_the_desktop, stays_lit},
    editing::Tab,
    is_upright, missed, start, thickness_of, words,
};

pub const NAME: &str = "arrange";

static GOES_ON: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub enum Asked {
    Begin,
    Done,
    TakeOff(Part),
    Bring(Part),
    Carried(Part, Shuffle),
    LookedAt(Option<Part>),
    Pressed(Part),
    Turned(Tab),
    AsAtFirst,
}

#[derive(Debug, Default)]
pub struct Arranging {
    pub tab: Tab,
    pub looked_at: Option<Part>,
    carried: Option<Carried>,
}

#[derive(Debug)]
struct Carried {
    part: Part,
    parts: Vec<Part>,
}

#[derive(Debug, PartialEq)]
struct Keyed {
    parts: Vec<Part>,
    has_the_keys: Option<Part>,
}

impl Arranging {
    pub fn begun() -> Self {
        let tab = if GOES_ON.swap(false, Ordering::Relaxed) {
            Tab::Look
        } else {
            Tab::default()
        };

        Self {
            tab,
            ..Self::default()
        }
    }
}

impl Panel {
    pub fn asked_of_arranging(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Begin => desk.raise(NAME),
            Asked::Done => desk.leave_the_leaf(),

            Asked::TakeOff(part) => {
                let parts = without(&self.settings.panel.parts, part);

                self.keep_the_parts(parts, desk);
            }

            Asked::Bring(part) => {
                if !self.settings.panel.parts.contains(&part) {
                    self.change(|settings| settings.panel.turn(part), desk);
                }
            }

            Asked::Carried(part, Shuffle::To(place)) => {
                self.carry(part, |parts| moved(parts, part, place));
            }

            Asked::Carried(part, Shuffle::Away) => {
                self.carry(part, |parts| without(parts, part));
            }

            Asked::Carried(_, Shuffle::LetGo) => {
                let carried = self
                    .arranging
                    .as_mut()
                    .and_then(|arranging| arranging.carried.take());

                if let Some(carried) = carried {
                    self.keep_the_parts(carried.parts, desk);
                }
            }

            Asked::LookedAt(part) => {
                if let Some(arranging) = &mut self.arranging
                    && part.is_some()
                {
                    arranging.looked_at = part;
                }
            }

            Asked::Pressed(part) => {
                if let Some(arranging) = &mut self.arranging {
                    arranging.tab = Tab::Parts;
                    arranging.looked_at = Some(part);
                }
            }

            Asked::Turned(tab) => {
                if let Some(arranging) = &mut self.arranging {
                    arranging.tab = tab;
                }
            }

            Asked::AsAtFirst => self.keep_the_parts(Taskbar::default().parts, desk),
        }
    }

    pub fn key_of_arranging(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        let Keys::Area(area) = desk.who_has_the_keys() else {
            return Heeded::Not;
        };
        let Some(part) = part_of(area).filter(|_| self.arranging.is_some()) else {
            return Heeded::Not;
        };

        let parts = &self.settings.panel.parts;
        let Some(keyed) = keyed(parts, part, event, is_upright(&self.settings)) else {
            return Heeded::Not;
        };

        if let Some(next) = keyed.has_the_keys {
            desk.give_the_keys_to_an_area(key_of(next));
        }

        self.keep_the_parts(keyed.parts, desk);
        Heeded::Anew
    }

    pub fn arranged_bar(&self) -> Dock<Message> {
        let saved = &self.settings.panel.parts;
        let carried = self
            .arranging
            .as_ref()
            .and_then(|arranging| arranging.carried.as_ref());
        let parts = carried.map_or(saved, |carried| &carried.parts);

        let blocks = parts.iter().map(|&part| {
            let is_coming =
                carried.is_some_and(|carried| carried.part == part && !saved.contains(&part));

            Docked::Block(Box::new(self.block_of(part, is_coming)))
        });

        Dock {
            thick: thickness_of(&self.settings) as f32,
            edge: self.settings.panel.edge,
            parts: blocks.collect(),
        }
    }

    pub fn parts_that_are_off(&self) -> Element<Message> {
        const WIDE: f32 = 112.0;
        const TALL: f32 = 72.0;
        const SIDE: f32 = 32.0;
        const TWO_LINES: f32 = 36.0;

        let larger = (self.settings.text.share() as f32 - 1.0).max(0.0);
        let saved = &self.settings.panel.parts;
        let carried = self
            .arranging
            .as_ref()
            .and_then(|arranging| arranging.carried.as_ref());

        let off: Vec<Part> = Part::IN_ORDER
            .into_iter()
            .filter(|part| {
                !saved.contains(part)
                    || carried.is_some_and(|carried| !carried.parts.contains(part))
            })
            .collect();

        if off.is_empty() {
            return Element::toned(words::all_on_the_taskbar(), Tone::Faint);
        }

        Element::Many(Many {
            count: off.len(),
            wide: Some(WIDE),
            tall: TALL + TWO_LINES * larger,
            is_a_table: false,
            picks: None,
            made: Rc::new(move |place| {
                let part = off[place];
                let tile = Element::Cell(Cell {
                    name: name_of(part).to_owned(),
                    icon: icon_of(part),
                    picture: None,
                    side: SIDE,
                    tone: Tone::Plain,
                    is_chosen: false,
                    means: Some(Message::Parts(Asked::Bring(part))),
                    menu: None,
                });
                let brought = Brought {
                    told: name_of(part).to_owned(),
                    carried: Rc::new(move |shuffle| Message::Parts(Asked::Carried(part, shuffle))),
                    looked_at: looked_at(part),
                };

                Element::Brought(brought, Box::new(tile))
            }),
            naming: None,
            named: None,
        })
    }

    fn carry(&mut self, part: Part, change: impl FnOnce(&[Part]) -> Vec<Part>) {
        let saved = &self.settings.panel.parts;
        let Some(arranging) = &mut self.arranging else {
            return;
        };

        let before = arranging
            .carried
            .as_ref()
            .map_or(saved, |carried| &carried.parts);
        let parts = change(before);

        arranging.looked_at = Some(part);
        arranging.carried = Some(Carried { part, parts });
    }

    fn keep_the_parts(&mut self, parts: Vec<Part>, desk: &mut Desk<Message>) {
        if parts != self.settings.panel.parts {
            self.change(|settings| settings.panel.parts = parts, desk);
        }
    }

    fn block_of(&self, part: Part, is_coming: bool) -> Block<Message> {
        Block {
            key: key_of(part).to_owned(),
            name: name_of(part).to_owned(),
            inner: self.within_the_part(part),
            is_a_space: matches!(part, Part::Space | Part::SecondSpace),
            is_coming,
            pressed: Message::Parts(Asked::Pressed(part)),
            looked_at: looked_at(part),
            cross: (
                Message::Parts(Asked::TakeOff(part)),
                words::take_it_off().to_owned(),
            ),
            carried: Rc::new(move |shuffle| Message::Parts(Asked::Carried(part, shuffle))),
        }
    }

    fn within_the_part(&self, part: Part) -> Vec<Docked<Message>> {
        const PROGRAMS_SHOWN: usize = 3;

        match part {
            Part::Start => vec![Docked::Knob(Knob {
                icon: Icon::Start,
                told: words::programs().to_owned(),
                leaf: start::NAME,
            })],

            Part::Desks => vec![self.pager().unwrap_or_else(|| stands_for(part))],

            Part::Windows => {
                let tiles: Vec<Docked<Message>> = self
                    .tiles()
                    .into_iter()
                    .take(PROGRAMS_SHOWN)
                    .map(without_its_name)
                    .collect();

                if tiles.is_empty() {
                    vec![stands_for(part)]
                } else {
                    tiles
                }
            }

            Part::Space | Part::SecondSpace => Vec::new(),
            Part::Line => vec![Docked::Parting],
            Part::Search => vec![search()],
            Part::ShowTheDesktop => vec![show_the_desktop()],
            Part::AllWindows => vec![all_windows()],
            Part::StaysLit => vec![stays_lit()],
            Part::Clipboard => vec![clipboard()],
            Part::Keyboard => vec![keyboard(&self.settings, self.layout)],

            Part::Signs => {
                let arrow = self.arrow();
                let mut signs: Vec<Docked<Message>> = self
                    .shelf
                    .signs(&arrow, |drawing| self.faces.as_ref()?.drawn(drawing));

                signs.push(Docked::Halves(self.halves(None)));
                signs
            }

            Part::Day | Part::Time => {
                let clock = self.clock(&[part]).unwrap_or_else(|| {
                    Told::Lines(
                        vec![(self.now.day().to_string(), Tone::Plain)],
                        String::new(),
                    )
                });

                vec![Docked::Halves(vec![Half {
                    leaf: missed::NAME,
                    parts: vec![clock],
                }])]
            }
        }
    }
}

pub fn name_of(part: Part) -> &'static str {
    match part {
        Part::Start => words::part_start(),
        Part::Desks => words::part_desks(),
        Part::Windows => words::programs(),
        Part::Space => words::part_space(),
        Part::SecondSpace => words::part_second_space(),
        Part::Line => words::part_line(),
        Part::Search => common::search(),
        Part::ShowTheDesktop => words::show_the_desktop(),
        Part::AllWindows => words::show_all_windows(),
        Part::StaysLit => words::part_stays_lit(),
        Part::Clipboard => words::part_clipboard(),
        Part::Keyboard => words::part_keyboard(),
        Part::Signs => words::part_signs(),
        Part::Day => words::part_day(),
        Part::Time => words::part_time(),
    }
}

pub fn about_of(part: Part) -> &'static str {
    match part {
        Part::Start => words::part_start_about(),
        Part::Desks => words::part_desks_about(),
        Part::Windows => words::part_windows_about(),
        Part::Space => words::part_space_about(),
        Part::SecondSpace => words::part_second_space_about(),
        Part::Line => words::part_line_about(),
        Part::Search => words::part_search_about(),
        Part::ShowTheDesktop => words::part_show_the_desktop_about(),
        Part::AllWindows => words::part_all_windows_about(),
        Part::StaysLit => words::part_stays_lit_about(),
        Part::Clipboard => words::part_clipboard_about(),
        Part::Keyboard => words::part_keyboard_about(),
        Part::Signs => words::part_signs_about(),
        Part::Day => words::part_day_about(),
        Part::Time => words::part_time_about(),
    }
}

const fn icon_of(part: Part) -> Icon {
    match part {
        Part::Start => Icon::Start,
        Part::Desks => Icon::Grid,
        Part::Windows => Icon::Windows,
        Part::Space | Part::SecondSpace => Icon::Exchange,
        Part::Line => Icon::Minus,
        Part::Search => Icon::Search,
        Part::ShowTheDesktop => Icon::Screen,
        Part::AllWindows => Icon::Windows,
        Part::StaysLit => Icon::Sun,
        Part::Clipboard => Icon::Paste,
        Part::Keyboard => Icon::Keys,
        Part::Signs => Icon::Sliders,
        Part::Day => Icon::Page,
        Part::Time => Icon::Clock,
    }
}

const fn key_of(part: Part) -> &'static str {
    match part {
        Part::Start => "part:start",
        Part::Desks => "part:desktops",
        Part::Windows => "part:windows",
        Part::Space => "part:space",
        Part::SecondSpace => "part:second-space",
        Part::Line => "part:line",
        Part::Search => "part:search",
        Part::ShowTheDesktop => "part:show-the-desktop",
        Part::AllWindows => "part:all-windows",
        Part::StaysLit => "part:stays-lit",
        Part::Clipboard => "part:clipboard",
        Part::Keyboard => "part:keyboard",
        Part::Signs => "part:signs",
        Part::Day => "part:day",
        Part::Time => "part:time",
    }
}

pub fn goes_on() -> bool {
    GOES_ON.load(Ordering::Relaxed)
}

pub fn goes_on_afterwards(is_arranging: bool) {
    GOES_ON.store(is_arranging, Ordering::Relaxed);
}

fn part_of(key: &str) -> Option<Part> {
    Part::IN_ORDER.into_iter().find(|part| key_of(*part) == key)
}

fn looked_at(part: Part) -> Rc<dyn Fn(bool) -> Message> {
    Rc::new(move |is_looked_at| Message::Parts(Asked::LookedAt(is_looked_at.then_some(part))))
}

fn without(parts: &[Part], part: Part) -> Vec<Part> {
    parts
        .iter()
        .copied()
        .filter(|other| *other != part)
        .collect()
}

fn moved(parts: &[Part], part: Part, place: usize) -> Vec<Part> {
    let mut parts = without(parts, part);

    let place = place.min(parts.len());

    parts.insert(place, part);
    parts
}

fn stepped(parts: &[Part], part: Part, by: isize) -> Vec<Part> {
    let Some(place) = parts.iter().position(|other| *other == part) else {
        return parts.to_vec();
    };

    moved(parts, part, place.saturating_add_signed(by))
}

fn keyed(parts: &[Part], part: Part, event: &KeyEvent, is_upright: bool) -> Option<Keyed> {
    let held = event.modifiers.without_locks();
    let by = match (event.key, is_upright) {
        (Key::Left, false) | (Key::Up, true) => -1,
        (Key::Right, false) | (Key::Down, true) => 1,
        _ => 0,
    };

    if by != 0 && held == Modifiers::CONTROL {
        return Some(Keyed {
            parts: stepped(parts, part, by),
            has_the_keys: None,
        });
    }

    if !matches!(event.key, Key::Delete | Key::Backspace) || !held.is_empty() {
        return None;
    }

    let place = parts.iter().position(|other| *other == part);
    let left = without(parts, part);
    let next = place.and_then(|place| left.get(place).or_else(|| left.last()));

    Some(Keyed {
        has_the_keys: next.copied(),
        parts: left,
    })
}

fn stands_for(part: Part) -> Docked<Message> {
    Docked::Small(Box::new(Small {
        key: format!("stands for {}", key_of(part)),
        sign: Sign {
            tone: Tone::Faint,
            ..Sign::of(icon_of(part))
        },
        told: name_of(part).to_owned(),
        leaf: None,
        order: None,
    }))
}

fn without_its_name(docked: Docked<Message>) -> Docked<Message> {
    match docked {
        Docked::Program(tile) => Docked::Program(Box::new(Tile {
            shows_its_name: false,
            ..*tile
        })),
        docked => docked,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_toolkit::{
        Crew, Docked, Offscreen,
        config::{Part, Settings},
        wayland::{Pointed, PointerButton},
        widgets::Measure,
    };

    use super::{Asked, Keyed, Tab, key_of, keyed, moved, name_of, part_of, stepped, without};
    use crate::{Message, Panel};

    const PARTS: [Part; 3] = [Part::Start, Part::Windows, Part::Time];

    fn an_arranged_bar() -> Offscreen<Panel> {
        let settings = Settings::default();
        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);

        let mut bar = Offscreen::of(panel, &settings, Measure::like(1.0, 8.0, 17.0));

        bar.is_sized(900, 48);
        bar.raises_what_opens();
        bar.says(Message::Parts(Asked::Begin));
        bar
    }

    fn middle_of(bar: &Offscreen<Panel>, part: Part) -> (f64, f64) {
        let at = bar.lies_at(name_of(part)).unwrap();

        (
            f64::from(at.x + at.width / 2.0),
            f64::from(at.y + at.height / 2.0),
        )
    }

    fn points(bar: &mut Offscreen<Panel>, (x, y): (f64, f64)) {
        bar.points(Pointed::Moved { x, y });
    }

    fn presses(bar: &mut Offscreen<Panel>) {
        bar.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
    }

    fn looked_at_in(bar: &Offscreen<Panel>) -> Option<Part> {
        bar.app().arranging.as_ref()?.looked_at
    }

    fn drawn_in_order(bar: &Offscreen<Panel>) -> Vec<Part> {
        let mut drawn: Vec<(f32, Part)> = Part::IN_ORDER
            .into_iter()
            .filter_map(|part| Some((bar.lies_at(name_of(part))?, part)))
            .filter(|(at, _)| at.y < 48.0)
            .map(|(at, part)| (at.x, part))
            .collect();

        drawn.sort_by(|left, right| left.0.total_cmp(&right.0));
        drawn.into_iter().map(|(_, part)| part).collect()
    }

    #[test]
    fn arranging_shows_each_part_of_the_bar_and_escape_leaves_it() {
        let mut bar = an_arranged_bar();

        assert!(bar.raised().is_some());
        assert_eq!(drawn_in_order(&bar), Settings::default().panel.parts);

        bar.types(&KeyEvent::pressed(Key::Escape, Modifiers::default()));

        assert!(bar.raised().is_none());
        assert!(bar.lies_at(name_of(Part::Space)).is_none());
    }

    #[test]
    fn what_stands_for_an_empty_part_is_not_taken_for_the_part_itself() {
        let bar = an_arranged_bar();
        let blocks = bar.app().arranged_bar().parts;
        let programs = blocks
            .iter()
            .find_map(|docked| match docked {
                Docked::Block(block) if block.key == key_of(Part::Windows) => Some(block),
                _ => None,
            })
            .unwrap();

        assert!(matches!(
            &programs.inner[..],
            [Docked::Small(small)] if small.key != programs.key
        ));
    }

    #[test]
    fn a_right_click_leaves_the_arranging_be_and_tab_walks_the_parts() {
        let tab = KeyEvent::pressed(Key::Tab, Modifiers::default());
        let mut bar = an_arranged_bar();

        let clock = middle_of(&bar, Part::Time);

        points(&mut bar, clock);
        bar.points(Pointed::Pressed {
            button: PointerButton::Right,
            at: 0,
        });
        bar.points(Pointed::Released {
            button: PointerButton::Right,
        });

        assert!(bar.raised().is_some());

        bar.types(&tab);

        assert_eq!(looked_at_in(&bar), Some(Part::Start));

        bar.types(&tab);

        assert_eq!(looked_at_in(&bar), Some(Part::Windows));
    }

    fn says(bar: &Offscreen<Panel>, wanted: &str) -> bool {
        let leaf = bar.app().arranging_leaf().unwrap();

        format!("{:?}", leaf.view).contains(wanted)
    }

    #[test]
    fn a_locked_bar_can_be_edited_all_the_same_and_shows_one_page_at_a_time() {
        let mut settings = Settings::default();

        settings.panel.is_locked = true;

        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);
        let mut bar = Offscreen::of(panel, &settings, Measure::like(1.0, 8.0, 17.0));

        bar.is_sized(900, 48);
        bar.raises_what_opens();
        bar.says(Message::Parts(Asked::Begin));

        assert!(!says(&bar, "Position"));

        bar.says(Message::Parts(Asked::Turned(Tab::Look)));

        assert!(says(&bar, "Position"));
        assert!(!says(&bar, "Hide automatically"));

        bar.says(Message::Parts(Asked::Pressed(Part::Windows)));

        assert!(says(&bar, "Group windows by app"));
    }

    #[test]
    fn a_part_is_carried_along_the_bar_while_the_leaf_stays() {
        let mut bar = an_arranged_bar();

        let start = middle_of(&bar, Part::Start);
        let (x, y) = middle_of(&bar, Part::Time);

        points(&mut bar, (x, y));
        presses(&mut bar);
        points(&mut bar, (x - 12.0, y));
        points(&mut bar, start);
        points(&mut bar, (start.0 - 1.0, start.1));

        assert!(bar.raised().is_some());
        assert_eq!(drawn_in_order(&bar)[0], Part::Time);
        assert_eq!(
            bar.app().settings.panel.parts,
            Settings::default().panel.parts
        );
    }

    #[test]
    fn a_part_that_is_off_is_brought_onto_the_bar_and_taken_away_again() {
        let mut bar = an_arranged_bar();

        let (x, y) = middle_of(&bar, Part::Desks);
        let between = middle_of(&bar, Part::Space);

        points(&mut bar, (x, y));
        presses(&mut bar);
        points(&mut bar, (x - 12.0, y));
        points(&mut bar, between);

        let brought = bar.app().arranged_bar().parts.len();

        assert_eq!(brought, Settings::default().panel.parts.len() + 1);

        points(&mut bar, (x, y));
        bar.points(Pointed::Released {
            button: PointerButton::Left,
        });

        assert_eq!(
            bar.app().arranged_bar().parts.len(),
            Settings::default().panel.parts.len()
        );
        assert!(bar.raised().is_some());
    }

    #[test]
    fn a_part_dragged_off_the_bar_is_removed_once_it_is_let_go_and_can_be_brought_back_before() {
        let mut bar = an_arranged_bar();

        let (x, y) = middle_of(&bar, Part::Time);
        let is_on_the_bar = |bar: &Offscreen<Panel>| drawn_in_order(bar).contains(&Part::Time);

        points(&mut bar, (x, y));
        presses(&mut bar);
        points(&mut bar, (x - 12.0, y));
        points(&mut bar, (x - 12.0, 48.0 + 12.0));

        assert!(is_on_the_bar(&bar));

        points(&mut bar, (x - 12.0, 48.0 + 60.0));

        assert!(!is_on_the_bar(&bar));
        assert!(says(&bar, name_of(Part::Time)));

        points(&mut bar, (x - 12.0, y));

        assert!(is_on_the_bar(&bar));

        points(&mut bar, (x - 12.0, 48.0 + 60.0));

        assert_eq!(
            bar.app().settings.panel.parts,
            Settings::default().panel.parts
        );

        bar.points(Pointed::Released {
            button: PointerButton::Left,
        });

        assert!(!is_on_the_bar(&bar));
        assert_eq!(
            bar.app().settings.panel.parts,
            without(&Settings::default().panel.parts, Part::Time)
        );
        assert!(bar.raised().is_some());
    }

    #[test]
    fn control_and_an_arrow_move_a_part_and_delete_takes_it_off_and_keeps_the_keys_near() {
        let control = |key| KeyEvent::pressed(key, Modifiers::CONTROL);
        let bare = |key| KeyEvent::pressed(key, Modifiers::default());
        let moved_to = |parts: &[Part], has_the_keys| {
            Some(Keyed {
                parts: parts.to_vec(),
                has_the_keys,
            })
        };

        assert_eq!(
            keyed(&PARTS, Part::Windows, &control(Key::Left), false),
            moved_to(&[Part::Windows, Part::Start, Part::Time], None)
        );
        assert_eq!(
            keyed(&PARTS, Part::Windows, &control(Key::Down), true),
            moved_to(&[Part::Start, Part::Time, Part::Windows], None)
        );
        assert_eq!(
            keyed(&PARTS, Part::Windows, &control(Key::Down), false),
            None
        );
        assert_eq!(keyed(&PARTS, Part::Windows, &bare(Key::Left), false), None);
        assert_eq!(
            keyed(&PARTS, Part::Windows, &bare(Key::Delete), false),
            moved_to(&[Part::Start, Part::Time], Some(Part::Time))
        );
        assert_eq!(
            keyed(&PARTS, Part::Time, &bare(Key::Backspace), false),
            moved_to(&[Part::Start, Part::Windows], Some(Part::Windows))
        );
    }

    #[test]
    fn a_part_moves_to_the_place_it_is_carried_to_and_no_further_than_the_end() {
        assert_eq!(
            moved(&PARTS, Part::Time, 0),
            [Part::Time, Part::Start, Part::Windows]
        );
        assert_eq!(
            moved(&PARTS, Part::Start, 9),
            [Part::Windows, Part::Time, Part::Start]
        );
        assert_eq!(
            moved(&PARTS, Part::Day, 1),
            [Part::Start, Part::Day, Part::Windows, Part::Time]
        );
    }

    #[test]
    fn a_key_moves_a_part_by_one_and_stops_at_both_ends() {
        assert_eq!(
            stepped(&PARTS, Part::Windows, -1),
            [Part::Windows, Part::Start, Part::Time]
        );
        assert_eq!(stepped(&PARTS, Part::Start, -1), PARTS);
        assert_eq!(stepped(&PARTS, Part::Time, 1), PARTS);
        assert_eq!(stepped(&PARTS, Part::Day, 1), PARTS);
        assert_eq!(without(&PARTS, Part::Windows), [Part::Start, Part::Time]);
    }

    #[test]
    fn every_part_is_known_again_by_its_key() {
        for part in Part::IN_ORDER {
            assert_eq!(part_of(key_of(part)), Some(part));
        }

        assert_eq!(part_of("part:nothing"), None);
    }
}
