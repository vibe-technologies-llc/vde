use std::sync::Arc;

use parking_lot::Mutex;
use vde_core::{Key, KeyEvent, Modifiers};
use vde_emoji::{Book, Tone, Tones};
use vde_toolkit::{
    App, Desk, Input, Wish,
    config::Settings,
    wayland::{Caret, Copied, Pasting, PointerButton},
    widgets::{Measure, Rect},
};
use vde_words::Language;

use super::{
    Message, OpensAt, Part, Picker, Remembered,
    layout::VIEW,
    shown::{Line, Tab},
};
use crate::{Gives, Keeper, kept::Shelf, pinned::Pinned};

const WHOLE: Rect = Rect::new(0.0, 0.0, 1200.0, 800.0);

#[derive(Clone, Default)]
struct Given {
    inserted: Arc<Mutex<Vec<String>>>,
    copied: Arc<Mutex<Vec<Arc<Copied>>>>,
}

struct Trial {
    picker: Picker,
    remembered: Remembered,
    given: Given,
    desk: Desk<Message>,
}

impl Gives for Given {
    fn give(&self, copied: &Arc<Copied>) {
        self.copied.lock().push(Arc::clone(copied));
    }

    fn give_nothing(&self) {}

    fn paste(&self, _: Pasting) {}

    fn insert(&self, text: &str, _: Pasting) {
        self.inserted.lock().push(text.to_owned());
    }
}

impl Trial {
    fn having_used(used: &[&str]) -> Self {
        Self::of(used, Some(Pasting::Usual), OpensAt::Pointer((100, 100)))
    }

    fn of(used: &[&str], pastes: Option<Pasting>, opens_at: OpensAt) -> Self {
        let keeper = Arc::<Keeper>::default();
        let given = Given::default();
        let remembered = Remembered::default();
        let book = Arc::new(Book::in_language(Language::English));

        *keeper.shelf.lock() = Shelf::with(Pinned::nowhere());
        *keeper.giver.lock() = Some(Box::new(given.clone()));
        remembered.uses(used);

        Self {
            picker: Picker::new(keeper, book, remembered.clone(), pastes, 25, opens_at),
            remembered,
            given,
            desk: Desk::default(),
        }
    }

    fn hears(&mut self, input: Input<'_>) {
        self.picker.hears(input, WHOLE, &measure(), &mut self.desk);
    }

    fn strikes(&mut self, key: Key, modifiers: Modifiers) {
        let mut event = KeyEvent::pressed(key, modifiers);

        if let Key::Letter(letter) = key
            && modifiers.is_empty()
        {
            event.text = letter.to_string();
        }

        self.hears(Input::Key(&event));
    }

    fn strike(&mut self, key: Key) {
        self.strikes(key, Modifiers::NONE);
    }

    fn types(&mut self, said: &str) {
        for letter in said.chars() {
            self.strike(Key::Letter(letter));
        }
    }

    fn clicks(&mut self, part: Part, button: PointerButton) {
        let laid = self.picker.laid(WHOLE, &measure());
        let rect = match part {
            Part::Cell(at) => laid.cells.iter().find(|(cell, _)| *cell == at).unwrap().1,
            Part::Tab(tab) => laid.tabs[tab],
            Part::Tone(tone) => laid.tones.unwrap().tones[tone],
            Part::ForEvery => laid.tones.unwrap().switch,
            _ => Rect::new(0.0, 0.0, 2.0, 2.0),
        };
        let at = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);

        self.hears(Input::Pointed(Some(at)));
        self.hears(Input::Pressed(at, button));
        self.hears(Input::Released(at, button));
    }

    fn chosen(&self) -> &str {
        &self.picker.cell(self.picker.chosen).unwrap().text
    }

    fn inserted(&self) -> Vec<String> {
        self.given.inserted.lock().clone()
    }

    fn is_closed(&self) -> bool {
        self.desk.wishes().contains(&Wish::Close)
    }

    fn sees_what_is_chosen(&self) -> bool {
        let laid = self.picker.laid(WHOLE, &measure());

        laid.cells.iter().any(|(at, cell)| {
            *at == self.picker.chosen
                && cell.y >= laid.view.y
                && cell.bottom() <= laid.view.bottom()
        })
    }
}

fn measure() -> Measure {
    Measure::like(1.0, 7.0, 16.0)
}

#[test]
fn what_was_used_last_is_chosen_at_once_and_goes_in_with_enter() {
    let mut trial = Trial::having_used(&["🎉", "😂"]);

    assert_eq!(trial.chosen(), "😂");

    trial.strike(Key::Enter);

    assert_eq!(trial.inserted(), ["😂"]);
    assert!(trial.is_closed());
    assert_eq!(
        trial.remembered.now().latest().collect::<Vec<_>>(),
        ["😂", "🎉"]
    );
}

#[test]
fn digits_put_in_those_used_lately_only_while_nothing_is_typed() {
    let mut trial = Trial::having_used(&["🎉", "😂"]);

    trial.types("3");

    assert!(trial.inserted().is_empty() && trial.picker.field.text.is_empty());

    trial.types("2");

    assert_eq!(trial.inserted(), ["🎉"]);

    let mut trial = Trial::having_used(&["🎉", "😂"]);

    trial.types("/2");

    assert!(trial.inserted().is_empty());
    assert_eq!(trial.picker.query(), "2");

    let mut trial = Trial::having_used(&[]);

    assert_eq!(trial.chosen(), "😀");

    trial.types("2");

    assert_eq!(trial.picker.query(), "2");
}

#[test]
fn what_is_typed_is_found_and_escape_steps_back_before_it_closes() {
    let mut trial = Trial::having_used(&["🎉"]);

    trial.types("red heart");

    assert_eq!(trial.chosen(), "❤️");

    trial.strike(Key::Escape);

    assert!(!trial.is_closed());
    assert_eq!(trial.chosen(), "🎉");

    trial.types("qwzt");

    assert!(trial.picker.shown().cells.is_empty());

    trial.strike(Key::Enter);
    trial.strike(Key::Down);
    trial.strike(Key::Right);
    trial.strikes(Key::Enter, Modifiers::SHIFT);

    assert!(!trial.is_closed());

    trial.strike(Key::Escape);
    trial.strike(Key::Escape);

    assert!(trial.is_closed());
    assert!(trial.inserted().is_empty());
}

#[test]
fn several_are_gathered_and_go_in_together_however_it_is_closed() {
    let mut trial = Trial::having_used(&["🎉", "😂"]);

    trial.strikes(Key::Enter, Modifiers::CONTROL);
    trial.strike(Key::Right);
    trial.strikes(Key::Enter, Modifiers::CONTROL);

    assert!(trial.inserted().is_empty() && !trial.is_closed());

    trial.clicks(Part::Outside, PointerButton::Left);

    assert_eq!(trial.inserted(), ["😂🎉"]);

    let mut trial = Trial::having_used(&["🎉"]);

    trial.strikes(Key::Enter, Modifiers::CONTROL);
    drop(trial.picker);

    assert_eq!(*trial.given.inserted.lock(), ["🎉"]);
}

#[test]
fn the_arrows_go_from_line_to_line_and_keep_what_is_chosen_in_sight() {
    let mut trial = Trial::having_used(&["🎉", "😂"]);

    trial.strike(Key::Right);
    trial.strike(Key::Down);

    assert_eq!(trial.chosen(), "😃");

    trial.strike(Key::Down);
    trial.strike(Key::Up);
    trial.strike(Key::Up);

    assert_eq!(trial.chosen(), "🎉");

    for _ in 0..400 {
        trial.strike(Key::Down);

        assert!(trial.sees_what_is_chosen());
    }

    let shown = trial.picker.shown();
    let last = shown.lines.last().unwrap().line.cells();

    assert!(last.contains(&trial.picker.chosen));

    for _ in 0..90 {
        trial.strike(Key::PageUp);

        assert!(trial.sees_what_is_chosen());
    }

    assert_eq!(trial.picker.scrolled, 0.0);
}

#[test]
fn a_group_is_turned_to_by_tab_and_by_a_click_and_the_strip_says_which_is_seen() {
    let mut trial = Trial::having_used(&["🎉"]);

    for tab in 1..Tab::ALL.len() {
        trial.strike(Key::Tab);

        assert_eq!(trial.picker.tab(), Some(tab));
        assert!(trial.sees_what_is_chosen());
    }

    trial.strike(Key::Tab);

    assert_eq!(trial.picker.tab(), Some(0));

    trial.strikes(Key::Tab, Modifiers::SHIFT);

    assert_eq!(trial.picker.tab(), Some(Tab::ALL.len() - 1));

    trial.types("sun");

    assert_eq!(trial.picker.tab(), None);

    trial.clicks(Part::Tab(1), PointerButton::Left);

    assert_eq!(trial.picker.tab(), Some(1));
    assert!(trial.picker.field.text.is_empty());
}

#[test]
fn a_tone_is_chosen_put_in_and_worn_from_then_on_by_one_or_by_all() {
    let dark = Some(Tones::Both(Tone::Dark));
    let mut trial = Trial::having_used(&["👍"]);

    trial.strikes(Key::Enter, Modifiers::SHIFT);
    trial.clicks(Part::Tone(5), PointerButton::Left);

    assert_eq!(trial.inserted(), ["👍🏿"]);
    assert_eq!(trial.remembered.now().tones_of("👍"), dark);
    assert_eq!(trial.remembered.now().tones_of("👋"), None);

    let mut trial = Trial::having_used(&["👍"]);

    trial.strikes(Key::Enter, Modifiers::SHIFT);
    trial.strike(Key::Right);
    trial.strike(Key::Down);
    trial.strike(Key::Enter);
    trial.strike(Key::Up);
    trial.strikes(Key::Enter, Modifiers::CONTROL);

    assert!(trial.picker.toning.is_none());
    assert_eq!(trial.chosen(), "👍🏻");
    assert!(trial.remembered.now().tones_on_every().is_some());

    trial.strikes(Key::Enter, Modifiers::SHIFT);

    assert_eq!(trial.picker.toning.as_ref().unwrap().chosen, 1);

    trial.strike(Key::Escape);

    assert!(trial.picker.toning.is_none() && !trial.is_closed());

    trial.types("rocket");
    trial.strikes(Key::Enter, Modifiers::SHIFT);

    assert!(trial.picker.toning.is_none());
}

#[test]
fn each_of_two_people_gets_a_tone_of_their_own() {
    let apart = Some(Tones::Each(Tone::Light, Tone::Dark));
    let mut trial = Trial::having_used(&["🤝"]);

    trial.strikes(Key::Enter, Modifiers::SHIFT);

    let laid = trial.picker.laid(WHOLE, &measure()).tones.unwrap();

    assert_eq!(laid.tones.len(), 26);
    assert!(laid.tones.iter().all(|tone| {
        tone.x >= laid.card.x && tone.right() <= laid.card.right() && tone.bottom() <= laid.switch.y
    }));

    trial.clicks(Part::Tone(5), PointerButton::Left);

    assert_eq!(trial.inserted(), ["🫱🏻\u{200d}🫲🏿"]);
    assert_eq!(trial.remembered.now().tones_of("🤝"), apart);

    let mut again = Trial::having_used(&["🤝"]);

    again.remembered.wears("🤝", apart, false);
    again.picker.look_again();
    again.strikes(Key::Enter, Modifiers::SHIFT);

    assert_eq!(again.picker.toning.as_ref().unwrap().chosen, 5);
}

#[test]
fn the_tones_of_two_people_are_walked_as_a_grid_by_keys() {
    let mut trial = Trial::having_used(&["🤝"]);
    let chosen = |trial: &Trial| trial.picker.toning.as_ref().unwrap().chosen;

    trial.strikes(Key::Enter, Modifiers::SHIFT);
    trial.strike(Key::Left);
    trial.strike(Key::Up);

    assert_eq!(chosen(&trial), 0);

    trial.strike(Key::Down);

    assert_eq!(chosen(&trial), 6);

    trial.strike(Key::Left);

    assert_eq!(chosen(&trial), 6);

    for _ in 0..3 {
        trial.strike(Key::Down);
    }

    assert_eq!(chosen(&trial), 21);
    assert!(!trial.picker.toning.as_ref().unwrap().is_on_the_switch);

    trial.strike(Key::Down);

    assert!(trial.picker.toning.as_ref().unwrap().is_on_the_switch);

    trial.strike(Key::Up);
    trial.strike(Key::Right);
    trial.strike(Key::Enter);

    assert_eq!(
        trial.remembered.now().tones_of("🤝"),
        Some(Tones::Each(Tone::Dark, Tone::MediumLight))
    );
}

#[test]
fn what_is_used_often_leads_the_row_and_takes_the_first_numbers() {
    let mut trial = Trial::having_used(&["🎉", "🔥", "🎉", "😂", "👍"]);

    let first: Vec<&str> = trial.picker.shown().cells[..4]
        .iter()
        .map(|cell| cell.plain)
        .collect();

    assert_eq!(first, ["🎉", "👍", "😂", "🔥"]);

    trial.strikes(Key::Enter, Modifiers::SHIFT);
    trial.strike(Key::Escape);
    trial.strikes(Key::Letter('2'), Modifiers::NONE);

    assert_eq!(trial.inserted(), ["👍"]);
}

#[test]
fn a_letter_goes_in_large_with_shift_and_is_remembered_so() {
    let mut trial = Trial::having_used(&[]);

    trial.types("é");
    trial.strikes(Key::Enter, Modifiers::SHIFT);

    assert_eq!(trial.inserted(), ["É"]);

    let used = trial.remembered.now().latest().next().unwrap().to_owned();
    let again = Trial::having_used(&[&used]);

    assert_eq!(again.chosen(), "É");
}

#[test]
fn letters_stand_in_a_line_behind_the_one_they_are_made_of() {
    let trial = Trial::having_used(&[]);
    let shown = trial.picker.shown();
    let lines: Vec<_> = shown
        .lines
        .iter()
        .filter_map(|placed| match &placed.line {
            Line::Letters(letter, cells) => Some((*letter, cells.clone())),
            _ => None,
        })
        .collect();

    assert_eq!(lines[0].0, Some('a'));
    assert_eq!(lines[1].0, None);
    assert!(
        lines
            .iter()
            .all(|(_, cells)| shown.cells[cells.start].column == 1 && cells.len() < 8)
    );
}

#[test]
fn where_nothing_is_typed_into_it_is_copied() {
    let mut trial = Trial::of(&["🎉"], None, OpensAt::Pointer((100, 100)));

    trial.strike(Key::Enter);

    assert!(trial.inserted().is_empty());
    assert_eq!(
        trial.given.copied.lock()[0].of("text/plain"),
        Some("🎉".as_bytes())
    );

    let mut trial = Trial::of(&["🎉"], None, OpensAt::Pointer((100, 100)));

    trial.strikes(Key::Enter, Modifiers::CONTROL);
    trial.strikes(Key::Enter, Modifiers::CONTROL);
    trial.strikes(Key::Letter('c'), Modifiers::CONTROL);

    assert!(trial.is_closed());
    assert_eq!(
        trial
            .given
            .copied
            .lock()
            .last()
            .and_then(|last| last.of("text/plain").map(<[u8]>::to_vec)),
        Some("🎉".as_bytes().to_vec())
    );

    let mut trial = Trial::having_used(&["🎉"]);

    trial.strikes(Key::Letter('c'), Modifiers::CONTROL);

    assert!(trial.inserted().is_empty() && trial.is_closed());
    assert_eq!(trial.given.copied.lock().len(), 1);
}

#[test]
fn it_hangs_below_the_text_cursor_and_above_it_where_there_is_no_room() {
    let caret = |x, y| {
        OpensAt::Caret(Caret {
            x,
            y,
            width: 1,
            height: 20,
        })
    };
    let card = |opens_at| {
        Trial::of(&[], None, opens_at)
            .picker
            .laid(WHOLE, &measure())
            .card
    };

    let below = card(caret(400, 100));
    let above = card(caret(400, 700));

    assert_eq!((below.x, below.y), (370.0, 126.0));
    assert_eq!(above.bottom(), 694.0);

    for (x, y) in [(0, 0), (1199, 799), (0, 400), (1199, 400)] {
        for opens_at in [caret(x, y), OpensAt::Pointer((x, y))] {
            let card = card(opens_at);

            assert!(card.x >= 8.0 && card.right() <= WHOLE.right() - 8.0);
            assert!(card.y >= 8.0 && card.bottom() <= WHOLE.bottom() - 8.0);
        }
    }
}

#[test]
fn where_the_text_cursor_is_not_known_it_lies_over_the_middle_of_the_window() {
    let window = |x, y, width, height| Some(vde_core::Rect::new(x, y, width, height));
    let card = |opens_at| {
        Trial::of(&[], None, opens_at)
            .picker
            .laid(WHOLE, &measure())
            .card
    };

    let caret = Caret {
        x: 400,
        y: 100,
        width: 1,
        height: 20,
    };

    assert_eq!(
        OpensAt::of(Some(caret), window(0, 0, 600, 600), (1, 2)),
        OpensAt::Caret(caret)
    );
    assert_eq!(OpensAt::of(None, None, (1, 2)), OpensAt::Pointer((1, 2)));

    let middle = card(OpensAt::of(None, window(200, 100, 800, 600), (1, 2)));

    assert_eq!(
        (
            middle.x + middle.width / 2.0,
            middle.y + middle.height / 2.0
        ),
        (600.0, 400.0)
    );

    for (x, y, width, height) in [(-300, -300, 320, 320), (1100, 700, 400, 400)] {
        let card = card(OpensAt::of(None, window(x, y, width, height), (600, 400)));

        assert!(card.x >= 8.0 && card.right() <= WHOLE.right() - 8.0);
        assert!(card.y >= 8.0 && card.bottom() <= WHOLE.bottom() - 8.0);
    }
}

#[test]
fn the_bar_beside_the_grid_is_dragged_to_any_place() {
    let mut trial = Trial::having_used(&["🎉"]);

    let laid = trial.picker.laid(WHOLE, &measure());
    let x = laid.lane.x + 2.0;

    trial.hears(Input::Pressed(
        (x, laid.view.bottom() - 1.0),
        PointerButton::Left,
    ));

    assert_eq!(trial.picker.scrolled, trial.picker.most_scrolled());

    trial.hears(Input::Pointed(Some((x, laid.view.y))));

    assert_eq!(trial.picker.scrolled, 0.0);

    trial.hears(Input::Pointed(Some((x, laid.view.y + VIEW / 2.0))));
    trial.hears(Input::Released((x, laid.view.y), PointerButton::Left));

    let middle = trial.picker.scrolled;

    trial.hears(Input::Pointed(Some((x, laid.view.y))));

    assert!(middle > 1000.0);
    assert_eq!(trial.picker.scrolled, middle);
}

#[test]
fn the_emoji_grow_with_the_text_and_stay_clear_of_one_another_and_of_the_edge() {
    const GROWS: f32 = 1.5;

    let mut settings = Settings::default();

    settings.text.size = f64::from(GROWS);

    let mut trial = Trial::having_used(&["🎉", "🔥"]);

    let usual = trial.picker.laid(WHOLE, &measure());

    trial.picker.settled(&settings, &mut Desk::default());

    let large = trial.picker.laid(WHOLE, &measure());

    assert_eq!(large.card.width, usual.card.width * GROWS);
    assert_eq!(large.view.height, usual.view.height * GROWS);
    assert!(large.card.right() <= WHOLE.right() && large.card.bottom() <= WHOLE.bottom());

    for ((_, small), (_, grown)) in usual.cells.iter().zip(&large.cells) {
        assert_eq!(
            (grown.width, grown.height),
            (small.width * GROWS, small.height * GROWS)
        );
    }

    for beside in large.cells[..2].windows(2) {
        assert_eq!(beside[0].1.right(), beside[1].1.x);
    }
}

#[test]
fn an_emoji_of_one_letter_is_drawn_as_a_picture_and_goes_in_as_it_is() {
    let mut trial = Trial::having_used(&[]);

    trial.types("sailboat");

    let cell = trial.picker.cell(trial.picker.chosen).unwrap();

    assert_eq!(cell.as_a_picture(&cell.text), "⛵\u{fe0f}");

    trial.strike(Key::Enter);

    assert_eq!(trial.inserted(), ["⛵"]);

    let mut trial = Trial::having_used(&[]);

    trial.types("→");

    let cell = trial.picker.cell(trial.picker.chosen).unwrap();

    assert_eq!(cell.as_a_picture(&cell.text), cell.text);
}

#[test]
fn emoji_picker_passes_the_window_check() {
    let trial = Trial::having_used(&["😀", "🚀", "☕"]);
    let mut window = vde_toolkit::Offscreen::of(
        trial.picker,
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(420, 480);
    window.check().assert_clean();
}
