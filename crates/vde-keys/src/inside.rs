use std::{rc::Rc, thread};

use vde_core::KeyEvent;
use vde_toolkit::{
    Afloat, Element, Hangs, Post, Stroke,
    wayland::{ForTheHands, Hands, Keyboard},
    widgets::Icon,
};

use crate::{
    UNITS_ACROSS,
    board::{Board, Strike},
    layout::{CAPS_LOCK, Holds},
    name,
};

#[derive(Debug, Default)]
pub struct Inside {
    pub board: Board,
    held: u32,
    is_shown: bool,
    is_possible: bool,
}

impl Inside {
    pub fn begins<M: Send + 'static>(post: Post<M>, told: fn(ForTheHands) -> M) {
        thread::spawn(move || {
            let Ok(mut hands) = Hands::taken() else {
                return;
            };

            while let Ok(all) = hands.wait() {
                for one in all {
                    if !post.send(told(one)) {
                        return;
                    }
                }
            }
        });
    }

    pub fn hears(&mut self, told: ForTheHands) {
        match told {
            ForTheHands::Keymap(keymap) => {
                self.is_possible = true;
                self.board.reads(&keymap);
            }

            ForTheHands::Layout { layout, locked } => self.board.uses(layout, locked),

            ForTheHands::WritesInto(_)
            | ForTheHands::Laid { .. }
            | ForTheHands::ClicksNext { .. } => {}
        }
    }

    pub const fn is_shown(&self) -> bool {
        self.is_shown
    }

    pub const fn shows(&mut self, is_shown: bool) {
        self.is_shown = is_shown;
    }

    pub fn button<M: Clone>(&self, turns: M) -> Option<Element<M>> {
        self.is_possible
            .then(|| Element::icon(Icon::Keys, Some(turns)).told(name()))
    }

    pub const fn lets_hang(&self, usually: Hangs) -> Hangs {
        const BELOW_THE_DATE: Hangs = Hangs::Below(24.0);

        if self.is_shown && self.is_possible {
            BELOW_THE_DATE
        } else {
            usually
        }
    }

    pub fn over<M: 'static>(
        &self,
        below: Element<M>,
        said: impl Fn(Stroke) -> M + 'static,
    ) -> Element<M> {
        const UNIT: f32 = 48.0;
        const TALL: f32 = 210.0;
        const ABOVE_THE_EDGE: f32 = 12.0;

        if !self.is_shown || !self.is_possible {
            return below;
        }

        below.under(vec![Afloat {
            place: Rc::new(|whole, (wide, tall), measure| {
                (
                    whole.x + ((whole.width - wide) / 2.0).round(),
                    whole.bottom() - tall - measure.of(ABOVE_THE_EDGE),
                )
            }),
            inner: Element::Floating(
                UNIT * UNITS_ACROSS,
                Box::new(self.board.drawn_on_a_card(TALL, said)),
            ),
        }])
    }

    pub fn types(&mut self, stroke: Stroke) -> Vec<KeyEvent> {
        let strikes = self.board.stroked(stroke);

        strikes
            .into_iter()
            .filter_map(|strike| self.typed(strike))
            .collect()
    }

    fn typed(&mut self, strike: Strike) -> Option<KeyEvent> {
        let Strike { code, is_pressed } = strike;

        if let Some(what) = Holds::ALL.into_iter().find(|what| what.code() == code) {
            if is_pressed {
                self.held |= what.mask();
            } else {
                self.held &= !what.mask();
            }

            return None;
        }

        if code == CAPS_LOCK {
            if is_pressed {
                self.board.turns_caps_lock();
            }

            return None;
        }

        let held = self.held;
        let (layout, locked) = self.board.in_use();
        let keyboard: &mut Keyboard = self.board.keyboard()?;
        let stroke = if is_pressed {
            vde_core::Stroke::Press
        } else {
            vde_core::Stroke::Release
        };

        keyboard.holds(held, locked, layout);

        let event = keyboard.stroked(code, stroke);

        keyboard.holds(0, locked, layout);
        event
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_toolkit::Stroke;

    use super::Inside;
    use crate::board::tests::{at, board};

    fn taps(inside: &mut Inside, code: u32) -> Vec<KeyEvent> {
        let (across, down) = at(&inside.board, code);

        [Stroke::Begins { across, down }, Stroke::Ends]
            .into_iter()
            .flat_map(|stroke| inside.types(stroke))
            .filter(|event| event.stroke == vde_core::Stroke::Press)
            .collect()
    }

    fn inside(layout: &str) -> Inside {
        Inside {
            board: board(layout),
            ..Inside::default()
        }
    }

    #[test]
    fn letters_are_typed_as_the_layout_writes_them_with_shift_and_caps_lock() {
        const SHIFT: u32 = 42;
        const CAPS: u32 = 58;
        const Y_IN_GERMAN: u32 = 44;

        let mut inside = inside("de");

        let mut text = |codes: &[u32]| {
            codes
                .iter()
                .flat_map(|code| taps(&mut inside, *code))
                .map(|event| event.text)
                .collect::<String>()
        };

        assert_eq!(text(&[Y_IN_GERMAN]), "y");
        assert_eq!(text(&[SHIFT, Y_IN_GERMAN, Y_IN_GERMAN]), "Yy");
        assert_eq!(text(&[CAPS, Y_IN_GERMAN, CAPS, Y_IN_GERMAN]), "Yy");
    }

    #[test]
    fn an_accent_waits_for_its_letter() {
        const ACUTE: u32 = 13;
        const E: u32 = 18;

        let mut inside = inside("de");

        assert!(taps(&mut inside, ACUTE).is_empty());
        assert_eq!(taps(&mut inside, E)[0].text, "é");
    }

    #[test]
    fn what_writes_nothing_is_a_key_and_ctrl_is_held_with_it() {
        const BACKSPACE: u32 = 14;
        const CTRL: u32 = 29;

        let mut inside = inside("us");

        taps(&mut inside, CTRL);

        let typed = taps(&mut inside, BACKSPACE);

        assert_eq!(typed[0].key, Key::Backspace);
        assert_eq!(typed[0].modifiers, Modifiers::CONTROL);
    }
}
