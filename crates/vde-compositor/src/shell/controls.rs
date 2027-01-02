use std::time::Duration;

use vde_core::{Point, Rect, Size};
use vde_protocol::server::vde_film_v1::VdeFilmV1;
use vde_widgets::{Measure, Rect as Spot};
use vde_wm::Placement;

use super::{
    Shell,
    carried::Fade,
    filling::{Spoilt, Stale},
    filmed::Around,
    screens::Screen,
    seat::LEFT,
};
use crate::words;

const LASTS: u32 = 200;
const FOLDS_IN: u32 = 220;
const CALM_AFTER: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlPart {
    Body,
    Pause,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlLook {
    pub seconds: u64,
    pub is_paused: bool,
    pub pointed: Option<ControlPart>,
    pub held: Option<ControlPart>,
    pub unfolded: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenControl {
    pub area: Rect,
    pub look: ControlLook,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlLayout {
    pub size: (f32, f32),
    pub dot: Spot,
    pub time: Spot,
    pub pause: Spot,
    pub stop: Spot,
}

#[derive(Debug)]
pub(super) struct Control {
    around: Around,
    carried: Point,
    comes: Fade,
    unfolds: Fade,
    fades: Fade,
    stirred: Duration,
    seconds: u64,
    was_fading: bool,
    pointed: Option<ControlPart>,
}

#[derive(Clone, Debug)]
pub struct Held {
    film: VdeFilmV1,
    code: u16,
    part: ControlPart,
    from: Point,
    carried: Point,
    is_carried: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Leaving {
    seen: SeenControl,
    goes: Fade,
}

struct Anchor<'a> {
    screen: &'a Screen,
    place: Point,
    size: Size,
}

impl ControlLayout {
    pub fn of(measure: &Measure, seconds: u64, unfolded: f32) -> Self {
        const HEIGHT: f32 = 40.0;
        const ASIDE: f32 = 13.0;
        const DOT: f32 = 9.0;
        const APART: f32 = 8.0;
        const ROUND_A_BUTTON: f32 = 5.0;
        const SIGN: f32 = 13.0;

        let of = |length: f32| measure.of(length);
        let height = of(HEIGHT).max(measure.plain.height + of(2.0 * ROUND_A_BUTTON));

        let side = height - of(2.0 * ROUND_A_BUTTON);
        let top = of(ROUND_A_BUTTON);

        let time = cells_of(&clock_of(seconds), measure).1.ceil();
        let dot = Spot::new(
            of(ASIDE),
            ((height - of(DOT)) / 2.0).round(),
            of(DOT),
            of(DOT),
        );

        let time = Spot::new(dot.right() + of(APART), 0.0, time, height);
        let folded = time.right() + of(ASIDE);

        let pause = Spot::new(time.right() + of(APART), top, side, side);
        let words = measure.width_as(vde_widgets::Size::Plain, true, words::stop_recording());

        let stop = Spot::new(
            pause.right() + of(ROUND_A_BUTTON),
            top,
            (of(10.0) + of(SIGN) + of(8.0) + words + of(10.0)).ceil(),
            side,
        );
        let whole = stop.right() + of(ROUND_A_BUTTON);

        Self {
            size: (
                (folded + (whole - folded) * unfolded).round().max(folded),
                height,
            ),
            dot,
            time,
            pause,
            stop,
        }
    }

    fn part_at(&self, (x, y): (f32, f32), unfolded: f32) -> ControlPart {
        const ENOUGH_TO_BE_PRESSED: f32 = 0.5;

        if unfolded < ENOUGH_TO_BE_PRESSED {
            return ControlPart::Body;
        }

        let holds = |spot: &Spot| {
            (spot.x..spot.right()).contains(&x) && (spot.y..spot.bottom()).contains(&y)
        };

        if holds(&self.pause) {
            ControlPart::Pause
        } else if holds(&self.stop) {
            ControlPart::Stop
        } else {
            ControlPart::Body
        }
    }
}

impl ControlLook {
    const fn at_rest(seconds: u64, is_paused: bool) -> Self {
        Self {
            seconds,
            is_paused,
            pointed: None,
            held: None,
            unfolded: 0.0,
        }
    }
}

impl Control {
    fn fades(&self, now: Duration) -> bool {
        [self.comes, self.unfolds, self.fades]
            .iter()
            .any(|fade| !fade.is_over(now))
    }

    fn is_shown(&self, now: Duration) -> bool {
        self.fades.to > 0.0 || self.fades.at(now) > 0.0
    }

    const fn is_unfolded(&self) -> bool {
        self.unfolds.to > 0.0
    }

    fn grows_calm_at(&self) -> Option<Duration> {
        (self.is_unfolded() && self.pointed.is_none()).then(|| self.stirred + CALM_AFTER)
    }
}

impl Shell {
    pub fn controls_on(&self, screen: &str) -> Vec<SeenControl> {
        let Some(area) = self.area_of(screen).filter(|_| self.may_show_controls()) else {
            return Vec::new();
        };
        let now = self.seen_at();
        let leaving = self.films.leaving.iter().map(|leaving| SeenControl {
            opacity: leaving.seen.opacity * leaving.goes.at(now),
            ..leaving.seen
        });

        self.films
            .told
            .iter()
            .filter(|film| {
                film.control
                    .as_ref()
                    .is_some_and(|control| control.is_shown(now))
            })
            .filter_map(|film| self.seen_control(&film.raw, now))
            .chain(leaving)
            .filter(|seen| seen.area.meets(&area))
            .collect()
    }

    pub(super) fn is_a_control_on(&self, screen: &str) -> bool {
        !self.controls_on(screen).is_empty()
    }

    fn may_show_controls(&self) -> bool {
        !self.is_locked() && self.overview.is_none()
    }

    fn seen_control(&self, of: &VdeFilmV1, now: Duration) -> Option<SeenControl> {
        let film = self.films.told.iter().find(|film| film.raw == *of)?;
        let (control, clock) = (film.control.as_ref()?, film.clock?);

        let unfolded = eased(control.unfolds.at(now));
        let layout = ControlLayout::of(&self.measured_by(), control.seconds, unfolded);
        let held = self.films.held.as_ref().filter(|held| held.film == *of);

        Some(SeenControl {
            area: self.where_the_control_floats(control, &layout)?,
            look: ControlLook {
                pointed: control.pointed,
                held: held.filter(|held| !held.is_carried).map(|held| held.part),
                unfolded,
                ..ControlLook::at_rest(control.seconds, !clock.is_running())
            },
            opacity: control.comes.at(now) * control.fades.at(now),
        })
    }

    pub(super) fn measured_by(&self) -> Measure {
        self.bars().map_or_else(
            || Measure::like(1.0, 7.0, 17.0),
            |bars| bars.measure.clone(),
        )
    }

    fn where_the_control_floats(&self, control: &Control, layout: &ControlLayout) -> Option<Rect> {
        const FROM_THE_EDGE: i32 = 8;

        let Anchor {
            screen,
            place,
            size,
        } = self.anchor_of(&control.around, layout)?;
        let wished = Point {
            x: place.x + control.carried.x,
            y: place.y + control.carried.y,
        };
        let on = self
            .screens
            .iter()
            .find(|screen| screen.area.holds(wished))
            .unwrap_or(screen);
        let room = on.area.inset(FROM_THE_EDGE);

        Some(Rect {
            origin: Point {
                x: within(
                    wished.x - size.width,
                    room.origin.x,
                    room.right() - size.width,
                ),
                y: within(wished.y, room.origin.y, room.bottom() - size.height),
            },
            size,
        })
    }

    fn anchor_of(&self, around: &Around, layout: &ControlLayout) -> Option<Anchor<'_>> {
        const APART: i32 = 14;
        const PAST_THE_CORNERS: i32 = 6;
        const FROM_THE_EDGE: i32 = 8;

        let (screen, area) = self.recorded_on(around)?;
        let size = Size {
            width: layout.size.0 as i32,
            height: layout.size.1 as i32,
        };
        let room = if self.is_filled_by_a_window(screen) {
            screen.area
        } else {
            self.free_on(screen)
        }
        .inset(FROM_THE_EDGE);

        let right = if area == screen.area {
            area.origin.x + (area.size.width + size.width) / 2
        } else {
            (area.right() + PAST_THE_CORNERS).min(room.right())
        };
        let below = area.bottom() + APART;
        let above = area.origin.y - APART - size.height;
        let inside = (area.bottom() - APART).min(room.bottom()) - size.height;

        let y = if area == screen.area {
            room.origin.y
        } else if below + size.height <= room.bottom() {
            below
        } else if area.size.height < 3 * size.height && above >= room.origin.y {
            above
        } else {
            inside
        };

        Some(Anchor {
            screen,
            place: Point { x: right, y },
            size,
        })
    }

    fn recorded_on(&self, around: &Around) -> Option<(&Screen, Rect)> {
        match around {
            Around::Part { screen, part } => {
                let screen = self.screen_named(screen)?;
                let scale = screen.shown.scale.factor();
                let logical = |pixels: i32| (f64::from(pixels) / scale).round() as i32;

                let area = Rect::new(
                    screen.area.origin.x + logical(part.origin.x),
                    screen.area.origin.y + logical(part.origin.y),
                    logical(part.size.width),
                    logical(part.size.height),
                );

                Some((screen, area.shared_with(&screen.area)?))
            }

            Around::Window(window) => {
                let known = self.desktop.window(*window)?;

                if known.is_minimized || !self.desktop.is_here(self.desktop.head_of(*window)) {
                    return None;
                }

                let area = self.area_of_window(known);
                let middle = Point {
                    x: area.origin.x + area.size.width / 2,
                    y: area.origin.y + area.size.height / 2,
                };

                let screen = self
                    .screens
                    .iter()
                    .find(|screen| screen.area.holds(middle))
                    .or_else(|| self.screens.iter().find(|screen| screen.area.meets(&area)))?;

                Some((screen, area.shared_with(&screen.area)?))
            }

            Around::Nothing => None,
        }
    }

    fn is_filled_by_a_window(&self, screen: &Screen) -> bool {
        self.desktop.lowest_first().any(|window| {
            window.placement == Placement::Fullscreen && self.area_of_window(window) == screen.area
        })
    }

    pub(super) fn a_control_floats_by(&mut self, film: &VdeFilmV1, around: Around) {
        let now = self.now;
        let comes = Fade {
            from: 0.0,
            to: 1.0,
            began: now,
            lasts: self.moving.lasts(LASTS),
        };
        let stands = Fade {
            from: 1.0,
            to: 1.0,
            began: now,
            lasts: Duration::ZERO,
        };

        if let Some(film) = self.films.told.iter_mut().find(|told| told.raw == *film) {
            film.control = Some(Control {
                around,
                carried: Point::default(),
                comes,
                unfolds: stands,
                fades: stands,
                stirred: now,
                seconds: film.clock.map_or(0, |clock| clock.at(now).as_secs()),
                was_fading: true,
                pointed: None,
            });
            self.is_stale = true;
        }
    }

    pub(super) fn its_control_goes(&mut self, film: &VdeFilmV1) {
        let now = self.now;

        if let Some(seen) = self.seen_control(film, now) {
            self.films.leaving.push(Leaving {
                seen,
                goes: Fade {
                    from: 1.0,
                    to: 0.0,
                    began: now,
                    lasts: self.moving.lasts(LASTS),
                },
            });
            self.is_stale = true;
        }

        self.films.held.take_if(|held| held.film == *film);
    }

    pub(super) fn the_control_was_stirred(&mut self, film: &VdeFilmV1) {
        self.films.stale.join(self.spoilt_by_controls());

        let now = self.now;
        let lasts = self.moving.lasts(FOLDS_IN);

        let control = self
            .films
            .told
            .iter_mut()
            .find(|told| told.raw == *film)
            .and_then(|film| film.control.as_mut());

        if let Some(control) = control {
            control.stirred = now;
            turned(&mut control.unfolds, 1.0, now, lasts);
            turned(&mut control.fades, 1.0, now, lasts);
        }
    }

    fn spoilt_by_controls(&self) -> Stale {
        let screens = self
            .screens
            .iter()
            .filter(|screen| self.is_a_control_on(&screen.shown.name))
            .map(|screen| Spoilt {
                screen: screen.shown.name.clone(),
                only_in: None,
            })
            .collect();

        Stale::On(screens)
    }

    pub(super) fn keep_the_controls(&mut self) {
        const FAINT: f32 = 0.8;

        if self.films.told.is_empty() && self.films.leaving.is_empty() {
            return;
        }

        let now = self.now;
        let lasts = self.moving.lasts(FOLDS_IN);
        let filled: Vec<bool> = self
            .films
            .told
            .iter()
            .map(|film| {
                film.control
                    .as_ref()
                    .and_then(|control| self.recorded_on(&control.around))
                    .is_some_and(|(screen, _)| self.is_filled_by_a_window(screen))
            })
            .collect();
        let held = self.films.held.as_ref().map(|held| held.film.clone());
        let mut has_changed = false;
        let was_on = self.spoilt_by_controls();

        for (film, is_filled) in self.films.told.iter_mut().zip(filled) {
            let (Some(control), Some(clock)) = (&mut film.control, film.clock) else {
                continue;
            };
            let seconds = clock.at(now).as_secs();

            let fades = control.fades(now);

            has_changed |= std::mem::replace(&mut control.seconds, seconds) != seconds
                && control.is_shown(now);
            has_changed |= std::mem::replace(&mut control.was_fading, fades) || fades;

            let is_calm = held.as_ref() != Some(&film.raw)
                && control.grows_calm_at().is_none_or(|at| at <= now)
                && control.pointed.is_none();

            if is_calm {
                let rests_at = if is_filled { 0.0 } else { FAINT };

                has_changed |= turned(&mut control.unfolds, 0.0, now, lasts);
                has_changed |= turned(&mut control.fades, rests_at, now, lasts);
            }
        }

        has_changed |= !self.films.leaving.is_empty();
        self.films
            .leaving
            .retain(|leaving| !leaving.goes.is_over(now));

        if has_changed {
            self.look_below_the_pointer(now.as_millis() as u32);
            self.films.stale.join(was_on);
            self.films.stale.join(self.spoilt_by_controls());
        }
    }

    pub(super) fn looks_at_the_controls_at(&self) -> Option<Duration> {
        if !self.may_show_controls() || self.are_all_screens_at_rest() {
            return None;
        }

        self.films
            .told
            .iter()
            .filter_map(|film| {
                let (control, clock) = (film.control.as_ref()?, film.clock?);

                self.recorded_on(&control.around)?;

                let next_second = (clock.is_running() && control.is_shown(self.now)).then(|| {
                    self.now + Duration::from_secs(1)
                        - Duration::from_nanos(clock.at(self.now).subsec_nanos().into())
                });

                next_second.into_iter().chain(control.grows_calm_at()).min()
            })
            .min()
    }

    fn control_at(&self, at: Point) -> Option<(VdeFilmV1, ControlPart)> {
        if !self.may_show_controls() || self.is_the_pointer_locked() {
            return None;
        }

        self.films.told.iter().rev().find_map(|film| {
            let seen = self.seen_control(&film.raw, self.now)?;

            if !seen.area.holds(at) {
                return None;
            }

            let layout =
                ControlLayout::of(&self.measured_by(), seen.look.seconds, seen.look.unfolded);
            let within = (
                (at.x - seen.area.origin.x) as f32,
                (at.y - seen.area.origin.y) as f32,
            );

            Some((film.raw.clone(), layout.part_at(within, seen.look.unfolded)))
        })
    }

    pub(super) fn is_a_control_at(&self, place: (f64, f64)) -> bool {
        self.control_at(floored(place)).is_some()
    }

    pub(super) fn look_at_the_controls(&mut self, place: Option<(f64, f64)>) -> bool {
        if self.films.told.is_empty() {
            return false;
        }

        let below = place.and_then(|place| self.control_at(floored(place)));
        let mut turned_to = None;
        let now = self.now;

        for film in &mut self.films.told {
            let Some(control) = &mut film.control else {
                continue;
            };
            let part = below
                .as_ref()
                .filter(|(raw, _)| *raw == film.raw)
                .map(|(_, part)| *part);

            if std::mem::replace(&mut control.pointed, part) != part {
                control.stirred = now;
                turned_to = Some(film.raw.clone());
            }
        }

        if let Some(film) = turned_to {
            self.the_control_was_stirred(&film);
        }

        below.is_some()
    }

    pub(super) fn click_a_control(&mut self, code: u16, is_pressed: bool) -> bool {
        let Some(at) = self.seat.place().map(floored) else {
            return false;
        };

        if is_pressed {
            if self.films.held.is_some() {
                return true;
            }

            let Some((film, part)) = self.control_at(at).filter(|_| !self.seat.is_pressed()) else {
                return false;
            };

            self.the_control_was_stirred(&film);
            self.films.held = Some(Held {
                carried: self.carried_from_its_place(&film),
                film,
                code,
                part,
                from: at,
                is_carried: false,
            });
            return true;
        }

        let Some(held) = self.films.held.take_if(|held| held.code == code) else {
            return false;
        };

        self.the_control_was_stirred(&held.film);

        let is_meant = code == LEFT
            && !held.is_carried
            && self.control_at(at) == Some((held.film.clone(), held.part));

        if is_meant {
            self.does_what_was_pressed(&held);
        }

        true
    }

    fn does_what_was_pressed(&self, held: &Held) {
        let is_running = self
            .films
            .told
            .iter()
            .find(|film| film.raw == held.film)
            .and_then(|film| film.clock)
            .is_some_and(|clock| clock.is_running());

        match held.part {
            ControlPart::Stop => held.film.stop(),
            ControlPart::Pause if is_running => held.film.pause(),
            ControlPart::Pause => held.film.resume(),
            ControlPart::Body => {}
        }
    }

    fn carried_from_its_place(&self, of: &VdeFilmV1) -> Point {
        let found = self
            .films
            .told
            .iter()
            .find(|film| film.raw == *of)
            .and_then(|film| film.control.as_ref())
            .and_then(|control| {
                let layout = ControlLayout::of(&self.measured_by(), control.seconds, 1.0);
                let floats = self.where_the_control_floats(control, &layout)?;
                let Anchor { place, size, .. } = self.anchor_of(&control.around, &layout)?;

                Some(Point {
                    x: floats.origin.x + size.width - place.x,
                    y: floats.origin.y - place.y,
                })
            });

        found.unwrap_or_default()
    }

    pub(super) fn carry_the_control(&mut self) -> bool {
        const CARRIED_AFTER: i32 = 4;

        let Some(at) = self.seat.place().map(floored) else {
            return false;
        };
        let Some(held) = &mut self.films.held else {
            return false;
        };

        let by = Point {
            x: at.x - held.from.x,
            y: at.y - held.from.y,
        };

        held.is_carried |= held.code == LEFT && by.x.abs().max(by.y.abs()) > CARRIED_AFTER;

        if !held.is_carried {
            return true;
        }

        let held = held.clone();

        self.films.stale.join(self.spoilt_by_controls());

        let control = self
            .films
            .told
            .iter_mut()
            .find(|film| film.raw == held.film)
            .and_then(|film| film.control.as_mut());

        if let Some(control) = control {
            control.carried = Point {
                x: held.carried.x + by.x,
                y: held.carried.y + by.y,
            };
        }

        self.films.stale.join(self.spoilt_by_controls());
        true
    }
}

pub fn clock_of(seconds: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;

    let (hours, minutes, seconds) = (seconds / HOUR, seconds % HOUR / MINUTE, seconds % MINUTE);

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub fn cells_of(clock: &str, measure: &Measure) -> (Vec<(char, f32, f32)>, f32) {
    let wide = |letter: char| {
        measure.width_as(
            vde_widgets::Size::Plain,
            true,
            letter.encode_utf8(&mut [0; 4]),
        )
    };
    let widest = ('0'..='9').map(wide).fold(0.0, f32::max);
    let mut x = 0.0;

    let cells = clock
        .chars()
        .map(|letter| {
            let width = if letter.is_ascii_digit() {
                widest
            } else {
                wide(letter)
            };
            let cell = (letter, x, width);

            x += width;
            cell
        })
        .collect();

    (cells, x)
}

fn turned(fade: &mut Fade, to: f32, now: Duration, lasts: Duration) -> bool {
    let is_another = fade.to != to;

    if is_another {
        *fade = Fade {
            from: fade.at(now),
            to,
            began: now,
            lasts,
        };
    }

    is_another
}

fn eased(share: f32) -> f32 {
    share * share * (3.0 - 2.0 * share)
}

fn within(value: i32, least: i32, most: i32) -> i32 {
    value.min(most).max(least)
}

fn floored((x, y): (f64, f64)) -> Point {
    Point {
        x: x.floor() as i32,
        y: y.floor() as i32,
    }
}
