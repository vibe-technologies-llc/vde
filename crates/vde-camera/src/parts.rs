use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use vde_core::{Picture, Pixels, Rgb, Written};
use vde_toolkit::{
    Drawn, Element,
    soft_graph::{self, Curve, Kept, SoftGraph},
    widgets::{Icon, Ink, Rect, Sample, Shape, Size, Sketch, Tint, mixed},
};

use crate::{app::Message, thumbs::Small};

pub const SHUTTER_SIDE: f32 = 58.0;
pub const THUMB_WIDE: f32 = 64.0;
pub const THUMB_TALL: f32 = 44.0;
pub const RING_OF_A_THUMB: f32 = 4.0;
pub const WIDE_WITH_ITS_RING: f32 = THUMB_WIDE + 2.0 * RING_OF_A_THUMB;
pub const TALL_WITH_ITS_RING: f32 = THUMB_TALL + 2.0 * RING_OF_A_THUMB;
const ROUND_A_THUMB: f32 = 6.0;
const BLACK: Rgb = Rgb::new(0, 0, 0);
const WHITE: Rgb = Rgb::new(255, 255, 255);
const COLD: Rgb = Rgb::new(0x6f, 0xa3, 0xe8);
const NEUTRAL: Rgb = Rgb::new(0xe9, 0xe6, 0xdf);
const WARM: Rgb = Rgb::new(0xed, 0xa1, 0x4c);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shutter {
    Photo,
    Film,
    Stops,
    StopsCounting,
}

#[derive(Clone, Debug, Default)]
pub struct Warmths(Rc<RefCell<Option<Picture>>>);

pub fn shown(picture: Option<Picture>, is_dimmed: bool, counted: Option<u32>) -> Element<Message> {
    Element::Filling(Rc::new(move |rect, on| {
        const DIMMED: f32 = 0.45;

        let ground = on.wear.ground;

        on.fill(rect, ground, 0.0);

        if let Some(picture) = &picture {
            on.picture(rect, picture);
        }

        if is_dimmed {
            on.faded(rect, BLACK, DIMMED, 0.0);
        }

        if let Some(number) = counted {
            draw_what_is_counted(number, rect, on);
        }
    }))
}

fn draw_what_is_counted(number: u32, rect: Rect, on: &mut Sketch<'_>) {
    const TALL: f32 = 150.0;
    const SHARE: f32 = 0.5;
    const WEIGHT: u16 = 600;
    const SHADE: f32 = 0.06;
    const AWAY: [(f32, f32); 12] = [
        (-6.0, 0.0),
        (-4.0, -4.0),
        (0.0, -5.0),
        (4.0, -4.0),
        (6.0, 0.0),
        (4.0, 5.0),
        (0.0, 7.0),
        (-4.0, 5.0),
        (-2.0, 0.0),
        (2.0, 0.0),
        (0.0, -2.0),
        (0.0, 3.0),
    ];

    let pixels = on.of(TALL).min(rect.height * SHARE);
    let told = vde_words::numbers().whole(u64::from(number));

    let mut write = |(across, down): (f32, f32), tint| {
        on.shapes.push(Shape::Sample(Box::new(Sample {
            rect: Rect {
                x: rect.x + across,
                y: rect.y + down,
                ..rect
            },
            text: told.as_str().into(),
            family: "".into(),
            pixels,
            weight: WEIGHT,
            is_slanted: false,
            axes: [].into(),
            features: [].into(),
            file: None,
            tint,
            behind: BLACK,
            centred: true,
        })));
    };

    for away in AWAY {
        write(away, Tint::solid(BLACK).faded(SHADE));
    }

    write((0.0, 0.0), Tint::solid(WHITE));
}

pub fn looked(picture: Option<Picture>, lies: Rc<Cell<Rect>>) -> Element<Message> {
    Element::Filling(Rc::new(move |rect, on| {
        let ground = on.wear.ground;

        on.fill(rect, ground, 0.0);

        if let Some(picture) = &picture {
            on.picture(rect, picture);
            lies.set(rect);
        }
    }))
}

pub fn plays() -> Element<Message> {
    const SIDE: f32 = 58.0;
    const SIGN: f32 = 24.0;
    const SEEN: f32 = 0.55;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(|rect, on| {
            let radius = rect.height / 2.0;

            on.faded(rect, BLACK, SEEN, radius);
            on.icon_within(rect, SIGN, Icon::Playing, WHITE, BLACK);
        }),
    })
}

pub fn shutter(shutter: Shutter, is_dead: bool) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(SHUTTER_SIDE),
        tall: SHUTTER_SIDE,
        draw: Rc::new(move |rect, on| {
            const RING: f32 = 3.0;
            const DISC: f32 = 44.0;
            const STOP: (f32, f32) = (22.0, 5.0);
            const STOP_COUNTING: (f32, f32) = (20.0, 4.0);

            let side = on.of(SHUTTER_SIDE);
            let ring = rect.centered(side, side);
            let (text, danger) = if is_dead {
                (on.wear.faint, on.wear.faint)
            } else {
                (on.wear.text, on.wear.danger)
            };

            on.border(ring, text, side / 2.0, on.of(RING));

            let ((side, corner), colour) = match shutter {
                Shutter::Photo => ((DISC, DISC / 2.0), text),
                Shutter::Film => ((DISC, DISC / 2.0), danger),
                Shutter::Stops => (STOP, danger),
                Shutter::StopsCounting => (STOP_COUNTING, text),
            };
            let side = on.of(side);

            on.fill(ring.centered(side, side), colour, on.of(corner));
        }),
    })
}

pub fn sign(icon: Icon, side: f32) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| {
            let (faint, raised) = (on.wear.faint, on.wear.raised);

            on.icon_within(rect, side, icon, faint, raised);
        }),
    })
}

pub fn loudness_as_seen(loudness: f32) -> f32 {
    const QUIETEST: f32 = -48.0;
    const AT_REST: f32 = 0.04;

    if loudness <= 0.0 {
        return AT_REST;
    }

    (1.0 - 20.0 * loudness.log10() / QUIETEST).clamp(AT_REST, 1.0)
}

pub fn heard(loudness: impl ExactSizeIterator<Item = f32>, kept: Kept) -> Element<Message> {
    const WIDE: f32 = 150.0;
    const TALL: f32 = 34.0;

    let last = loudness.len().saturating_sub(1).max(1) as f32;
    let graph = SoftGraph {
        curve: Curve::through(
            loudness
                .enumerate()
                .map(|(at, loudness)| (at as f32 / last, loudness_as_seen(loudness))),
        ),
        ..SoftGraph::default()
    };

    Element::Drawn(Drawn {
        wide: Some(WIDE),
        tall: TALL,
        draw: Rc::new(move |rect, on| soft_graph::draw(&graph, rect, &kept, on)),
    })
}

pub fn elapsed(time: Duration, is_in_the_middle: bool) -> Element<Message> {
    const TALL: f32 = 18.0;

    let told = clock(time);
    let as_wide_as: String = told
        .chars()
        .map(|letter| if letter.is_ascii_digit() { '0' } else { letter })
        .collect();

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            const DOT: f32 = 9.0;
            const GAP: f32 = 7.0;

            let (danger, text, bar) = (on.wear.danger, on.wear.text, on.wear.bar);
            let (dot, gap) = (on.of(DOT), on.of(GAP));
            let wide = on.measure.width_as(Size::Plain, true, &as_wide_as).ceil();

            let beside = if is_in_the_middle {
                (rect.width - dot - gap - wide) / 2.0
            } else {
                0.0
            };
            let from = (rect.x + beside).round();

            on.fill(
                Rect::new(from, rect.y + ((rect.height - dot) / 2.0).round(), dot, dot),
                danger,
                dot / 2.0,
            );
            on.left(
                Rect::new(from + dot + gap, rect.y, wide + gap, rect.height),
                &told,
                Ink::of(text, bar).bold(),
            );
        }),
    })
}

pub fn thumb(
    small: Small,
    stands_for: Icon,
    is_chosen: bool,
    lies: Option<Rc<Cell<Rect>>>,
) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(WIDE_WITH_ITS_RING),
        tall: TALL_WITH_ITS_RING,
        draw: Rc::new(move |rect, on: &mut Sketch<'_>| {
            const ICON: f32 = 20.0;
            const THICK: f32 = 2.0;

            let (raised, faint, accent, bar) =
                (on.wear.raised, on.wear.faint, on.wear.accent, on.wear.bar);
            let room = rect.centered(on.of(THUMB_WIDE), on.of(THUMB_TALL));
            let round = on.of(ROUND_A_THUMB);

            if let Some(lies) = &lies {
                lies.set(room);
            }

            match &small.picture {
                Some(picture) => draw_a_picture_that_fills(picture, room, (round, bar), on),

                None => {
                    on.fill(room, raised, round);
                    on.icon_within(room, ICON, stands_for, faint, raised);
                }
            }

            if let Some(lasts) = small.lasts {
                draw_how_long_it_lasts(lasts, room, on);
            }

            if is_chosen {
                let away = on.of(RING_OF_A_THUMB);
                let thick = on.of(THICK);

                on.border(room.inset(-away), accent, round + away, thick);
            }
        }),
    })
}

fn draw_a_picture_that_fills(
    picture: &Picture,
    room: Rect,
    (round, behind): (f32, Rgb),
    on: &mut Sketch<'_>,
) {
    let (wide, tall) = (picture.size.width as f32, picture.size.height as f32);

    let share = (room.width / wide.max(1.0)).max(room.height / tall.max(1.0));

    let whole = room.centered((wide * share).round(), (tall * share).round());
    let outer = on.clip_within(room);

    on.picture(whole, picture);
    on.border(room.inset(-round), behind, 2.0 * round, round);
    on.clip_to(outer);
}

fn draw_how_long_it_lasts(lasts: Duration, room: Rect, on: &mut Sketch<'_>) {
    const ASIDE: f32 = 5.0;
    const BELOW: f32 = 4.0;
    const SIGN: f32 = 9.0;
    const GAP: f32 = 4.0;
    const TALL: f32 = 15.0;
    const ROUND: f32 = 4.0;
    const SEEN: f32 = 0.58;

    let told = clock(lasts);
    let written = on.measure.width_in(Size::Small, &told).ceil();
    let (aside, sign, gap) = (on.of(ASIDE), on.of(SIGN), on.of(GAP));

    let wide = written + sign + gap + 2.0 * aside;
    let tall = on.of(TALL).max(on.measure.small.height);

    let plate = Rect::new(
        (room.right() - aside - wide).max(room.x).round(),
        (room.bottom() - on.of(BELOW) - tall).round(),
        wide.min(room.width),
        tall,
    );
    let before = Rect {
        x: plate.x + aside,
        width: sign,
        ..plate
    };

    let words = Rect {
        x: before.right() + gap,
        width: written,
        ..plate
    };

    on.faded(plate, BLACK, SEEN, on.of(ROUND));
    on.icon_within(before, SIGN, Icon::Playing, WHITE, BLACK);
    on.left(words, &told, Ink::of(WHITE, BLACK).small());
}

impl Warmths {
    pub fn drawn(&self, at: f32, within: Rect, on: &mut Sketch<'_>) {
        const TRACK: f32 = 4.0;
        const KNOB: f32 = 12.0;
        const AROUND: f32 = 2.5;

        let tall = on.of(TRACK).round();
        let track = within.centered(within.width.round(), tall);

        let picture = self.painted(vde_core::Size {
            width: (track.width as i32).max(1),
            height: (tall as i32).max(1),
        });

        on.picture(track, &picture);

        let (accent, raised) = (on.wear.accent, on.wear.raised);
        let side = on.of(KNOB);
        let knob = Rect::new(
            (track.x + track.width * at - side / 2.0).round(),
            track.y + ((track.height - side) / 2.0).round(),
            side,
            side,
        );

        on.fill(knob, accent, side / 2.0);

        let inner = knob.inset(on.of(AROUND));

        on.fill(inner, raised, inner.width / 2.0);
    }

    fn painted(&self, size: vde_core::Size) -> Picture {
        let mut kept = self.0.borrow_mut();

        if let Some(picture) = kept.as_ref().filter(|picture| picture.size == size) {
            return picture.clone();
        }

        let radius = size.height as f32 / 2.0;
        let pixel = |x: i32, y: i32| {
            let (across, down) = (x as f32 + 0.5, y as f32 + 0.5);
            let beyond = (radius - across)
                .max(across - (size.width as f32 - radius))
                .max(0.0);

            let covered = (radius + 0.5 - beyond.hypot(down - radius)).clamp(0.0, 1.0);

            let Rgb { red, green, blue } = warmth_at(across / size.width as f32);
            let part = |part: u8| (f32::from(part) * covered).round() as u8;

            [
                part(blue),
                part(green),
                part(red),
                (covered * 255.0).round() as u8,
            ]
        };
        let bytes: Vec<u8> = (0..size.height)
            .flat_map(|y| (0..size.width).flat_map(move |x| pixel(x, y)))
            .collect();
        let picture = Picture::written_in(
            Pixels {
                size,
                bytes: bytes.into(),
            },
            Written::default(),
        );

        *kept = Some(picture.clone());
        picture
    }
}

fn warmth_at(share: f32) -> Rgb {
    if share < 0.5 {
        mixed(COLD, NEUTRAL, share * 2.0)
    } else {
        mixed(NEUTRAL, WARM, share * 2.0 - 1.0)
    }
}

pub fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::clock;

    #[test]
    fn the_time_of_a_film_counts_minutes_and_then_hours() {
        for (seconds, told) in [
            (0, "0:00"),
            (65, "1:05"),
            (3600, "1:00:00"),
            (7325, "2:02:05"),
        ] {
            assert_eq!(clock(Duration::from_secs(seconds)), told);
        }
    }
}
