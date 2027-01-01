use std::{collections::HashMap, time::Duration};

use vde_core::Modifiers;

const HELD_WITH_OTHERS: [u16; 8] = [29, 42, 54, 56, 97, 100, 125, 126];
const SUPERS: [u16; 2] = [125, 126];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ways {
    pub do_keys_stick: bool,
    pub held_for: Duration,
    pub rests_for: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Struck {
    pub code: u16,
    pub is_pressed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stuck {
    pub once: Modifiers,
    pub until_struck_again: Modifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sticks {
    WhileItIsHeld { was_used: bool },
    UntilTheNextKey { spent_on: Option<u16> },
    UntilItIsStruckAgain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    code: u16,
    sticks: Sticks,
    is_struck_again: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Waiting {
    code: u16,
    counts_at: Duration,
}

#[derive(Debug, Default)]
pub struct Steady {
    ways: Ways,
    held: Vec<Held>,
    waiting: Vec<Waiting>,
    let_go_at: HashMap<u16, Duration>,
    ignored: Vec<u16>,
}

impl Struck {
    const fn down(code: u16) -> Self {
        Self {
            code,
            is_pressed: true,
        }
    }

    const fn up(code: u16) -> Self {
        Self {
            code,
            is_pressed: false,
        }
    }
}

impl Held {
    const fn is_let_go_of(self) -> bool {
        !matches!(self.sticks, Sticks::WhileItIsHeld { .. })
    }
}

impl Steady {
    pub fn behaves(&mut self, ways: Ways) -> Vec<Struck> {
        let stuck_before = self.ways.do_keys_stick && !ways.do_keys_stick;

        self.ways = ways;

        if stuck_before {
            self.let_the_stuck_go(|held| held.is_let_go_of())
        } else {
            Vec::new()
        }
    }

    pub fn let_go(&mut self) {
        *self = Self {
            ways: self.ways,
            ..Self::default()
        };
    }

    pub fn stuck(&self) -> Stuck {
        self.held.iter().fold(Stuck::default(), |mut stuck, held| {
            let modifier = modifier_of(held.code);

            match held.sticks {
                Sticks::WhileItIsHeld { .. } => {}
                Sticks::UntilTheNextKey { .. } => stuck.once |= modifier,
                Sticks::UntilItIsStruckAgain => stuck.until_struck_again |= modifier,
            }

            stuck
        })
    }

    pub fn due(&self) -> Option<Duration> {
        self.waiting.iter().map(|waiting| waiting.counts_at).min()
    }

    pub fn heard(&mut self, struck: Struck, now: Duration) -> Vec<Struck> {
        let Struck { code, is_pressed } = struck;

        if !self.ways.rests_for.is_zero() && !self.counts_after_its_rest(struck, now) {
            return Vec::new();
        }

        if is_pressed && !self.ways.held_for.is_zero() {
            self.waiting.push(Waiting {
                code,
                counts_at: now + self.ways.held_for,
            });
            return Vec::new();
        }

        let was_too_short = self.waiting.iter().any(|waiting| waiting.code == code);

        if was_too_short {
            self.waiting.retain(|waiting| waiting.code != code);
            return Vec::new();
        }

        self.counts(struck)
    }

    pub fn strikes(&mut self, now: Duration) -> Vec<Struck> {
        let due: Vec<u16> = self
            .waiting
            .iter()
            .filter(|waiting| waiting.counts_at <= now)
            .map(|waiting| waiting.code)
            .collect();

        self.waiting.retain(|waiting| waiting.counts_at > now);
        due.into_iter()
            .flat_map(|code| self.counts(Struck::down(code)))
            .collect()
    }

    pub fn clicked(&mut self, button: Struck) -> Vec<Struck> {
        if button.is_pressed {
            self.are_used_for(button.code);
            Vec::new()
        } else {
            self.are_spent_on(button.code)
        }
    }

    fn counts_after_its_rest(&mut self, struck: Struck, now: Duration) -> bool {
        let Struck { code, is_pressed } = struck;

        if !is_pressed {
            self.let_go_at.insert(code, now);

            let at = self.ignored.iter().position(|ignored| *ignored == code);

            return at.map(|at| self.ignored.swap_remove(at)).is_none();
        }

        let is_too_soon = self
            .let_go_at
            .get(&code)
            .is_some_and(|let_go| *let_go + self.ways.rests_for > now);

        if is_too_soon {
            self.ignored.push(code);
        }

        !is_too_soon
    }

    fn counts(&mut self, struck: Struck) -> Vec<Struck> {
        if !self.ways.do_keys_stick {
            return vec![struck];
        }

        let Struck { code, is_pressed } = struck;

        match (is_held_with_others(code), is_pressed) {
            (true, true) => self.takes_hold_of(code),
            (true, false) => self.takes_the_hand_off(code),

            (false, true) => {
                let mut struck_now = self.let_the_stuck_go(|held| {
                    matches!(held.sticks, Sticks::UntilTheNextKey { spent_on: Some(_) })
                });

                self.are_used_for(code);
                struck_now.push(struck);
                struck_now
            }

            (false, false) => {
                let mut struck_now = vec![struck];

                struck_now.extend(self.are_spent_on(code));
                struck_now
            }
        }
    }

    fn takes_hold_of(&mut self, code: u16) -> Vec<Struck> {
        if let Some(held) = self.held.iter_mut().find(|held| held.code == code) {
            held.is_struck_again = true;
            return Vec::new();
        }

        self.held.push(Held {
            code,
            sticks: Sticks::WhileItIsHeld { was_used: false },
            is_struck_again: false,
        });
        vec![Struck::down(code)]
    }

    fn takes_the_hand_off(&mut self, code: u16) -> Vec<Struck> {
        let Some(at) = self.held.iter().position(|held| held.code == code) else {
            return vec![Struck::up(code)];
        };

        let held = self.held[at];
        let sticks = match held.sticks {
            Sticks::WhileItIsHeld { was_used: false } => {
                Some(Sticks::UntilTheNextKey { spent_on: None })
            }

            Sticks::UntilTheNextKey { spent_on: None }
                if held.is_struck_again && !SUPERS.contains(&code) =>
            {
                Some(Sticks::UntilItIsStruckAgain)
            }

            Sticks::WhileItIsHeld { was_used: true }
            | Sticks::UntilTheNextKey { .. }
            | Sticks::UntilItIsStruckAgain => None,
        };

        match sticks {
            Some(sticks) => {
                self.held[at] = Held {
                    code,
                    sticks,
                    is_struck_again: false,
                };
                Vec::new()
            }

            None => {
                self.held.remove(at);
                vec![Struck::up(code)]
            }
        }
    }

    fn are_used_for(&mut self, code: u16) {
        for held in &mut self.held {
            match &mut held.sticks {
                Sticks::WhileItIsHeld { was_used } => *was_used = true,

                sticks @ Sticks::UntilTheNextKey { .. } if held.is_struck_again => {
                    *sticks = Sticks::WhileItIsHeld { was_used: true };
                }

                Sticks::UntilTheNextKey { spent_on } => {
                    spent_on.get_or_insert(code);
                }

                Sticks::UntilItIsStruckAgain => {}
            }
        }
    }

    fn are_spent_on(&mut self, code: u16) -> Vec<Struck> {
        self.let_the_stuck_go(|held| {
            matches!(held.sticks, Sticks::UntilTheNextKey { spent_on } if spent_on == Some(code))
        })
    }

    fn let_the_stuck_go(&mut self, goes: impl Fn(&Held) -> bool) -> Vec<Struck> {
        self.held
            .extract_if(.., |held| goes(held))
            .map(|held| Struck::up(held.code))
            .collect()
    }
}

pub fn is_held_with_others(code: u16) -> bool {
    HELD_WITH_OTHERS.contains(&code)
}

const fn modifier_of(code: u16) -> Modifiers {
    match code {
        42 | 54 => Modifiers::SHIFT,
        29 | 97 => Modifiers::CONTROL,
        56 | 100 => Modifiers::ALT,
        125 | 126 => Modifiers::SUPER,
        _ => Modifiers::NONE,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_core::Modifiers;

    use super::{Steady, Struck, Stuck, Ways};

    const CTRL: u16 = 29;
    const SHIFT: u16 = 42;
    const SUPER: u16 = 125;
    const A: u16 = 30;
    const S: u16 = 31;
    const LEFT_BUTTON: u16 = 0x110;
    const STICKING: Ways = Ways {
        do_keys_stick: true,
        held_for: Duration::ZERO,
        rests_for: Duration::ZERO,
    };

    fn steady(ways: Ways) -> Steady {
        let mut steady = Steady::default();

        steady.behaves(ways);
        steady
    }

    fn typed(steady: &mut Steady, keys: &[(u16, i32)]) -> Vec<(u16, i32)> {
        keys.iter()
            .flat_map(|(code, value)| {
                steady.heard(
                    Struck {
                        code: *code,
                        is_pressed: *value == 1,
                    },
                    Duration::ZERO,
                )
            })
            .map(|struck| (struck.code, i32::from(struck.is_pressed)))
            .collect()
    }

    fn at(steady: &mut Steady, (code, value): (u16, i32), milliseconds: u64) -> usize {
        steady
            .heard(
                Struck {
                    code,
                    is_pressed: value == 1,
                },
                Duration::from_millis(milliseconds),
            )
            .len()
    }

    #[test]
    fn what_sticks_is_known_from_when_it_is_let_go_until_it_is_spent() {
        let mut steady = steady(STICKING);

        typed(&mut steady, &[(SHIFT, 1)]);

        assert_eq!(steady.stuck(), Stuck::default());

        typed(&mut steady, &[(SHIFT, 0), (CTRL, 1), (CTRL, 0)]);

        assert_eq!(
            steady.stuck(),
            Stuck {
                once: Modifiers::SHIFT | Modifiers::CONTROL,
                until_struck_again: Modifiers::NONE,
            }
        );

        typed(&mut steady, &[(CTRL, 1), (CTRL, 0), (A, 1), (A, 0)]);

        assert_eq!(
            steady.stuck(),
            Stuck {
                once: Modifiers::NONE,
                until_struck_again: Modifiers::CONTROL,
            }
        );

        steady.behaves(Ways::default());

        assert_eq!(steady.stuck(), Stuck::default());
    }

    #[test]
    fn keys_are_as_they_are_struck_until_someone_asks_for_another_way() {
        let struck = [(CTRL, 1), (CTRL, 0), (A, 1), (A, 0), (A, 1), (A, 0)];

        assert_eq!(typed(&mut Steady::default(), &struck), struck);
    }

    #[test]
    fn a_key_held_with_others_and_let_go_of_holds_until_the_next_one_is() {
        let mut steady = steady(STICKING);

        assert_eq!(typed(&mut steady, &[(CTRL, 1), (CTRL, 0)]), [(CTRL, 1)]);
        assert_eq!(
            typed(&mut steady, &[(S, 1), (S, 0), (A, 1), (A, 0)]),
            [(S, 1), (S, 0), (CTRL, 0), (A, 1), (A, 0)]
        );
    }

    #[test]
    fn several_stick_together_and_only_the_first_key_has_them() {
        let mut steady = steady(STICKING);

        assert_eq!(
            typed(
                &mut steady,
                &[(CTRL, 1), (CTRL, 0), (SHIFT, 1), (SHIFT, 0), (S, 1), (A, 1)]
            ),
            [(CTRL, 1), (SHIFT, 1), (S, 1), (CTRL, 0), (SHIFT, 0), (A, 1)]
        );
    }

    #[test]
    fn struck_twice_it_stays_until_it_is_struck_once_more() {
        let mut steady = steady(STICKING);

        assert_eq!(
            typed(
                &mut steady,
                &[(SHIFT, 1), (SHIFT, 0), (SHIFT, 1), (SHIFT, 0)]
            ),
            [(SHIFT, 1)]
        );
        assert_eq!(
            typed(&mut steady, &[(A, 1), (A, 0), (S, 1), (S, 0)]),
            [(A, 1), (A, 0), (S, 1), (S, 0)]
        );
        assert_eq!(typed(&mut steady, &[(SHIFT, 1), (SHIFT, 0)]), [(SHIFT, 0)]);
        assert_eq!(typed(&mut steady, &[(A, 1), (A, 0)]), [(A, 1), (A, 0)]);
    }

    #[test]
    fn super_struck_twice_is_struck_alone_and_so_opens_the_menu() {
        let mut steady = steady(STICKING);

        assert_eq!(
            typed(
                &mut steady,
                &[(SUPER, 1), (SUPER, 0), (SUPER, 1), (SUPER, 0)]
            ),
            [(SUPER, 1), (SUPER, 0)]
        );
    }

    #[test]
    fn who_holds_them_together_has_them_as_ever() {
        let mut steady = steady(STICKING);
        let together = [(CTRL, 1), (S, 1), (S, 0), (CTRL, 0)];

        assert_eq!(typed(&mut steady, &together), together);
        assert_eq!(
            typed(
                &mut steady,
                &[(CTRL, 1), (CTRL, 0), (CTRL, 1), (S, 1), (S, 0), (CTRL, 0)]
            ),
            together
        );
    }

    #[test]
    fn a_click_takes_what_sticks_with_it_too() {
        let mut steady = steady(STICKING);
        let button = |is_pressed| Struck {
            code: LEFT_BUTTON,
            is_pressed,
        };

        typed(&mut steady, &[(CTRL, 1), (CTRL, 0)]);

        assert_eq!(steady.clicked(button(true)), []);
        assert_eq!(
            steady.clicked(button(false)),
            [Struck {
                code: CTRL,
                is_pressed: false
            }]
        );
    }

    #[test]
    fn nothing_stays_held_once_keys_no_longer_stick() {
        let mut steady = steady(STICKING);

        typed(&mut steady, &[(CTRL, 1), (CTRL, 0)]);

        assert_eq!(
            steady.behaves(Ways::default()),
            [Struck {
                code: CTRL,
                is_pressed: false
            }]
        );
        assert_eq!(steady.behaves(Ways::default()), []);
    }

    #[test]
    fn a_key_brushed_against_does_not_count_where_keys_must_be_held() {
        let mut steady = steady(Ways {
            held_for: Duration::from_millis(200),
            ..Ways::default()
        });

        assert_eq!(at(&mut steady, (A, 1), 0), 0);
        assert_eq!(at(&mut steady, (A, 0), 150), 0);
        assert_eq!(steady.due(), None);
        assert_eq!(at(&mut steady, (A, 1), 300), 0);
        assert_eq!(steady.due(), Some(Duration::from_millis(500)));
        assert_eq!(steady.strikes(Duration::from_millis(400)), []);
        assert_eq!(steady.strikes(Duration::from_millis(500)).len(), 1);
        assert_eq!(at(&mut steady, (A, 0), 600), 1);
    }

    #[test]
    fn a_key_struck_twice_by_a_trembling_hand_counts_once() {
        let mut steady = steady(Ways {
            rests_for: Duration::from_millis(300),
            ..Ways::default()
        });

        assert_eq!(at(&mut steady, (A, 1), 0), 1);
        assert_eq!(at(&mut steady, (A, 0), 50), 1);
        assert_eq!(at(&mut steady, (A, 1), 100), 0);
        assert_eq!(at(&mut steady, (A, 0), 150), 0);
        assert_eq!(at(&mut steady, (S, 1), 160), 1);
        assert_eq!(at(&mut steady, (A, 1), 500), 1);
        assert_eq!(at(&mut steady, (A, 0), 550), 1);
    }
}
