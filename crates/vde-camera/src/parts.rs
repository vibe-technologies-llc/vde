use std::{cell::Cell, rc::Rc, time::Duration};

use vde_core::{Picture, Rgb};
use vde_toolkit::{
    Drawn, Element,
    widgets::{Icon, Ink, Rect, Size, Sketch},
};

use crate::app::Message;

pub const SHUTTER_SIDE: f32 = 44.0;
pub const THUMB_WIDE: f32 = 96.0;
pub const THUMB_TALL: f32 = 54.0;
const BLACK: Rgb = Rgb::new(0, 0, 0);
const WHITE: Rgb = Rgb::new(255, 255, 255);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shutter {
    Photo,
    Film,
    Stops,
    StopsCounting,
}

pub fn shown(picture: Option<Picture>, is_dimmed: bool, counted: Option<u32>) -> Element<Message> {
    Element::Filling(Rc::new(move |rect, on| {
        const DIMMED: f32 = 0.45;
        const COUNTED_SIDE: f32 = 112.0;
        const LEAST_SIDE: f32 = 64.0;
        const FOOT: f32 = 82.0;
        const BEHIND_THE_NUMBER: f32 = 0.55;

        let floor = on.wear.floor;

        on.fill(rect, floor, 0.0);

        if let Some(picture) = &picture {
            on.picture(rect, picture);
        }

        if is_dimmed {
            on.faded(rect, BLACK, DIMMED, 0.0);
        }

        if let Some(number) = counted {
            let above_the_bar = rect.height - 2.0 * on.of(FOOT);
            let side = on
                .of(COUNTED_SIDE)
                .min(above_the_bar.max(on.of(LEAST_SIDE)));
            let circle = rect.centered(side, side);

            on.faded(circle, BLACK, BEHIND_THE_NUMBER, side / 2.0);
            on.middle(
                circle,
                &vde_words::numbers().whole(u64::from(number)),
                Ink {
                    colour: WHITE,
                    behind: BLACK,
                    size: Size::Huge,
                    is_bold: true,
                },
            );
        }
    }))
}

pub fn looked(picture: Option<Picture>, lies: Rc<Cell<Rect>>) -> Element<Message> {
    Element::Filling(Rc::new(move |rect, on| {
        let floor = on.wear.floor;

        on.fill(rect, floor, 0.0);

        if let Some(picture) = &picture {
            on.picture(rect, picture);
            lies.set(rect);
        }
    }))
}

pub fn shutter(shutter: Shutter) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(SHUTTER_SIDE),
        tall: SHUTTER_SIDE,
        draw: Rc::new(move |rect, on| {
            const RING: f32 = 3.0;
            const DISC: f32 = 32.0;
            const SQUARE: f32 = 18.0;
            const CORNER: f32 = 5.0;

            let side = on.of(SHUTTER_SIDE);
            let ring = rect.centered(side, side);
            let (text, danger, width) = (on.wear.text, on.wear.danger, on.of(RING));

            on.border(ring, text, side / 2.0, width);

            let disc = ring.centered(on.of(DISC), on.of(DISC));
            let square = ring.centered(on.of(SQUARE), on.of(SQUARE));

            match shutter {
                Shutter::Photo => on.fill(disc, text, on.of(DISC) / 2.0),
                Shutter::Film => on.fill(disc, danger, on.of(DISC) / 2.0),
                Shutter::Stops => on.fill(square, danger, on.of(CORNER)),
                Shutter::StopsCounting => on.fill(square, text, on.of(CORNER)),
            }
        }),
    })
}

pub fn meter(loudness: f32, is_silent: bool) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(72.0),
        tall: SHUTTER_SIDE,
        draw: Rc::new(move |rect, on| {
            const TALL: f32 = 6.0;
            const QUIETEST: f32 = -48.0;

            let tall = on.of(TALL);
            let track = rect.centered(rect.width, tall);
            let (line, lit) = (on.wear.line, on.wear.success);

            on.fill(track, line, tall / 2.0);

            if is_silent || loudness <= 0.0 {
                return;
            }

            let share = (1.0 - 20.0 * loudness.log10() / QUIETEST).clamp(0.0, 1.0);
            let width = (track.width * share).round();

            if width >= tall {
                on.fill(Rect { width, ..track }, lit, tall / 2.0);
            }
        }),
    })
}

pub fn elapsed(time: Duration) -> Element<Message> {
    let told = clock(time);

    Element::Drawn(Drawn {
        wide: Some(96.0),
        tall: 22.0,
        draw: Rc::new(move |rect, on| {
            const DOT: f32 = 10.0;
            const GAP: f32 = 8.0;

            let danger = on.wear.danger;
            let ink = Ink {
                colour: on.wear.text,
                behind: on.wear.raised,
                size: Size::Fixed,
                is_bold: true,
            };
            let (dot, gap) = (on.of(DOT), on.of(GAP));
            let wide = on.measure.width_as(ink.size, ink.is_bold, &told);

            let from = rect.x + ((rect.width - dot - gap - wide) / 2.0).round();

            on.fill(
                Rect::new(from, rect.y + ((rect.height - dot) / 2.0).round(), dot, dot),
                danger,
                dot / 2.0,
            );
            on.left(
                Rect::new(from + dot + gap, rect.y, wide.ceil(), rect.height),
                &told,
                ink,
            );
        }),
    })
}

pub fn thumb(picture: Option<Picture>, lies: Rc<Cell<Rect>>) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(THUMB_WIDE),
        tall: THUMB_TALL,
        draw: Rc::new(move |rect, on: &mut Sketch<'_>| {
            const ICON: f32 = 24.0;
            const CORNER: f32 = 6.0;

            let (floor, faint) = (on.wear.floor, on.wear.faint);
            let room = rect.centered(on.of(THUMB_WIDE), on.of(THUMB_TALL));

            on.fill(room, floor, on.of(CORNER));
            lies.set(room);

            match &picture {
                Some(picture) => on.picture(room, picture),
                None => on.icon_within(room, ICON, Icon::Strip, faint, floor),
            }
        }),
    })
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
