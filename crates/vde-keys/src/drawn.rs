use std::rc::Rc;

use vde_core::Rgb;
use vde_toolkit::{
    Element, Pen, Stroke,
    theme::{Wear, mixed},
    wayland::KeyFace,
    widgets::{Icon, Ink, Rect, Size, Sketch},
};

use crate::{
    board::{Board, Latch, is_alt_gr},
    layout::{ACROSS, CAPS_LOCK, Holds, Is, ROWS, Slot, function_key},
    words,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Label {
    Nothing,
    Letter(char),
    Name(&'static str),
    Numbered(u32),
    Sign(Icon),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Below {
    Ground,
    Card,
}

#[derive(Clone, Debug, PartialEq)]
struct Cap {
    slot: Slot,
    label: Label,
    beside: Option<char>,
    latch: Latch,
    below: Below,
    is_down: bool,
    is_pointed_at: bool,
}

impl Board {
    pub fn drawn<M: 'static>(&self, tall: f32, said: impl Fn(Stroke) -> M + 'static) -> Element<M> {
        self.drawn_over(Below::Ground, tall, said)
    }

    pub fn drawn_on_a_card<M: 'static>(
        &self,
        tall: f32,
        said: impl Fn(Stroke) -> M + 'static,
    ) -> Element<M> {
        self.drawn_over(Below::Card, tall, said)
    }

    fn drawn_over<M: 'static>(
        &self,
        below: Below,
        tall: f32,
        said: impl Fn(Stroke) -> M + 'static,
    ) -> Element<M> {
        let caps: Vec<Cap> = self
            .slots()
            .iter()
            .enumerate()
            .map(|(at, slot)| self.cap(at, *slot, below))
            .collect();
        let pen: Pen = Rc::new(move |whole, on| {
            for (at, cap) in caps.iter().enumerate() {
                cap.draw(at, whole, on);
            }
        });

        Element::AsTallAs(
            tall,
            Box::new(Element::Filling(pen).stroked(said).called(words::name())),
        )
    }

    fn cap(&self, at: usize, slot: Slot, below: Below) -> Cap {
        let latch = match slot.is {
            Is::Holds { what, .. } => self.latch_of(what),
            Is::CapsLock if self.has_caps_lock() => Latch::UntilStruckAgain,
            Is::Fn if self.is_fn() => Latch::UntilStruckAgain,
            _ => Latch::Off,
        };

        Cap {
            slot,
            label: self.label_of(slot.is),
            beside: self.beside(slot.is),
            latch,
            below,
            is_down: self.is_down(at),
            is_pointed_at: self.is_pointed_at(at),
        }
    }

    fn label_of(&self, is: Is) -> Label {
        match is {
            Is::Fn => Label::Name(words::key_fn()),
            Is::CapsLock => label_of_a_key(CAPS_LOCK),

            Is::Holds { what, code } => Label::Name(match what {
                Holds::Shift => words::key_shift(),
                Holds::Ctrl => words::key_ctrl(),
                Holds::Super => words::key_super(),
                Holds::AltGr if is_alt_gr(code) && self.has_alt_gr() => words::key_alt_gr(),
                Holds::Alt | Holds::AltGr => words::key_alt(),
            }),

            Is::Does { with_fn, .. } if self.is_fn() => label_of_a_key(with_fn),
            Is::Does { code, .. } => label_of_a_key(code),

            Is::Writes { code } => match function_key(code).filter(|_| self.is_fn()) {
                Some(key) => Label::Numbered(number_of(key)),

                None => match self.face_of(code, self.held()) {
                    KeyFace::Letter(letter) | KeyFace::Accent(letter) => Label::Letter(letter),
                    KeyFace::Nothing | KeyFace::Named(_) => Label::Nothing,
                },
            },
        }
    }

    fn beside(&self, is: Is) -> Option<char> {
        let Is::Writes { code } = is else {
            return None;
        };

        if self.is_fn() {
            return None;
        }

        let (KeyFace::Letter(plain), KeyFace::Letter(shifted) | KeyFace::Accent(shifted)) = (
            self.face_of(code, 0),
            self.face_of(code, Holds::Shift.mask()),
        ) else {
            return None;
        };

        let is_the_large_one = plain.is_alphabetic() && shifted.is_alphabetic();
        let is_shown = self.held() & Holds::Shift.mask() != 0;

        (!is_the_large_one && plain != shifted && self.held() & Holds::AltGr.mask() == 0)
            .then_some(if is_shown { plain } else { shifted })
    }
}

impl Cap {
    fn draw(&self, at: usize, whole: Rect, on: &mut Sketch<'_>) {
        const BETWEEN: f32 = 4.0;
        const RADIUS: f32 = 7.0;
        const LIT: f32 = 0.07;
        const PRESSED: f32 = 0.14;

        let wear = *on.wear;
        let radius = on.of(RADIUS);
        let rect = self.within(whole, on.of(BETWEEN));
        let rest = self.rest(&wear);

        let over = mixed(rest, wear.text, LIT);

        on.fill(rect, rest, radius);
        on.glow(
            ("key lit", at),
            rect,
            over,
            radius,
            self.is_pointed_at || self.is_down,
        );
        on.glow(
            ("key down", at),
            rect,
            mixed(over, wear.text, PRESSED),
            radius,
            self.is_down,
        );

        let behind = if self.is_down {
            mixed(over, wear.text, PRESSED)
        } else if self.is_pointed_at {
            over
        } else {
            rest
        };

        self.write(rect, behind, on);
    }

    fn within(&self, whole: Rect, between: f32) -> Rect {
        let (wide, tall) = (whole.width / ACROSS, whole.height / ROWS);
        let edge = |at: f32, of: f32| (at * of).round();

        let (left, right) = (
            edge(self.slot.left, wide),
            edge(self.slot.left + self.slot.wide, wide),
        );
        let row = f32::from(self.slot.row);
        let (top, bottom) = (edge(row, tall), edge(row + 1.0, tall));
        let half = between / 2.0;

        Rect::new(
            whole.x + left + half,
            whole.y + top + half,
            right - left - between,
            bottom - top - between,
        )
    }

    fn rest(&self, wear: &Wear) -> Rgb {
        const TINT: f32 = 0.2;

        match (self.latch, self.slot.is) {
            (Latch::ForTheNextKey | Latch::UntilStruckAgain, _) => {
                mixed(wear.ground, wear.accent, TINT)
            }

            (Latch::Off, Is::Writes { .. }) => wear.lifted,

            (Latch::Off, _) if self.below == Below::Card => wear.ground,

            (Latch::Off, _) => wear.raised,
        }
    }

    fn write(&self, rect: Rect, behind: Rgb, on: &mut Sketch<'_>) {
        const AROUND: f32 = 7.0;
        const MARK: f32 = 2.0;
        const SIGN: f32 = 16.0;

        let wear = *on.wear;
        let colour = if self.latch.is_on() {
            wear.accent_ink
        } else {
            wear.text
        };
        let ink = Ink::of(colour, behind);

        match &self.label {
            Label::Nothing => {}
            Label::Letter(letter) => on.middle(rect, letter.encode_utf8(&mut [0; 4]), ink),

            Label::Name(name) => {
                let small = ink.small();

                on.middle(rect, name, small);
                on.tell_if_cut(rect, name, small);
            }

            Label::Numbered(number) => {
                let text = format!("F{number}");
                let small = ink.small();

                on.middle(rect, &text, small);
                on.tell_if_cut(rect, &text, small);
            }

            Label::Sign(icon) => on.icon_within(rect, SIGN, *icon, colour, behind),
        }

        if let Some(beside) = self.beside {
            let around = on.of(AROUND);
            let corner = Rect::new(
                rect.x,
                rect.y + on.of(2.0),
                rect.width - around,
                rect.height / 2.0,
            );

            on.right(
                corner,
                beside.encode_utf8(&mut [0; 4]),
                Ink::of(wear.faint, behind).sized(Size::Small),
            );
        }

        if self.latch == Latch::UntilStruckAgain {
            let (around, tall) = (on.of(AROUND), on.of(MARK));

            on.fill(
                Rect::new(
                    rect.x + around,
                    rect.bottom() - around,
                    rect.width - 2.0 * around,
                    tall,
                ),
                wear.accent_ink,
                tall / 2.0,
            );
        }
    }
}

const fn number_of(function_key: u32) -> u32 {
    match function_key {
        59..=68 => function_key - 58,
        87 => 11,
        _ => 12,
    }
}

fn label_of_a_key(code: u32) -> Label {
    match code {
        1 => Label::Name(words::key_escape()),
        14 => Label::Sign(Icon::Backspace),
        15 => Label::Name(words::key_tab()),
        28 => Label::Name(words::key_enter()),
        CAPS_LOCK => Label::Name(words::key_caps_lock()),
        102 => Label::Name(words::key_home()),
        103 => Label::Sign(Icon::Up),
        104 => Label::Name(words::key_page_up()),
        105 => Label::Sign(Icon::Left),
        106 => Label::Sign(Icon::Right),
        107 => Label::Name(words::key_end()),
        108 => Label::Sign(Icon::Down),
        109 => Label::Name(words::key_page_down()),
        110 => Label::Name(words::key_insert()),
        111 => Label::Name(words::key_delete()),
        127 => Label::Name(words::key_menu()),
        _ => Label::Nothing,
    }
}
