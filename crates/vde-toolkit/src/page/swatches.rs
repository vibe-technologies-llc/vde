use vde_core::Rgb;
use vde_widgets::{Glider, Measure, Rect, mixed, named, options_in};

use super::{CONTROL, Deed, Pen, RADIUS};
use crate::{element::Swatch, heard::Label};

const CELL: f32 = 32.0;
const PARTING: f32 = 13.0;
const LEAST_CELL: f32 = 24.0;
const CIRCLE: f32 = 20.0;

#[derive(Debug, PartialEq)]
struct Places {
    cells: Vec<Rect>,
    parting: Option<Rect>,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_colours(
        &mut self,
        options: &[(Rgb, M)],
        chosen: Option<usize>,
        more: &[Swatch<M>],
        rect: Rect,
        who: u64,
    ) {
        let places = places_of((options.len(), more.len()), rect, self.on.measure);
        let (colours, others) = places.cells.split_at(options.len());

        if let Some(parting) = places.parting {
            let (thin, line) = (self.on.thin(), self.on.wear.line);
            let tall = self.on.of(CIRCLE);

            self.on.fill(parting.centered(thin, tall), line, 0.0);
        }

        for (place, ((colour, _), part)) in options.iter().zip(colours).enumerate() {
            let is_chosen = Some(place) == chosen;
            let circle = self.draw_the_ground_of_a_swatch(*part, is_chosen, (who, place));
            let side = circle.width;
            let (rim, thin) = (mixed(*colour, self.on.wear.text, 0.25), self.on.thin());

            self.on.fill(circle, *colour, side / 2.0);
            self.on.border(circle, rim, side / 2.0, thin);
        }

        let around = around_all(colours);

        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            let radius = self.on.of(RADIUS);

            self.on.ring(Glider::Ring, around, radius);
        }

        self.target(
            who,
            around,
            Deed::Choose {
                means: options.iter().map(|(_, means)| means.clone()).collect(),
                chosen,
                parts: colours.to_vec(),
            },
            None,
        );

        for (place, (swatch, part)) in more.iter().zip(others).enumerate() {
            self.draw_a_swatch(swatch, *part, named((who, "swatch", place)));
        }
    }

    fn draw_the_ground_of_a_swatch(
        &mut self,
        part: Rect,
        is_chosen: bool,
        who: (u64, usize),
    ) -> Rect {
        const RING: f32 = 3.0;
        const POINTED: f32 = 0.18;

        let wear = *self.on.wear;
        let thick = self.on.of(2.0);
        let side = self.on.of(CIRCLE).min(part.width).min(part.height);

        let circle = Rect::new(
            (part.x + (part.width - side) / 2.0).round(),
            (part.y + (part.height - side) / 2.0).round(),
            side,
            side,
        );
        let around = circle.inset((-self.on.of(RING) - thick).max((side - part.width) / 2.0));
        let touch = self.touch_of_a_part(who.0, part);
        let over = mixed(self.behind, wear.text, POINTED);

        self.light_a_part(who, around, (self.behind, over), around.width / 2.0, touch);

        if is_chosen {
            self.on
                .border(around, wear.accent, around.width / 2.0, thick);
        }

        circle
    }

    fn draw_a_swatch(&mut self, swatch: &Swatch<M>, part: Rect, who: u64) {
        const SIGN: f32 = 12.0;

        let is_open = swatch.raises.is_some() && self.look.raised == swatch.raises;
        let circle = self.draw_the_ground_of_a_swatch(part, swatch.is_chosen || is_open, (who, 0));

        self.on.picture(circle, &swatch.picture);

        if let Some(icon) = swatch.sign {
            let white = Rgb::new(0xff, 0xff, 0xff);

            self.on.icon_within(circle, SIGN, icon, white, self.behind);
        }

        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            let radius = part.width / 2.0;

            self.on.ring(Glider::Ring, circle, radius);
        }

        let deed = match (swatch.raises, &swatch.means) {
            (Some(leaf), _) => Deed::Raise(leaf),
            (None, Some(means)) => Deed::Say(means.clone()),
            (None, None) => Deed::Nothing,
        };

        self.call(who, || {
            Label::of(vde_aloud::Role::RadioButton, swatch.name.as_str()).turned(swatch.is_chosen)
        });
        self.target(who, part, deed, None);
        self.tell_of_the_last(&swatch.name);
    }

    fn tell_of_the_last(&mut self, told: &str) {
        if let Some(target) = self.targets.last_mut() {
            target.told = Some(told.to_owned());
        }
    }
}

pub fn size_of_swatches((options, more): (usize, usize), measure: &Measure) -> (f32, f32) {
    let parting = if more == 0 { 0.0 } else { PARTING };
    let wide = measure.of(CELL) * (options + more) as f32 + measure.of(parting);

    (wide, measure.of(CONTROL).max(measure.plain.height))
}

pub fn size_of_swatches_below(
    (options, more): (usize, usize),
    width: f32,
    measure: &Measure,
) -> (f32, f32) {
    let (wide, tall) = size_of_swatches((options, more), measure);
    let all = (options + more).max(1);

    if wide <= width {
        return (wide, tall);
    }

    let cell = (width / all as f32).floor().min(measure.of(CELL));

    if cell >= measure.of(LEAST_CELL) {
        return (cell * all as f32, tall);
    }

    let columns = all.div_ceil(2);

    (
        measure.of(CELL).min((width / columns as f32).floor()) * columns as f32,
        2.0 * measure.of(CELL),
    )
}

fn around_all(cells: &[Rect]) -> Rect {
    let Some(first) = cells.first() else {
        return Rect::default();
    };

    let (right, bottom) = cells
        .iter()
        .fold((first.right(), first.bottom()), |(right, bottom), cell| {
            (right.max(cell.right()), bottom.max(cell.bottom()))
        });

    Rect::new(first.x, first.y, right - first.x, bottom - first.y)
}

fn places_of((options, more): (usize, usize), rect: Rect, measure: &Measure) -> Places {
    let all = (options + more).max(1);

    if rect.height >= 2.0 * measure.of(CELL) {
        let columns = all.div_ceil(2);
        let (wide, tall) = (rect.width / columns as f32, rect.height / 2.0);

        let cells = (0..all)
            .map(|place| {
                Rect::new(
                    rect.x + wide * (place % columns) as f32,
                    rect.y + tall * (place / columns) as f32,
                    wide,
                    tall,
                )
            })
            .collect();

        return Places {
            cells,
            parting: None,
        };
    }

    let (wide, _) = size_of_swatches((options, more), measure);

    if more == 0 || rect.width < wide {
        return Places {
            cells: options_in(all, rect),
            parting: None,
        };
    }

    let cell = measure.of(CELL);
    let parting = Rect {
        x: rect.x + cell * options as f32,
        width: measure.of(PARTING),
        ..rect
    };

    let cells = (0..all)
        .map(|place| {
            let apart = if place < options { 0.0 } else { parting.width };

            Rect {
                x: rect.x + cell * place as f32 + apart,
                width: cell,
                ..rect
            }
        })
        .collect();

    Places {
        cells,
        parting: Some(parting),
    }
}

#[cfg(test)]
mod tests {
    use vde_widgets::{Measure, Rect};

    use super::{places_of, size_of_swatches, size_of_swatches_below};

    fn measure() -> Measure {
        Measure::like(1.0, 8.0, 17.0)
    }

    #[test]
    fn the_dots_after_the_colours_stand_apart_from_them_by_a_line() {
        let measure = measure();
        let (wide, tall) = size_of_swatches((9, 2), &measure);

        let places = places_of((9, 2), Rect::new(100.0, 0.0, wide, tall), &measure);
        let parting = places.parting.unwrap();

        assert_eq!(wide, 11.0 * 32.0 + 13.0);
        assert_eq!(places.cells.len(), 11);
        assert_eq!(places.cells[8].right(), parting.x);
        assert_eq!(places.cells[9].x, parting.right());
        assert_eq!(places.cells[10].right(), 100.0 + wide);
    }

    #[test]
    fn a_narrow_row_draws_the_dots_closer_and_a_very_narrow_one_in_two_lines() {
        let measure = measure();
        let row = |width: f32| {
            let (wide, tall) = size_of_swatches_below((9, 2), width, &measure);

            let places = places_of((9, 2), Rect::new(0.0, 0.0, wide, tall), &measure);

            assert!(wide <= width);
            places
        };

        let roomy = row(600.0);
        let closer = row(306.0);
        let folded = row(240.0);

        assert!(roomy.parting.is_some());
        assert_eq!(closer.parting, None);
        assert_eq!(closer.cells[0].width, 27.0);
        assert!(closer.cells.iter().all(|cell| cell.y == 0.0));
        assert_eq!(folded.cells.iter().filter(|cell| cell.y == 0.0).count(), 6);
        assert_eq!(folded.cells.iter().filter(|cell| cell.y == 32.0).count(), 5);
    }
}
