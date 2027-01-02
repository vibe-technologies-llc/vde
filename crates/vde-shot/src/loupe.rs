use vde_core::{Picture, Rgb};
use vde_toolkit::{
    config::ColourFormat,
    widgets,
    widgets::{Coming, Entrance, Ink, Rect, Sketch, named},
};

use crate::{
    colours::{self, Colour},
    part::colour_at,
    placing,
};

pub struct Glass<'a> {
    pub picture: &'a Picture,
    pub pixel: (i32, i32),
    pub is_wide: bool,
    pub reach: i32,
    pub colour: [u8; 3],
    pub written: String,
    pub below: String,
}

impl<'a> Glass<'a> {
    pub fn over(picture: &'a Picture, pixel: (i32, i32), place: (i32, i32)) -> Option<Self> {
        let colour = colour_at(picture, pixel)?;

        Some(Self {
            picture,
            pixel,
            is_wide: false,
            reach: 0,
            colour,
            written: colours::written(Colour::plain(colour), ColourFormat::Hex),
            below: format!("{}, {}", place.0, place.1),
        })
    }
}

pub fn draw(
    screen: Rect,
    on: &mut Sketch<'_>,
    Glass {
        picture,
        pixel: (x, y),
        is_wide,
        reach: sampled,
        colour: [red, green, blue],
        written,
        below,
    }: Glass<'_>,
    pointer: (f32, f32),
) {
    const DOWN: i32 = 7;
    const SIDE: f32 = 9.0;
    const LINE: f32 = 17.0;
    const ABOVE_THE_LINES: f32 = 7.0;
    const ASIDE: f32 = 10.0;
    const SAMPLE: f32 = 12.0;
    const BESIDE_THE_SAMPLE: f32 = 7.0;
    const ROUND: f32 = 10.0;
    const WHITE: Rgb = Rgb::new(255, 255, 255);
    const CELLS_OF_A_CORNER: i32 = 2;

    let reach = if is_wide { DOWN + 2 } else { DOWN };
    let side = on.of(SIDE).round().max(1.0);

    let across = side * (2 * reach + 1) as f32;
    let down = side * (2 * DOWN + 1) as f32;
    let line = on
        .of(LINE)
        .max(on.measure.letters(widgets::Size::Plain).height)
        .round();
    let told = 2.0 * (line + on.of(ABOVE_THE_LINES).round());
    let thin = on.thin().round();

    let size = (across + 2.0 * thin, down + told + 2.0 * thin);
    let aside = placing::of_the_loupe(pointer, screen, size, on.measure);
    let (left, top) = ((pointer.0 + aside.0).round(), (pointer.1 + aside.1).round());

    let card = Rect::new(left, top, size.0, size.1);
    let glass = Rect::new(left + thin, top + thin, across, down);
    let wear = *on.wear;

    on.come(Coming {
        is_there: true,
        ..Coming::from(Entrance::Of(named("the loupe")), (0.0, 0.0)).at(aside)
    });
    on.card(card, wear.bar, on.of(ROUND));

    let inner = on.of(ROUND) - thin;
    let rounded_above = Rect {
        height: glass.height + inner,
        ..glass
    };

    for down in -DOWN..=DOWN {
        for right in -reach..=reach {
            if let Some([red, green, blue]) = colour_at(picture, (x + right, y + down)) {
                let cell = Rect::new(
                    glass.x + (right + reach) as f32 * side,
                    glass.y + (down + DOWN) as f32 * side,
                    side,
                    side,
                );

                let colour = Rgb::new(red, green, blue);
                let is_at_a_corner =
                    down < -DOWN + CELLS_OF_A_CORNER && right.abs() > reach - CELLS_OF_A_CORNER;

                if is_at_a_corner {
                    let outer = on.clip_within(cell);

                    on.fill(rounded_above, colour, inner);
                    on.clip_to(outer);
                } else {
                    on.fill(cell, colour, 0.0);
                }
            }
        }
    }

    let middle = Rect::new(
        glass.x + (reach - sampled) as f32 * side,
        glass.y + (DOWN - sampled) as f32 * side,
        side * (2 * sampled + 1) as f32,
        side * (2 * sampled + 1) as f32,
    );
    let in_the_middle = ((middle.width - thin) / 2.0).floor();

    for line in [
        Rect::new(middle.x + in_the_middle, glass.y, thin, middle.y - glass.y),
        Rect::new(
            middle.x + in_the_middle,
            middle.bottom(),
            thin,
            glass.bottom() - middle.bottom(),
        ),
        Rect::new(glass.x, middle.y + in_the_middle, middle.x - glass.x, thin),
        Rect::new(
            middle.right(),
            middle.y + in_the_middle,
            glass.right() - middle.right(),
            thin,
        ),
    ] {
        on.faded(line, WHITE, 0.5, 0.0);
    }

    let edge = on.of(1.5).round().max(1.0);

    on.border(middle.inset(-edge), WHITE, 0.0, edge);

    let colour_row = Rect::new(
        glass.x + on.of(ASIDE),
        glass.bottom() + on.of(ABOVE_THE_LINES).round(),
        across - 2.0 * on.of(ASIDE),
        line,
    );
    let place_row = Rect {
        y: colour_row.bottom(),
        ..colour_row
    };
    let sample = on.of(SAMPLE).round();

    let at = Rect::new(
        colour_row.x.round(),
        (colour_row.y + (line - sample) / 2.0).round(),
        sample,
        sample,
    );
    let beside_the_sample = Rect {
        x: at.right() + on.of(BESIDE_THE_SAMPLE),
        width: colour_row.right() - at.right() - on.of(BESIDE_THE_SAMPLE),
        ..colour_row
    };

    on.fill(at, Rgb::new(red, green, blue), on.of(3.0));
    on.border(at, wear.line, on.of(3.0), thin);
    on.left(beside_the_sample, &written, Ink::of(wear.text, wear.bar));
    on.left(place_row, &below, Ink::of(wear.faint, wear.bar).small());
    on.entered();
}
