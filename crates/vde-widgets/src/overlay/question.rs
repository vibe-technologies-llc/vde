use vde_core::{Key, KeyEvent, Modifiers, Rgb, Stroke};

use super::{Room, draw_choice};
use crate::{Entrance, Ink, Measure, Rect, Size, Sketch, words};

const WIDTH: f32 = 300.0;
const PADDING: f32 = 14.0;
const BUTTON: f32 = 28.0;
const BESIDE: f32 = 13.0;
const MOST_LINES: usize = 6;
const WIDEST_LINES: f32 = 560.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question<T> {
    pub asked: String,
    pub about: String,
    pub yes: String,
    pub means: T,
    pub(crate) no: String,
    pub(crate) lines: Vec<String>,
    other: Option<(String, T)>,
    chosen: Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Other,
    No,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Laid {
    card: Rect,
    asked: Rect,
    about: Rect,
    lines: Rect,
    yes: Rect,
    other: Option<Rect>,
    no: Rect,
}

impl<T> Question<T> {
    pub fn new(asked: String, about: String, yes: &str, means: T) -> Self {
        Self {
            asked,
            about,
            yes: yes.to_owned(),
            means,
            no: words::keep().to_owned(),
            lines: Vec::new(),
            other: None,
            chosen: Answer::Yes,
        }
    }

    pub fn or(self, no: &str) -> Self {
        Self {
            no: no.to_owned(),
            ..self
        }
    }

    pub fn or_else(self, other: &str, means: T) -> Self {
        Self {
            other: Some((other.to_owned(), means)),
            ..self
        }
    }

    pub fn answered(self, answer: Answer) -> Option<T> {
        match answer {
            Answer::Yes => Some(self.means),
            Answer::Other => self.other.map(|(_, means)| means),
            Answer::No => None,
        }
    }

    pub fn showing(self, lines: impl Iterator<Item = String>) -> Self {
        let mut shown: Vec<String> = lines.take(MOST_LINES + 1).collect();

        if shown.len() > MOST_LINES {
            shown.truncate(MOST_LINES - 1);
            shown.push(words::more_not_shown().to_owned());
        }

        Self {
            lines: shown,
            ..self
        }
    }

    pub fn unless_sure(self) -> Self {
        Self {
            chosen: Answer::No,
            ..self
        }
    }

    pub(crate) fn answer_to_be_given(&self) -> &str {
        match (self.chosen, &self.other) {
            (Answer::Yes, _) => &self.yes,
            (Answer::Other, Some((other, _))) => other,
            (Answer::Other, None) | (Answer::No, _) => &self.no,
        }
    }

    pub fn typed(&mut self, event: &KeyEvent) -> Option<Answer> {
        let event = &*event.on_the_main_keys();
        let held = event.modifiers.without_locks();

        if event.stroke == Stroke::Release || !(held & !Modifiers::SHIFT).is_empty() {
            return None;
        }

        match event.key {
            Key::Escape | Key::Letter('n') => Some(Answer::No),
            Key::Letter('y') => Some(Answer::Yes),
            Key::Enter | Key::Letter(' ') => Some(self.chosen),

            Key::Left => {
                self.chosen = self.beside_the_chosen(false);
                None
            }

            Key::Tab | Key::Right => {
                self.chosen = self.beside_the_chosen((held & Modifiers::SHIFT).is_empty());
                None
            }

            _ => None,
        }
    }

    const fn beside_the_chosen(&self, is_onward: bool) -> Answer {
        match (self.chosen, self.other.is_some(), is_onward) {
            (Answer::Yes, true, false) | (Answer::No, true, true) => Answer::Other,
            (Answer::Yes, _, _) | (Answer::Other, _, false) => Answer::No,
            (Answer::No | Answer::Other, _, _) => Answer::Yes,
        }
    }

    pub fn answer_at(&self, x: f32, y: f32, room: &Room, measure: &Measure) -> Option<Answer> {
        let laid = self.laid_out(room, measure);

        if laid.yes.holds(x, y) {
            Some(Answer::Yes)
        } else if laid.other.is_some_and(|other| other.holds(x, y)) {
            Some(Answer::Other)
        } else if laid.no.holds(x, y) || !laid.card.holds(x, y) {
            Some(Answer::No)
        } else {
            None
        }
    }

    pub fn names_of_its_answers(&self) -> Vec<(Answer, &str)> {
        let other = self
            .other
            .as_ref()
            .map(|(name, _)| (Answer::Other, name.as_str()));

        [(Answer::No, self.no.as_str())]
            .into_iter()
            .chain(other)
            .chain([(Answer::Yes, self.yes.as_str())])
            .collect()
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn card(&self, room: &Room, measure: &Measure) -> Rect {
        self.laid_out(room, measure).card
    }

    pub fn answers(&self, room: &Room, measure: &Measure) -> Vec<(Answer, &str, Rect, bool)> {
        let laid = self.laid_out(room, measure);
        let other = self
            .other
            .as_ref()
            .zip(laid.other)
            .map(|((name, _), rect)| (Answer::Other, name.as_str(), rect));

        [(Answer::Yes, self.yes.as_str(), laid.yes)]
            .into_iter()
            .chain(other)
            .chain([(Answer::No, self.no.as_str(), laid.no)])
            .map(|(answer, name, rect)| (answer, name, rect, answer == self.chosen))
            .collect()
    }

    pub fn draw(&self, room: &Room, on: &mut Sketch<'_>) {
        const BLACK: Rgb = Rgb::new(0, 0, 0);
        const DIM: f32 = 0.35;

        let laid = self.laid_out(room, on.measure);
        let wear = *on.wear;

        let radius = on.of(7.0);

        on.enter(Entrance::Question, (0.0, -6.0));

        if let Some(from) = room.from {
            draw_the_hook(from, laid.card, on);
        } else {
            on.faded(room.window, BLACK, DIM, 0.0);
        }

        on.card(laid.card, wear.raised, on.of(10.0));
        on.left(
            laid.asked,
            &self.asked,
            Ink::of(wear.text, wear.raised).bold(),
        );
        on.left(
            laid.about,
            &self.about,
            Ink::of(wear.faint, wear.raised).small(),
        );
        self.draw_the_lines(laid.lines, on);

        for (answer, name, rect, is_chosen) in self.answers(room, on.measure) {
            draw_choice(rect, name, answer == Answer::Yes, is_chosen, radius, on);
        }

        on.entered();
    }

    fn draw_the_lines(&self, rect: Rect, on: &mut Sketch<'_>) {
        if self.lines.is_empty() {
            return;
        }

        let wear = *on.wear;
        let tall = on.measure.code.height;
        let inner = Rect {
            x: rect.x + on.of(9.0),
            y: rect.y + on.of(6.0),
            width: rect.width - 2.0 * on.of(9.0),
            height: tall,
        };

        on.fill(rect, wear.ground, on.of(6.0));

        for (place, line) in self.lines.iter().enumerate() {
            on.left(
                inner.moved(0.0, tall * place as f32),
                line,
                Ink::of(wear.text, wear.ground).sized(Size::Code),
            );
        }
    }

    fn laid_out(&self, room: &Room, measure: &Measure) -> Laid {
        const ABOVE: f32 = 0.38;

        let padding = measure.of(PADDING);
        let line = measure.plain.height + measure.of(3.0);
        let button = |text: &str| measure.width_of(text) + 2.0 * measure.of(BESIDE);
        let tall = measure.of(BUTTON).max(measure.plain.height + 4.0);
        let gap = measure.of(8.0);
        let yes = button(&self.yes);
        let no = button(&self.no);
        let between = (tall / 4.0).round();
        let other = self.other.as_ref().map(|(name, _)| button(name));
        let beside_both = other.map_or(0.0, |other| other + between);
        let widest = self
            .lines
            .iter()
            .map(|line| measure.width_in(Size::Code, line) + 2.0 * measure.of(9.0))
            .fold(0.0, f32::max)
            .min(measure.of(WIDEST_LINES));
        let lines = if self.lines.is_empty() {
            0.0
        } else {
            self.lines.len() as f32 * measure.code.height + 2.0 * measure.of(6.0)
        };

        let width = measure
            .of(WIDTH)
            .max(measure.width_in(Size::Small, &self.about) + 2.0 * padding)
            .max(measure.width_as(Size::Plain, true, &self.asked) + 2.0 * padding)
            .max(widest + 2.0 * padding)
            .max(no + between + beside_both + yes + 2.0 * padding)
            .min(room.window.width - 2.0 * gap)
            .round();
        let below = if lines > 0.0 {
            lines + padding * 0.5
        } else {
            0.0
        };
        let about = if self.about.is_empty() { 0.0 } else { line };

        let height = line + about + below + tall + 2.5 * padding;

        let (left, top) = match room.from {
            Some(from) => (from.x + from.width / 2.0 - measure.of(60.0), from.bottom()),
            None => (
                (room.window.width - width) / 2.0,
                room.body.y + (room.body.height - height) * ABOVE,
            ),
        };
        let left = left.min(room.window.width - gap - width).max(gap).round();

        let card = Rect::new(
            left,
            (top.max(room.body.y) + measure.of(5.0)).round(),
            width,
            height.round(),
        );
        let inner = card.x + padding;
        let first = card.y + padding;
        let across = width - 2.0 * padding;

        let told = (first + line + about + padding * 0.5).round();
        let buttons = (told + below).round();
        let right = card.right() - padding;
        let left_of_yes = right - yes - between;

        Laid {
            card,
            asked: Rect::new(inner, first, across, line),
            about: Rect::new(inner, first + line, across, about),
            lines: Rect::new(inner, told, across, lines),
            yes: Rect::new(right - yes, buttons, yes, tall),
            other: other.map(|other| Rect::new(left_of_yes - other, buttons, other, tall)),
            no: Rect::new(left_of_yes - beside_both - no, buttons, no, tall),
        }
    }
}

fn draw_the_hook(from: Rect, card: Rect, on: &mut Sketch<'_>) {
    let width = on.of(16.0);
    let tall = on.of(5.0);
    let radius = on.of(3.0);

    let hook = Rect::new(
        (from.x + (from.width - width) / 2.0)
            .min(card.right() - width - on.of(8.0))
            .max(card.x + on.of(8.0))
            .round(),
        card.y - tall,
        width,
        tall + radius,
    );

    on.fill(hook, on.wear.warning, radius);
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Keypad, Modifiers};
    use vde_theme::{Appearance, Theme};

    use super::{Answer, Question};
    use crate::{
        Pane, Sketch, Tab, Tabs, Wear,
        overlay::tests::{WINDOW, measure, room},
    };

    fn press(key: Key) -> KeyEvent {
        KeyEvent::pressed(key, Modifiers::NONE)
    }

    #[test]
    fn a_question_with_a_third_answer_is_walked_through_and_pressed_like_any_other() {
        let measure = measure();
        let room = room(&Tabs::with_one("one".to_owned()), None);
        let mut question = Question::new(
            "Close?".to_owned(),
            "It is still copying.".to_owned(),
            "Keep going",
            1,
        )
        .or("Not now")
        .or_else("Stop and close", 2);

        let laid = question.laid_out(&room, &measure);
        let other = laid.other.unwrap();

        assert!(laid.no.right() < other.x && other.right() < laid.yes.x);
        assert_eq!(
            question.answer_at(other.x + 1.0, other.y + 1.0, &room, &measure),
            Some(Answer::Other)
        );

        for (key, answer) in [
            (Key::Left, Answer::Other),
            (Key::Left, Answer::No),
            (Key::Right, Answer::Other),
            (Key::Tab, Answer::Yes),
            (Key::Tab, Answer::No),
            (Key::Tab, Answer::Other),
        ] {
            assert_eq!(question.typed(&press(key)), None);
            assert_eq!(question.typed(&press(Key::Enter)), Some(answer));
        }

        assert_eq!(question.clone().answered(Answer::Yes), Some(1));
        assert_eq!(question.clone().answered(Answer::Other), Some(2));
        assert_eq!(question.answered(Answer::No), None);
    }

    #[test]
    fn a_question_is_answered_by_key_and_by_pointer() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();

        let mut tabs = Tabs::with_one("one".to_owned());

        tabs.open_beside_the_focused(Tab::of(Pane::new("two".to_owned())));

        for about in [None, Some(tabs.focused().id)] {
            let room = room(&tabs, about);
            let mut question = Question::new(
                "Close?".to_owned(),
                "cargo is still running.".to_owned(),
                "Close",
                (),
            );

            let laid = question.laid_out(&room, &measure);
            let answer = |x: f32, y: f32| question.answer_at(x + 1.0, y + 1.0, &room, &measure);

            assert_eq!(answer(laid.yes.x, laid.yes.y), Some(Answer::Yes));
            assert_eq!(answer(laid.no.x, laid.no.y), Some(Answer::No));
            assert_eq!(answer(laid.asked.x, laid.asked.y), None);
            assert!(laid.no.right() < laid.yes.x);
            assert_eq!(laid.yes.right(), laid.asked.right());
            assert_eq!(laid.yes.shared_with(&WINDOW), laid.yes);
            assert_eq!(laid.no.shared_with(&WINDOW), laid.no);
            assert!(laid.asked.width >= measure.width_of("Close?"));

            question.draw(&room, &mut Sketch::new(&wear, &measure));

            assert_eq!(question.typed(&press(Key::Tab)), None);
            assert_eq!(question.typed(&press(Key::Enter)), Some(Answer::No));
            assert_eq!(question.typed(&press(Key::Tab)), None);
            assert_eq!(question.typed(&press(Key::Enter)), Some(Answer::Yes));
            assert_eq!(question.typed(&press(Key::Escape)), Some(Answer::No));
        }
    }

    #[test]
    fn a_question_is_answered_from_the_number_block() {
        let mut question = Question::new("Paste?".to_owned(), String::new(), "Paste", ());

        assert_eq!(question.typed(&press(Key::Keypad(Keypad::Left))), None);
        assert_eq!(
            question.typed(&press(Key::Keypad(Keypad::Enter))),
            Some(Answer::No)
        );
    }

    #[test]
    fn what_a_question_shows_is_cut_and_fits_and_one_that_is_unsure_says_no() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let tabs = Tabs::with_one("one".to_owned());
        let room = room(&tabs, None);

        let mut question = Question::new("Paste?".to_owned(), String::new(), "Paste", ())
            .or("Cancel")
            .showing((0..40).map(|line| format!("{line} {}", "long ".repeat(90))))
            .unless_sure();

        let laid = question.laid_out(&room, &measure);

        question.draw(&room, &mut Sketch::new(&wear, &measure));

        assert_eq!(question.lines.len(), 6);
        assert_eq!(question.lines[5], "… more not shown");
        assert_eq!(laid.card.shared_with(&WINDOW), laid.card);
        assert!(laid.lines.bottom() < laid.yes.y && laid.yes.bottom() < laid.card.bottom());
        assert_eq!(question.typed(&press(Key::Enter)), Some(Answer::No));
    }

    #[test]
    fn a_question_ignores_keys_held_with_control_alt_or_super_and_keeps_shift_and_locks() {
        let mut question = Question::new("Paste?".to_owned(), String::new(), "Paste", ());

        for held in [
            Modifiers::CONTROL,
            Modifiers::ALT,
            Modifiers::SUPER,
            Modifiers::CONTROL | Modifiers::SHIFT,
        ] {
            for key in [
                Key::Letter('y'),
                Key::Letter('n'),
                Key::Letter(' '),
                Key::Enter,
                Key::Escape,
                Key::Tab,
                Key::Left,
                Key::Right,
            ] {
                assert_eq!(question.typed(&KeyEvent::pressed(key, held)), None);
                assert_eq!(question.chosen, Answer::Yes);
            }
        }

        assert_eq!(
            question.typed(&KeyEvent::pressed(Key::Tab, Modifiers::SHIFT)),
            None
        );
        assert_ne!(question.chosen, Answer::Yes);
        assert_eq!(
            question.typed(&KeyEvent::pressed(
                Key::Letter('y'),
                Modifiers::CAPS_LOCK | Modifiers::NUM_LOCK,
            )),
            Some(Answer::Yes)
        );
        assert_eq!(
            question.typed(&KeyEvent::pressed(Key::Letter('n'), Modifiers::CAPS_LOCK)),
            Some(Answer::No)
        );
    }
}
