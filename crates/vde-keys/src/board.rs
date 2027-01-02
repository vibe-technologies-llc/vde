use vde_toolkit::{
    Stroke,
    wayland::{KeyFace, Keyboard},
};

use crate::layout::{
    ACROSS, ALT_GR, BESIDE_SHIFT, CAPS_LOCK, Holds, Is, ROWS, Slot, function_key, slots,
};

const CAPS: u32 = 0x02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strike {
    pub code: u32,
    pub is_pressed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Latch {
    #[default]
    Off,
    ForTheNextKey,
    UntilStruckAgain,
}

#[derive(Debug)]
pub struct Board {
    keyboard: Option<Keyboard>,
    slots: Vec<Slot>,
    layout: u32,
    locked: u32,
    latches: [Latch; Holds::ALL.len()],
    is_fn: bool,
    down: Option<Down>,
    pointed: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Down {
    slot: usize,
    strikes: Vec<u32>,
}

impl Strike {
    const fn down(code: u32) -> Self {
        Self {
            code,
            is_pressed: true,
        }
    }

    const fn up(code: u32) -> Self {
        Self {
            code,
            is_pressed: false,
        }
    }
}

impl Latch {
    const fn next(self, locks: bool) -> Self {
        match self {
            Self::Off => Self::ForTheNextKey,
            Self::ForTheNextKey if locks => Self::UntilStruckAgain,
            Self::ForTheNextKey | Self::UntilStruckAgain => Self::Off,
        }
    }

    pub const fn is_on(self) -> bool {
        !matches!(self, Self::Off)
    }
}

impl Default for Board {
    fn default() -> Self {
        Self {
            keyboard: None,
            slots: slots(false),
            layout: 0,
            locked: 0,
            latches: [Latch::Off; Holds::ALL.len()],
            is_fn: false,
            down: None,
            pointed: None,
        }
    }
}

impl Board {
    pub fn reads(&mut self, keymap: &[u8]) {
        self.keyboard = Keyboard::read(keymap);
        self.lays_the_keys();
    }

    pub fn uses(&mut self, layout: u32, locked: u32) {
        self.locked = locked;
        self.layout = layout;
        self.lays_the_keys();
    }

    pub fn stroked(&mut self, stroke: Stroke) -> Vec<Strike> {
        match stroke {
            Stroke::Over { across, down } => {
                self.pointed = self.slot_at(across, down);
                Vec::new()
            }

            Stroke::Begins { across, down } => {
                let mut strikes = self.lifts();

                self.pointed = self.slot_at(across, down);

                if let Some(slot) = self.pointed {
                    strikes.extend(self.is_pressed(slot));
                }

                strikes
            }

            Stroke::Goes { .. } => Vec::new(),
            Stroke::Ends => self.lifts(),
        }
    }

    pub fn leaves(&mut self) -> bool {
        self.pointed.take().is_some()
    }

    pub fn is_written_with(&self, code: u32) -> Option<char> {
        let commands = [Holds::Ctrl, Holds::Alt, Holds::Super]
            .into_iter()
            .any(|what| self.latch_of(what).is_on());

        match self.face_of(code, self.held()) {
            KeyFace::Letter(letter) if !commands && !self.is_fn => Some(letter),
            _ => None,
        }
    }

    pub(crate) fn slots(&self) -> &[Slot] {
        &self.slots
    }

    pub(crate) const fn is_fn(&self) -> bool {
        self.is_fn
    }

    pub(crate) const fn has_caps_lock(&self) -> bool {
        self.locked & CAPS != 0
    }

    pub(crate) const fn turns_caps_lock(&mut self) {
        self.locked ^= CAPS;
    }

    pub(crate) const fn in_use(&self) -> (u32, u32) {
        (self.layout, self.locked)
    }

    pub(crate) const fn keyboard(&mut self) -> Option<&mut Keyboard> {
        self.keyboard.as_mut()
    }

    pub(crate) fn is_down(&self, slot: usize) -> bool {
        self.down.as_ref().is_some_and(|down| down.slot == slot)
    }

    pub(crate) fn is_pointed_at(&self, slot: usize) -> bool {
        self.pointed == Some(slot)
    }

    pub(crate) fn latch_of(&self, what: Holds) -> Latch {
        Holds::ALL
            .iter()
            .position(|known| *known == what)
            .map_or(Latch::Off, |at| self.latches[at])
    }

    pub(crate) fn held(&self) -> u32 {
        let latched = Holds::ALL
            .into_iter()
            .filter(|what| {
                matches!(what, Holds::Shift | Holds::AltGr) && self.latch_of(*what).is_on()
            })
            .fold(0, |held, what| held | what.mask());

        latched | self.locked
    }

    pub(crate) fn face_of(&self, code: u32, held: u32) -> KeyFace {
        self.keyboard
            .as_ref()
            .map_or(KeyFace::Nothing, |keyboard| keyboard.face_of(code, held))
    }

    pub(crate) fn has_alt_gr(&self) -> bool {
        (2..=53).any(|code| {
            let third = self.face_of(code, Holds::AltGr.mask());

            third != KeyFace::Nothing && third != self.face_of(code, 0)
        })
    }

    fn lays_the_keys(&mut self) {
        if let Some(keyboard) = &mut self.keyboard {
            keyboard.holds(0, self.locked, self.layout);
        }

        let beside = self.face_of(BESIDE_SHIFT, 0);
        let is_elsewhere = (2..=53).any(|code| {
            self.face_of(code, 0) == beside || self.face_of(code, Holds::Shift.mask()) == beside
        });

        self.slots = slots(beside != KeyFace::Nothing && !is_elsewhere);
    }

    fn slot_at(&self, across: f32, down: f32) -> Option<usize> {
        let (x, row) = (across * ACROSS, (down * ROWS).floor());

        self.slots.iter().position(|slot| {
            f32::from(slot.row) == row && (slot.left..slot.left + slot.wide).contains(&x)
        })
    }

    fn is_pressed(&mut self, slot: usize) -> Vec<Strike> {
        let code = match self.slots[slot].is {
            Is::Fn => {
                self.is_fn = !self.is_fn;
                return Vec::new();
            }

            Is::Holds { what, .. } => return self.latches_on(what),
            Is::CapsLock => CAPS_LOCK,
            Is::Writes { code } if self.is_fn => function_key(code).unwrap_or(code),
            Is::Writes { code } => code,
            Is::Does { with_fn, .. } if self.is_fn => with_fn,
            Is::Does { code, .. } => code,
        };
        let held = Holds::ALL
            .into_iter()
            .filter(|what| self.latch_of(*what).is_on())
            .map(Holds::code);

        let strikes: Vec<u32> = held.chain([code]).collect();
        let down = strikes.iter().copied().map(Strike::down).collect();

        self.down = Some(Down { slot, strikes });
        down
    }

    fn latches_on(&mut self, what: Holds) -> Vec<Strike> {
        let alone = self.latch_of(what) == Latch::ForTheNextKey && what == Holds::Super;

        if let Some(at) = Holds::ALL.iter().position(|known| *known == what) {
            self.latches[at] = self.latches[at].next(what != Holds::Super);
        }

        if alone {
            vec![Strike::down(what.code()), Strike::up(what.code())]
        } else {
            Vec::new()
        }
    }

    fn lifts(&mut self) -> Vec<Strike> {
        let Some(down) = self.down.take() else {
            return Vec::new();
        };

        for latch in &mut self.latches {
            if *latch == Latch::ForTheNextKey {
                *latch = Latch::Off;
            }
        }

        down.strikes.into_iter().rev().map(Strike::up).collect()
    }
}

pub(crate) const fn is_alt_gr(code: u32) -> bool {
    code == ALT_GR
}

#[cfg(test)]
pub mod tests {
    use vde_toolkit::Stroke;

    use super::{Board, Strike};
    use crate::{
        layout::{ACROSS, ROWS},
        stand_in::keymap,
    };

    const A: u32 = 30;
    const SHIFT: u32 = 42;
    const SUPER: u32 = 125;

    pub fn board(layout: &str) -> Board {
        let mut board = Board::default();

        board.reads(&keymap(layout));
        board
    }

    pub fn at(board: &Board, code: u32) -> (f32, f32) {
        use crate::layout::Is;

        let slot = board
            .slots
            .iter()
            .find(|slot| match slot.is {
                Is::Writes { code: known }
                | Is::Does { code: known, .. }
                | Is::Holds { code: known, .. } => known == code,
                Is::CapsLock => code == 58,
                Is::Fn => code == 0,
            })
            .unwrap();

        (
            (slot.left + slot.wide / 2.0) / ACROSS,
            (f32::from(slot.row) + 0.5) / ROWS,
        )
    }

    pub fn taps(board: &mut Board, code: u32) -> Vec<(u32, bool)> {
        let (across, down) = at(board, code);

        [Stroke::Begins { across, down }, Stroke::Ends]
            .into_iter()
            .flat_map(|stroke| board.stroked(stroke))
            .map(|Strike { code, is_pressed }| (code, is_pressed))
            .collect()
    }

    #[test]
    fn a_key_is_down_for_as_long_as_it_is_held() {
        let mut board = board("us");

        let (across, down) = at(&board, A);

        assert_eq!(
            board.stroked(Stroke::Begins { across, down }),
            [Strike::down(A)]
        );
        assert!(board.stroked(Stroke::Goes { across, down }).is_empty());
        assert_eq!(board.stroked(Stroke::Ends), [Strike::up(A)]);
    }

    #[test]
    fn shift_counts_for_the_next_key_and_struck_twice_until_it_is_struck_again() {
        let large = [(SHIFT, true), (A, true), (A, false), (SHIFT, false)];
        let small = [(A, true), (A, false)];

        let mut board = board("us");

        assert!(taps(&mut board, SHIFT).is_empty());
        assert_eq!(board.is_written_with(A), Some('A'));
        assert_eq!(taps(&mut board, A), large);
        assert_eq!(taps(&mut board, A), small);

        taps(&mut board, SHIFT);
        taps(&mut board, SHIFT);

        assert_eq!(taps(&mut board, A), large);
        assert_eq!(taps(&mut board, A), large);

        taps(&mut board, SHIFT);

        assert_eq!(taps(&mut board, A), small);
    }

    #[test]
    fn super_goes_with_a_key_and_struck_twice_it_is_struck_alone() {
        let mut board = board("us");

        taps(&mut board, SUPER);

        assert_eq!(
            taps(&mut board, A),
            [(SUPER, true), (A, true), (A, false), (SUPER, false)]
        );

        taps(&mut board, SUPER);

        assert_eq!(taps(&mut board, SUPER), [(SUPER, true), (SUPER, false)]);
        assert_eq!(taps(&mut board, A), [(A, true), (A, false)]);
    }

    #[test]
    fn with_fn_the_numbers_are_function_keys_and_the_arrows_go_by_pages() {
        const FN: u32 = 0;
        const ONE: u32 = 2;
        const UP: u32 = 103;
        const F1: u32 = 59;
        const PAGE_UP: u32 = 104;

        let mut board = board("us");

        taps(&mut board, FN);

        assert_eq!(taps(&mut board, ONE), [(F1, true), (F1, false)]);
        assert_eq!(taps(&mut board, UP), [(PAGE_UP, true), (PAGE_UP, false)]);
        assert_eq!(board.is_written_with(A), None);
    }

    #[test]
    fn a_key_beside_shift_is_there_only_where_it_writes_what_no_other_does() {
        let has_one = |board: &Board| {
            board
                .slots
                .iter()
                .any(|slot| matches!(slot.is, crate::layout::Is::Writes { code } if code == 86))
        };

        assert!(has_one(&board("de")));
        assert!(!has_one(&board("us")));
    }

    #[test]
    fn letters_written_with_ctrl_or_alt_are_not_written() {
        const CTRL: u32 = 29;

        let mut board = board("us");

        taps(&mut board, CTRL);

        assert_eq!(board.is_written_with(A), None);
    }
}
