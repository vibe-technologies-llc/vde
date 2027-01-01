use std::sync::Arc;

use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_words::common;

use super::{Room, Weight, draw_choice};
use crate::{Entrance, Icon, Ink, Measure, Rect, Size, Sketch, mixed, words};

const WIDTH: f32 = 460.0;
const BAR: f32 = 34.0;
const PADDING: f32 = 16.0;
const EMBLEM: f32 = 32.0;
const AFTER_THE_EMBLEM: f32 = 14.0;
const BUTTON: f32 = 30.0;
const BESIDE: f32 = 13.0;
const BETWEEN: f32 = 8.0;
const AROUND_THE_ANSWERS: f32 = 10.0;
const MOST_LINES: usize = 6;
const MOST_LINES_ABOUT: usize = 4;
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
    destroys: Option<Icon>,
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
    bar: Rect,
    foot: Rect,
    emblem: Rect,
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
            no: common::cancel().to_owned(),
            lines: Vec::new(),
            other: None,
            chosen: Answer::Yes,
            destroys: None,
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

    pub fn deletes(self) -> Self {
        self.destroys(Icon::Trash)
    }

    pub fn destroys(self, sign: Icon) -> Self {
        Self {
            chosen: Answer::No,
            destroys: Some(sign),
            ..self
        }
    }

    pub const fn rests_on_no(&self) -> bool {
        matches!(self.chosen, Answer::No)
    }

    pub const fn sign_of_what_it_destroys(&self) -> Option<Icon> {
        self.destroys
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
        const ROUND: f32 = 12.0;
        const ROUND_AN_ANSWER: f32 = 7.0;

        let laid = self.laid_out(room, on.measure);
        let wear = *on.wear;
        let (round, thin) = (on.of(ROUND), on.thin());

        on.enter(Entrance::Question, (0.0, -6.0));

        if let Some(from) = room.from {
            draw_the_hook(from, laid.card, on);
        }

        on.card(laid.card, wear.ground, round);
        self.draw_the_bar(&laid, round, on);

        let outer = on.clip_within(laid.foot);

        on.fill(
            Rect {
                y: laid.foot.y - round,
                height: laid.foot.height + round,
                ..laid.foot
            },
            wear.bar,
            round,
        );
        on.fill(
            Rect {
                height: thin,
                ..laid.foot
            },
            wear.raised,
            0.0,
        );
        on.clip_to(outer);
        on.border(laid.card, wear.line, round, thin);

        let (circle, ink) = if self.destroys.is_some() {
            (mixed(wear.ground, wear.danger, 0.13), wear.danger)
        } else {
            (mixed(wear.ground, wear.accent, 0.2), wear.accent_ink)
        };

        on.fill(laid.emblem, circle, laid.emblem.width / 2.0);
        on.icon_within(laid.emblem, 18.0, self.sign(), ink, circle);
        on.left(
            laid.asked,
            &self.asked,
            Ink::of(wear.text, wear.ground).bold(),
        );

        let about = self.lines_about(laid.about.width, on.measure);
        let tall = laid.about.height / about.len().max(1) as f32;

        for (place, line) in about.iter().enumerate() {
            let at = Rect {
                y: laid.about.y + tall * place as f32,
                height: tall,
                ..laid.about
            };

            on.left(at, line, Ink::of(wear.faint, wear.ground));
        }

        self.draw_the_lines(laid.lines, on);

        let radius = on.of(ROUND_AN_ANSWER);

        for (answer, name, rect, is_chosen) in self.answers(room, on.measure) {
            let weight = match answer {
                Answer::Yes if self.destroys.is_some() => Weight::Deletes,
                Answer::Yes => Weight::Main,
                Answer::Other | Answer::No => Weight::Quiet,
            };

            draw_choice(rect, name, weight, is_chosen, radius, on);
        }

        on.entered();
    }

    fn sign(&self) -> Icon {
        self.destroys.unwrap_or(Icon::Info)
    }

    fn draw_the_bar(&self, laid: &Laid, round: f32, on: &mut Sketch<'_>) {
        const SIGN: f32 = 15.0;
        const BEFORE_THE_SIGN: f32 = 12.0;
        const AFTER_THE_SIGN: f32 = 8.0;

        let wear = *on.wear;
        let outer = on.clip_within(laid.bar);

        on.fill(
            Rect {
                height: laid.bar.height + round,
                ..laid.bar
            },
            wear.bar,
            round,
        );
        on.clip_to(outer);

        let sign = Rect {
            x: laid.bar.x + on.of(BEFORE_THE_SIGN),
            width: on.of(SIGN),
            ..laid.bar
        };
        let left = sign.right() + on.of(AFTER_THE_SIGN);

        on.icon_within(sign, SIGN, self.sign(), wear.faint, wear.bar);
        on.left(
            Rect {
                x: left,
                width: (laid.bar.right() - left).max(0.0),
                ..laid.bar
            },
            &self.yes,
            Ink::of(wear.faint, wear.bar).bold(),
        );
    }

    fn lines_about(&self, width: f32, measure: &Measure) -> Arc<[String]> {
        if self.about.is_empty() {
            return Arc::default();
        }

        measure.wrapped(Size::Plain, &self.about, width, MOST_LINES_ABOUT)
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

        on.fill(rect, wear.raised, on.of(10.0));

        for (place, line) in self.lines.iter().enumerate() {
            on.left(
                inner.moved(0.0, tall * place as f32),
                line,
                Ink::of(wear.text, wear.raised).sized(Size::Code),
            );
        }
    }

    fn laid_out(&self, room: &Room, measure: &Measure) -> Laid {
        const ABOVE: f32 = 0.38;

        let padding = measure.of(PADDING);
        let line = measure.plain.height + measure.of(1.0);
        let button = |text: &str| {
            (measure.width_as(Size::Plain, true, text) + 2.0 * measure.of(BESIDE)).ceil()
        };
        let tall = measure.of(BUTTON).max(measure.plain.height + 4.0).round();
        let around = measure.of(AROUND_THE_ANSWERS);
        let between = measure.of(BETWEEN);
        let yes = button(&self.yes);
        let no = button(&self.no);
        let other = self.other.as_ref().map(|(name, _)| button(name));
        let beside_both = other.map_or(0.0, |other| other + between);
        let emblem = measure.of(EMBLEM);
        let before = emblem + measure.of(AFTER_THE_EMBLEM);
        let within_the_lines = (measure.of(9.0), measure.of(6.0));
        let widest = self
            .lines
            .iter()
            .map(|line| measure.width_in(Size::Code, line) + 2.0 * within_the_lines.0)
            .fold(0.0, f32::max)
            .min(measure.of(WIDEST_LINES));
        let lines = if self.lines.is_empty() {
            0.0
        } else {
            self.lines.len() as f32 * measure.code.height + 2.0 * within_the_lines.1
        };

        let width = measure
            .of(WIDTH)
            .max(measure.width_as(Size::Plain, true, &self.asked) + before + 2.0 * padding)
            .max(widest + 2.0 * padding)
            .max(no + between + beside_both + yes + 2.0 * around)
            .min(room.window.width - 2.0 * between)
            .round();
        let across = width - 2.0 * padding;
        let words = (across - before).max(1.0);
        let about = line * self.lines_about(words, measure).len() as f32;
        let head = (line + about).max(emblem);
        let below = if lines > 0.0 {
            lines + padding * 0.75
        } else {
            0.0
        };
        let bar = measure.of(BAR).round();
        let foot = (tall + 2.0 * around + measure.of(1.0).max(1.0)).round();

        let height = bar + padding + head + below + padding + foot;

        let (left, top) = match room.from {
            Some(from) => (from.x + from.width / 2.0 - measure.of(60.0), from.bottom()),
            None => (
                (room.window.width - width) / 2.0,
                room.body.y + (room.body.height - height) * ABOVE,
            ),
        };
        let left = left
            .min(room.window.width - between - width)
            .max(between)
            .round();

        let card = Rect::new(
            left,
            (top.max(room.body.y) + measure.of(5.0)).round(),
            width,
            height.round(),
        );
        let inner = card.x + padding;
        let first = (card.y + bar + padding).round();
        let asked = first + (head - line - about) / 2.0;
        let foot = Rect::new(card.x, card.bottom() - foot, width, foot);
        let buttons = foot.bottom() - around - tall;
        let right = card.right() - around;
        let left_of_yes = right - yes - between;

        Laid {
            card,
            bar: Rect::new(card.x, card.y, width, bar),
            foot,
            emblem: Rect::new(inner, first, emblem, emblem),
            asked: Rect::new(inner + before, asked.round(), words, line),
            about: Rect::new(inner + before, (asked + line).round(), words, about),
            lines: Rect::new(
                inner,
                (first + head + padding * 0.75).round(),
                across,
                lines,
            ),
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
        Icon, Pane, Sketch, Tab, Tabs, Wear,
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
            assert!(laid.yes.right() < laid.card.right());
            assert!(laid.asked.right() < laid.card.right());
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
    fn what_destroys_something_rests_on_cancel_and_enter_does_nothing() {
        let mut question = Question::new("End cargo?".to_owned(), String::new(), "End task", ())
            .destroys(Icon::Warning);

        let names: Vec<&str> = question
            .names_of_its_answers()
            .into_iter()
            .map(|(_, name)| name)
            .collect();

        assert_eq!(names, ["Cancel", "End task"]);
        assert_eq!(question.sign_of_what_it_destroys(), Some(Icon::Warning));
        assert_eq!(question.typed(&press(Key::Enter)), Some(Answer::No));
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
