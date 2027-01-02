use std::{cell::RefCell, rc::Rc};

use vde_core::{Picture, Pixels, Rgb, Size};
use vde_drives::{Disk, Holds};
use vde_toolkit::{
    Area, Drawn, Element, Menus, Steered, Wide,
    soft_graph::looks_like,
    widgets::{Entry, Icon, Ink, Measure, Rect, Size as Letters, Sketch, mixed},
};
use vde_words::sized;

use crate::{
    acts::{makes_a_part_in, menu_of_a_part},
    app::{Disks, Message},
    draft::{BETWEEN, Draft, Layout, Stretch, stretches_of},
    listing::used_of,
    naming::{lock_of, name_of},
    parts::View,
    words,
};

pub const SMALL: f32 = 6.0;
const TALL: f32 = 60.0;
const LOW: f32 = 26.0;
const ROUND: f32 = 8.0;
const CHOSEN: f32 = 0.2;
const USED_OF_THE_CHOSEN: f32 = 0.24;
const RAISED: f32 = 0.08;
const USED: f32 = 0.11;

#[derive(Clone, Default)]
pub struct Hatched(Rc<RefCell<Option<(Hatching, Picture)>>>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hatching {
    size: Size,
    ink: Rgb,
    ground: Rgb,
    scale: f32,
}

#[derive(Clone)]
struct Segment {
    name: String,
    size: String,
    number: String,
    lock: Option<Icon>,
    share: Option<f32>,
    is_chosen: bool,
    is_low: bool,
    lies_on_nothing: bool,
    hatched: Option<Hatched>,
}

impl Hatching {
    fn drawn(self) -> Pixels {
        const APART: f32 = 7.0;
        const SEEN: f32 = 0.13;

        let (wide, tall) = (self.size.width as usize, self.size.height as usize);
        let (apart, thick) = (APART * self.scale, self.scale.max(1.0));
        let seen = looks_like(SEEN, self.ink, self.ground);
        let Rgb { red, green, blue } = self.ink;
        let mut pixels = Pixels::clear(self.size);

        for (at, pixel) in pixels.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((at % wide) as f32 + 0.5, (at / wide) as f32 + 0.5);

            let across = ((x + y) * std::f32::consts::FRAC_1_SQRT_2).rem_euclid(apart);
            let away = (across - apart / 2.0).abs();

            let line = (thick / 2.0 + 0.5 - away).clamp(0.0, 1.0);
            let corner = within_the_corners((x, y), (wide as f32, tall as f32), self.scale);

            let covered = line * corner * seen;

            *pixel = [blue, green, red, u8::MAX]
                .map(|colour| (f32::from(colour) * covered).round() as u8);
        }

        pixels
    }
}

impl Hatched {
    fn lies(&self, rect: Rect, on: &mut Sketch<'_>) {
        let (left, top) = (rect.x.round(), rect.y.round());

        let (wide, tall) = (rect.right().round() - left, rect.bottom().round() - top);

        if wide < 1.0 || tall < 1.0 {
            return;
        }

        let wanted = Hatching {
            size: Size {
                width: wide as i32,
                height: tall as i32,
            },
            ink: on.wear.text,
            ground: on.wear.bar,
            scale: on.measure.scale,
        };
        let mut kept = self.0.borrow_mut();

        let known = kept.take().filter(|(hatching, _)| *hatching == wanted);
        let (_, picture) =
            kept.insert(known.unwrap_or_else(|| (wanted, Picture::from(wanted.drawn()))));

        on.picture(Rect::new(left, top, wide, tall), picture);
    }
}

impl Segment {
    fn of(app: &Disks, stretch: &Stretch<'_>, place: usize, is_chosen: bool, is_low: bool) -> Self {
        let name = if stretch.is_free() {
            words::unallocated().to_owned()
        } else {
            name_of(stretch)
        };

        Self {
            name,
            size: sized(stretch.size),
            number: stretch
                .part
                .and_then(|part| part.number)
                .map_or_else(String::new, |number| number.to_string()),
            lock: stretch.part.and_then(lock_of),
            share: used_of(stretch, &app.seen).map(|used| used as f32 / stretch.size.max(1) as f32),
            is_chosen,
            is_low,
            lies_on_nothing: false,
            hatched: stretch.is_free().then(|| app.hatched(place, is_low)),
        }
    }

    fn draw(&self, rect: Rect, on: &mut Sketch<'_>) {
        const BESIDE: f32 = 10.0;
        const BESIDE_AT_LEAST: f32 = 6.0;
        const LOCK: f32 = 13.0;
        const BEFORE_THE_LOCK: f32 = 7.0;

        let wear = *on.wear;
        let round = on.of(ROUND);
        let is_high = wear.is_in_high_contrast;
        let needed = wear.promised_letter();
        let scale_fill = if is_high { 0.45 } else { 1.0 };

        let (mut ink, mut quiet, lit, strength) = if self.is_chosen {
            (
                wear.accent_ink,
                wear.accent_ink,
                wear.accent,
                USED_OF_THE_CHOSEN * scale_fill,
            )
        } else {
            (wear.text, wear.faint, wear.text, USED * scale_fill)
        };
        let ground = match (self.is_chosen, &self.hatched) {
            (true, _) => mixed(wear.ground, wear.accent, CHOSEN * scale_fill),
            (false, Some(_)) => wear.bar,
            (false, None) => mixed(wear.ground, wear.text, RAISED * scale_fill),
        };

        if self.lies_on_nothing {
            on.fill(rect, ground, round);
        } else if !self.is_chosen {
            let raised = if self.hatched.is_some() {
                RAISED / 2.0
            } else {
                RAISED
            } * scale_fill;

            on.faded(
                rect,
                wear.text,
                looks_like(raised, wear.text, wear.ground),
                round,
            );
        }

        if let Some(hatched) = &self.hatched {
            hatched.lies(rect, on);
        }

        let share = self.share.unwrap_or_default().clamp(0.0, 1.0);

        if share > 0.0 {
            let outer = on.clip_within(Rect {
                width: (rect.width * share).round(),
                ..rect
            });

            on.faded(rect, lit, looks_like(strength, lit, ground), round);
            on.clip_to(outer);
        }

        let behind = mixed(ground, lit, if share > 0.3 { strength } else { 0.0 });
        let filled = mixed(ground, lit, strength);

        if is_high
            || vde_toolkit::theme::contrast(ink, behind) < needed
            || vde_toolkit::theme::contrast(ink, filled) < needed
        {
            ink = wear.text;
        }

        if is_high
            || vde_toolkit::theme::contrast(quiet, behind) < needed
            || vde_toolkit::theme::contrast(quiet, filled) < needed
        {
            quiet = wear.text;
        }

        let named = on.measure.width_as(Letters::Plain, true, &self.name);
        let least = on.of(if self.hatched.is_some() {
            BESIDE_AT_LEAST
        } else {
            BESIDE
        });
        let beside = on.of(BESIDE).min(((rect.width - named) / 2.0).floor());
        let room = (rect.width - 2.0 * beside).max(0.0);

        if beside < least {
            on.middle(rect, &self.number, Ink::of(quiet, behind).small());
            on.cut.push((rect, format!("{}\n{}", self.name, self.size)));
            return;
        }

        let (first, second) = lines_within(rect, on.measure, self.is_low);
        let first = Rect {
            x: rect.x + beside,
            width: room,
            ..first
        };
        let name_ink = Ink::of(ink, behind).bold();

        on.left(first, &self.name, name_ink);
        on.tell_if_cut(first, &self.name, name_ink);

        let (lock, before) = (on.of(LOCK), on.of(BEFORE_THE_LOCK));

        if let Some(sign) = self.lock.filter(|_| named + before + lock <= room) {
            let at = Rect {
                x: first.x + named + before,
                width: lock,
                ..first
            };

            on.icon_within(at, LOCK, sign, ink, behind);
        }

        if let Some(second) = second {
            let second = Rect {
                x: rect.x + beside,
                width: room,
                ..second
            };
            let size_ink = Ink::of(quiet, behind).small();

            on.left(second, &self.size, size_ink);
            on.tell_if_cut(second, &self.size, size_ink);
        } else {
            on.cut.push((rect, format!("{}\n{}", self.name, self.size)));
        }
    }
}

pub fn percent(share: f32) -> String {
    words::percent((share.clamp(0.0, 1.0) * 100.0).floor() as u32)
}

pub fn lines_within(rect: Rect, measure: &Measure, is_one: bool) -> (Rect, Option<Rect>) {
    const FIRST: f32 = 18.0;
    const SECOND: f32 = 16.0;

    if is_one {
        return (rect, None);
    }

    let tall = |least, letters| measure.of(least).max(measure.letters(letters).height);
    let (first, second) = (tall(FIRST, Letters::Plain), tall(SECOND, Letters::Small));

    let top = rect.y + ((rect.height - first - second) / 2.0).round();

    (
        Rect {
            y: top,
            height: first,
            ..rect
        },
        Some(Rect {
            y: top + first,
            height: second,
            ..rect
        }),
    )
}

pub fn view(app: &Disks, disk: &Disk) -> View {
    let stretches = app.stretches(disk);
    let layout = Layout::of(&stretches, app.room());
    let chosen = app.stretch(disk).map(|stretch| stretch.start);
    let last = stretches.len().saturating_sub(1);

    let segments = stretches
        .iter()
        .zip(&layout.all)
        .enumerate()
        .map(|(place, (stretch, laid))| {
            let is_chosen = chosen == Some(stretch.start);
            let segment = Segment::of(app, stretch, place, is_chosen, false);
            let spoken = format!("{}, {}", name_of(stretch), segment.size);

            let drawn = Element::Drawn(Drawn {
                wide: None,
                tall: TALL,
                draw: Rc::new(move |rect, on| segment.draw(rect, on)),
            });

            Element::from(Area {
                wide: if place == last {
                    Wide::Stretched
                } else {
                    Wide::Fixed(laid.wide)
                },
                least: TALL,
                is_chosen,
                means: Some(Message::ChoosesPiece(stretch.start)),
                menu: Some(menu_of(app, disk, stretch)),
                ..Area::of(format!("piece:{}", stretch.start), drawn)
            })
            .called(spoken)
        })
        .collect();

    Element::with_one_mark(
        format!("pieces of {}", disk.id()),
        Element::apart(BETWEEN as u16, segments),
    )
}

pub fn menu_of(app: &Disks, disk: &Disk, stretch: &Stretch<'_>) -> Menus<Message> {
    let standing = app.standing(disk);

    if let Some(part) = stretch.part {
        return menu_of_a_part(&app.seen, disk, part, standing);
    }

    let makes = makes_a_part_in(&app.seen, disk, stretch.piece(), standing).map(|means| Entry {
        text: words::new_part_ellipsis().to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
        icon: Icon::Plus,
        means,
    });

    Rc::new(move || makes.iter().map(|makes| vec![makes.clone()]).collect())
}

pub fn drafted(app: &Disks, disk: &Disk, draft: &Draft) -> View {
    const PAST_THE_EDGES: f32 = 4.0;
    const HANDLE: f32 = 4.0;

    let room = app.room();
    let stretches = app.stretches(disk);

    let layout = Layout::of(&stretches, room);
    let edge = draft.edge_within(disk, room).unwrap_or_default();
    let is_resized = matches!(draft, Draft::Resizes(_));
    let chosen = draft.part().device.clone();

    let segments: Vec<Segment> = stretches
        .iter()
        .enumerate()
        .map(|(place, stretch)| {
            let is_chosen = stretch.part.is_some_and(|part| part.device == chosen);

            Segment {
                lies_on_nothing: true,
                ..Segment::of(app, stretch, place, is_chosen, false)
            }
        })
        .collect();

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL + 2.0 * PAST_THE_EDGES,
        draw: Rc::new(move |rect, on| {
            let scale = rect.width / room.max(1.0);
            let past = on.of(PAST_THE_EDGES);

            let strip = Rect {
                y: rect.y + past,
                height: rect.height - 2.0 * past,
                ..rect
            };

            lay(&segments, &layout, (strip, scale), on);

            if is_resized {
                let wide = on.of(HANDLE);
                let left = (rect.x + edge * scale + on.of(BETWEEN / 2.0) - wide / 2.0)
                    .min(rect.right() - wide);
                let accent = on.wear.accent;

                on.fill(
                    Rect {
                        x: left.round(),
                        width: wide,
                        ..rect
                    },
                    accent,
                    wide / 2.0,
                );
            }
        }),
    });

    let sizing = draft.sizing();
    let name = match draft {
        Draft::Resizes(_) => words::size_of(crate::naming::part_called(draft.part())),
        Draft::Moves(_) => words::space_before().to_owned(),
    };

    drawn.stroked(Message::Drags).steered(Steered {
        key: "draft".to_owned(),
        told: sized(sizing.now()),
        is_holding: true,
        said: Rc::new(Message::Steers),
        name,
    })
}

pub fn low(app: &Disks, disk: &Disk) -> View {
    let room = app.room();
    let stretches = stretches_of(disk, None);

    let layout = Layout::true_to_scale(&stretches, disk.size, room);

    let segments: Vec<Segment> = stretches
        .iter()
        .enumerate()
        .map(|(place, stretch)| Segment::of(app, stretch, place, false, true))
        .collect();

    Element::Drawn(Drawn {
        wide: None,
        tall: LOW,
        draw: Rc::new(move |rect, on| {
            let island = on.island_within(rect);

            lay(&segments, &layout, (rect, rect.width / room.max(1.0)), on);
            on.island_to(island);
        }),
    })
}

fn lay(segments: &[Segment], layout: &Layout, (strip, scale): (Rect, f32), on: &mut Sketch<'_>) {
    for (segment, laid) in segments.iter().zip(&layout.all) {
        let (left, right) = (laid.left * scale, (laid.left + laid.wide) * scale);

        segment.draw(
            Rect {
                x: (strip.x + left).round(),
                width: right.round() - left.round(),
                ..strip
            },
            on,
        );
    }
}

pub fn small(app: &Disks, disk: &Disk, is_chosen: bool) -> View {
    const LEAST_SHARE: f64 = 0.04;
    const LEAST_WIDE: f32 = 5.0;
    const LEAST_USED: f32 = 0.04;
    const GROUND: f32 = 0.15;
    const GROUND_OF_THE_FREE: f32 = 0.06;
    const INK: f32 = 0.46;

    let shown: Vec<(u64, Option<f32>, bool)> = stretches_of(disk, None)
        .iter()
        .filter(|stretch| stretch.size as f64 > disk.size as f64 * LEAST_SHARE)
        .map(|stretch| {
            let holds_files = stretch
                .part
                .is_some_and(|part| matches!(part.holds, Holds::Files(_)));
            let share = used_of(stretch, &app.seen)
                .filter(|_| holds_files)
                .map(|used| (used as f32 / stretch.size.max(1) as f32).clamp(LEAST_USED, 1.0));

            (stretch.size, share, stretch.is_free())
        })
        .collect();

    Element::Drawn(Drawn {
        wide: None,
        tall: SMALL,
        draw: Rc::new(move |rect, on| {
            let between = on.of(BETWEEN);
            let least = on.of(LEAST_WIDE);
            let round = rect.height / 2.0;

            let gaps = between * shown.len().saturating_sub(1) as f32;
            let spare = (rect.width - gaps - least * shown.len() as f32).max(0.0);
            let whole: f64 = shown.iter().map(|(size, ..)| *size as f64).sum();
            let (text, accent, behind) = (on.wear.text, on.wear.accent, on.wear.bar);

            let mut left = rect.x;

            for (size, share, is_free) in &shown {
                let wide = least + spare * (*size as f64 / whole.max(1.0)) as f32;
                let piece = Rect {
                    x: left.round(),
                    width: (left + wide).round() - left.round(),
                    ..rect
                };
                let ground = if *is_free { GROUND_OF_THE_FREE } else { GROUND };

                on.faded(piece, text, looks_like(ground, text, behind), round);

                if let Some(share) = share {
                    let full = Rect {
                        width: (piece.width * share).max(rect.height.min(piece.width)),
                        ..piece
                    };
                    let (ink, opacity) = if is_chosen {
                        (accent, 1.0)
                    } else {
                        (text, looks_like(INK, text, behind))
                    };

                    on.faded(full, ink, opacity, round);
                }

                left += wide + between;
            }
        }),
    })
}

fn within_the_corners((x, y): (f32, f32), (wide, tall): (f32, f32), scale: f32) -> f32 {
    let radius = ROUND * scale;
    let beyond = |at: f32, side: f32| (radius - at).max(at - (side - radius)).max(0.0);

    (radius + 0.5 - beyond(x, wide).hypot(beyond(y, tall))).clamp(0.0, 1.0)
}
