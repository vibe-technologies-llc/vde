use std::{collections::VecDeque, time::Duration};

use vde_config::Movement;
use vde_core::{Rect, Size};
use vde_pace::Refresh;

use super::{Desk, Guest, MENU, moving::STYLES, parts};
use crate::{
    rhythm::Rhythm,
    shell::{Beat, Haste, Stale},
};

const AT_REST: Duration = Duration::from_secs(10);
const SIXTY: Duration = Duration::from_nanos(16_666_667);
const A_HUNDRED_SIXTY_FIVE: Duration = Duration::from_nanos(6_060_606);
const REFRESHES: [Duration; 2] = [SIXTY, A_HUNDRED_SIXTY_FIVE];
const ALL: [&str; 8] = [
    "a window",
    "a dialog",
    "a menu",
    "a submenu",
    "a leaf of the panel",
    "a hint",
    "a notification",
    "a question",
];

type Seen = Vec<(Rect, f32)>;
type Leaves = Box<dyn FnOnce(&mut Desk)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busy {
    Hardly,
    With { others: bool },
    TooMuchForOneRefresh,
}

#[derive(Debug)]
struct Drawn {
    seen: Seen,
    of: u32,
    done: Duration,
}

#[derive(Debug)]
struct Shown {
    at: Duration,
    seen: Seen,
    as_it_should_be: Option<Seen>,
}

struct Screen {
    desk: Desk,
    rhythm: Rhythm,
    period: Duration,
    busy: Busy,
    now: Duration,
    frames: u32,
    changes: u32,
    drawn: VecDeque<Drawn>,
    flipped: Duration,
    shown: Vec<Shown>,
}

impl Busy {
    fn costs(self, frame: u32, period: Duration) -> Duration {
        const SHARES: [u32; 7] = [10, 32, 14, 45, 11, 24, 38];

        match self {
            Self::Hardly => period / 5,
            Self::With { .. } => period * SHARES[frame as usize % SHARES.len()] / 100,
            Self::TooMuchForOneRefresh => period * 13 / 10,
        }
    }

    fn wakes_late_by(self, frame: u32) -> Duration {
        match self {
            Self::With { others: true } => Duration::from_micros(u64::from(frame * 37 % 350)),
            _ => Duration::ZERO,
        }
    }
}

impl Screen {
    fn showing(desk: Desk, period: Duration, busy: Busy) -> Self {
        let mut screen = Self {
            desk,
            rhythm: Rhythm::new(Refresh::Fixed { period }, Duration::ZERO),
            period,
            busy,
            now: AT_REST,
            frames: 0,
            changes: 0,
            drawn: VecDeque::new(),
            flipped: AT_REST,
            shown: Vec::new(),
        };

        for _ in 0..40 {
            screen.desk.shell.is_stale = true;
            screen.runs_for(period * 3);
        }

        screen.runs_for(period * 8);
        screen
    }

    fn changes(&mut self, how: impl FnOnce(&mut Desk)) {
        how(&mut self.desk);
        self.changes += 1;
        self.shown.clear();
    }

    fn flips_at(&self) -> Option<Duration> {
        let ready = self.drawn.front()?.done.max(self.flipped);
        let beats = (ready - AT_REST).as_nanos() / self.period.as_nanos() + 1;

        Some(AT_REST + self.period * u32::try_from(beats).unwrap())
    }

    fn seen_at(&mut self, at: Duration) -> Seen {
        self.desk.shell.draws_what_is_seen_at(Some(at));

        let seen = self
            .desk
            .pictures()
            .into_iter()
            .zip(self.desk.opacities())
            .collect();

        self.desk.shell.draws_what_is_seen_at(None);
        seen
    }

    fn starts(&mut self) -> Option<Duration> {
        self.rhythm.may_go_ahead(true);
        self.rhythm
            .starts(self.now)
            .or_else(|| self.rhythm.starts_ahead(self.now))
    }

    fn runs_for(&mut self, lasts: Duration) {
        let until = self.now + lasts;

        while self.now < until {
            self.turns();

            let next = [
                self.starts(),
                self.flips_at(),
                self.drawn
                    .iter()
                    .map(|drawn| drawn.done)
                    .find(|done| *done > self.now),
            ]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(until);

            self.now = next.max(self.now + Duration::from_micros(1)).min(until)
                + self.busy.wakes_late_by(self.frames);
        }
    }

    fn turns(&mut self) {
        let flip = self.flips_at().filter(|flip| *flip <= self.now);
        let as_it_should_be = flip.map(|flip| self.seen_at(flip));

        self.desk.shell.time_is(self.now);
        self.desk.shell.beats_on(
            "DP-1",
            Beat {
                shown: self.rhythm.next_beat(self.now),
                period: self.period,
                varies: false,
            },
        );

        if self
            .drawn
            .back()
            .is_some_and(|drawn| drawn.done <= self.now)
        {
            self.rhythm.was_drawn(self.now);
        }

        if self
            .drawn
            .front()
            .is_some_and(|drawn| drawn.done <= self.now)
        {
            self.rhythm.was_done(self.now);
        }

        if let Some(at) = flip
            && let Some(drawn) = self.drawn.pop_front()
        {
            self.rhythm.was_shown(at);
            self.flipped = at;
            self.shown.push(Shown {
                at,
                seen: drawn.seen,
                as_it_should_be: as_it_should_be.filter(|_| drawn.of == self.changes),
            });
        }

        if self.desk.shell.was_stale(self.now) != Stale::Nowhere {
            self.rhythm.has_changed();
        }

        if self.starts().is_some_and(|starts| starts <= self.now) {
            self.draws();
        }
    }

    fn draws(&mut self) {
        let has_one_waiting = !self.drawn.is_empty() && self.rhythm.under_way().is_none();

        if has_one_waiting {
            self.rhythm.was_taken(self.now, Haste::AtTheBeat);

            if self
                .drawn
                .front()
                .is_some_and(|drawn| drawn.done <= self.now)
            {
                self.rhythm.was_done(self.now);
            }

            return;
        }

        let seen = self.seen_at(self.rhythm.next_beat(self.now));
        let begins = self
            .drawn
            .back()
            .map_or(self.now, |before| before.done.max(self.now));

        if self.rhythm.under_way().is_some() {
            self.rhythm.begins_ahead(self.now);
        } else {
            self.rhythm.begins(self.now, Haste::AtTheBeat);
            self.rhythm.draws();
        }

        self.drawn.push_back(Drawn {
            seen,
            of: self.changes,
            done: begins + self.busy.costs(self.frames, self.period),
        });
        self.frames += 1;
    }
}

fn leaves(what: &str, style: Movement) -> (Desk, Leaves) {
    let mut desk = Desk::moving_as(style);

    match what {
        "a window" => {
            let mut program = desk.enter();

            let pane = program.opened(&mut desk, 400, 300);

            (
                desk,
                Box::new(move |desk| {
                    pane.toplevel.destroy();
                    pane.shell.destroy();
                    pane.surface.destroy();
                    desk.talk(&mut program);
                }),
            )
        }

        "a dialog" => {
            let mut program = desk.enter();

            let pane = program.opened(&mut desk, 600, 500);
            let dialog = program.pane();

            dialog.toplevel.set_parent(Some(&pane.toplevel));
            desk.talk(&mut program);
            program.show(&dialog, 300, 200);
            desk.talk(&mut program);

            (
                desk,
                Box::new(move |desk| {
                    dialog.toplevel.destroy();
                    dialog.shell.destroy();
                    dialog.surface.destroy();
                    pane.surface.attach(Some(&program.buffer(600, 500)), 0, 0);
                    pane.surface.commit();
                    desk.talk(&mut program);
                }),
            )
        }

        "a menu" | "a submenu" => {
            let mut program = desk.enter();

            let pane = program.opened(&mut desk, 600, 500);
            let menu = program.opened_menu(&mut desk, &pane.shell, false);
            let leaving = if what == "a menu" {
                menu
            } else {
                program.opened_menu(&mut desk, &menu.shell, false)
            };

            (
                desk,
                Box::new(move |desk| {
                    leaving.popup.destroy();
                    leaving.shell.destroy();
                    leaving.surface.destroy();
                    desk.talk(&mut program);
                    drop(pane);
                }),
            )
        }

        "a leaf of the panel" | "a hint" => {
            let mut shell = desk.let_in(Guest::Part);

            let part = shell.shown_part(&mut desk, parts::panel);
            let size = if what == "a hint" {
                MENU
            } else {
                Size {
                    width: 300,
                    height: 200,
                }
            };
            let positioner = shell.positioner(Rect::new(100, 0, 40, 32), size);

            let leaf = shell.made_menu(None, &positioner, |popup| part.raw.get_popup(popup));

            desk.talk(&mut shell);
            leaf.shell.ack_configure(shell.heard.serial.unwrap());
            leaf.surface
                .attach(Some(&shell.buffer(size.width, size.height)), 0, 0);
            leaf.surface.commit();
            desk.talk(&mut shell);

            (
                desk,
                Box::new(move |desk| {
                    leaf.popup.destroy();
                    leaf.shell.destroy();
                    leaf.surface.destroy();
                    desk.talk(&mut shell);
                    drop(part);
                }),
            )
        }

        _ => {
            let mut shell = desk.let_in(Guest::Part);

            let part = if what == "a notification" {
                let part = shell.part(parts::notices);

                desk.talk(&mut shell);

                let (serial, ..) = *shell.heard.told_sizes.last().unwrap();

                shell.show_part(&part, serial, (300, 90));
                desk.talk(&mut shell);
                part
            } else {
                shell.shown_part(&mut desk, parts::overlay)
            };

            (
                desk,
                Box::new(move |desk| {
                    part.raw.destroy();
                    part.surface.destroy();
                    desk.talk(&mut shell);
                }),
            )
        }
    }
}

fn how_it_leaves(
    what: &str,
    style: Movement,
    (period, busy): (Duration, Busy),
    late_by: Duration,
) -> Vec<Shown> {
    let (desk, leaves) = leaves(what, style);

    let mut screen = Screen::showing(desk, period, busy);

    let at_rest = screen.desk.pictures().len();

    screen.runs_for(late_by);
    screen.changes(leaves);
    screen.runs_for(Duration::from_millis(900));

    let shown = screen.shown;
    let still_there = shown
        .iter()
        .take_while(|shown| {
            shown.seen.len() >= at_rest && shown.seen.iter().all(|(_, opacity)| *opacity > 0.0)
        })
        .count();

    shown.into_iter().take(still_there).collect()
}

fn is_but_a_sliver(seen: &Seen) -> bool {
    const SLIVER: i32 = 4;

    seen.iter()
        .any(|(area, _)| area.size.width.min(area.size.height) <= SLIVER)
}

fn furthest_apart(one: &Seen, other: &Seen) -> (i32, f32) {
    assert_eq!(one.len(), other.len());

    one.iter()
        .zip(other)
        .fold((0, 0.0), |(length, paleness), ((a, seen), (b, wanted))| {
            let sides = [
                a.origin.x - b.origin.x,
                a.origin.y - b.origin.y,
                a.right() - b.right(),
                a.bottom() - b.bottom(),
            ];

            (
                sides.into_iter().map(i32::abs).fold(length, i32::max),
                f32::max(paleness, (seen - wanted).abs()),
            )
        })
}

fn of_each(run: impl Fn(&str, Movement, Duration)) {
    for style in STYLES {
        for what in ALL {
            for period in REFRESHES {
                run(what, style, period);
            }
        }
    }
}

#[test]
fn what_leaves_is_at_every_refresh_where_it_should_be_by_then() {
    of_each(|what, style, period| {
        for busy in [
            Busy::Hardly,
            Busy::With { others: false },
            Busy::With { others: true },
        ] {
            let shown = how_it_leaves(what, style, (period, busy), period / 3);
            let said = (what, style, period, busy);

            for frame in &shown {
                let Some(should_be) = &frame.as_it_should_be else {
                    continue;
                };
                let (aside, paler) = furthest_apart(&frame.seen, should_be);

                assert!(aside <= 1 && paler <= 0.01, "{said:?}: {aside} {paler}");
            }
        }
    });
}

#[test]
fn what_leaves_is_drawn_anew_for_every_refresh_until_it_is_gone() {
    of_each(|what, style, period| {
        for busy in [Busy::Hardly, Busy::With { others: true }] {
            let shown = how_it_leaves(what, style, (period, busy), period / 3);
            let said = (what, style, period, busy);

            assert!(!shown.is_empty(), "{said:?}");

            for pair in shown.windows(2) {
                let apart = pair[1].at - pair[0].at;

                assert!(
                    apart < period * 3 / 2,
                    "{said:?}: nothing for {apart:?} at {:?}",
                    pair[0].at
                );
                assert!(
                    pair[0].seen != pair[1].seen || is_but_a_sliver(&pair[1].seen),
                    "{said:?}: shown twice: {:?}",
                    pair[1].seen
                );
            }
        }
    });
}

#[test]
fn what_leaves_leaves_alike_whenever_within_a_refresh_it_was_closed() {
    of_each(|what, style, period| {
        let runs: Vec<Vec<Shown>> = (0..5)
            .map(|fifth| {
                how_it_leaves(what, style, (period, Busy::Hardly), period * fifth / 5)
                    .into_iter()
                    .skip_while(|shown| shown.as_it_should_be.is_none())
                    .collect()
            })
            .collect();

        for other in &runs[1..] {
            for (one, other) in runs[0].iter().zip(other) {
                let (aside, paler) = furthest_apart(&one.seen, &other.seen);

                assert!(
                    aside <= 1 && paler <= 0.01,
                    "{what} {style:?} {period:?}: {aside} {paler}"
                );
            }
        }
    });
}

#[test]
fn a_card_that_needs_longer_than_a_refresh_still_shows_what_leaves_where_it_is_by_then() {
    of_each(|what, style, period| {
        let shown = how_it_leaves(
            what,
            style,
            (period, Busy::TooMuchForOneRefresh),
            period / 3,
        );

        for frame in &shown {
            if let Some(should_be) = &frame.as_it_should_be {
                let (aside, paler) = furthest_apart(&frame.seen, should_be);

                assert!(
                    aside <= 1 && paler <= 0.01,
                    "{what} {style:?} {period:?}: {aside} {paler}"
                );
            }
        }
    });
}
