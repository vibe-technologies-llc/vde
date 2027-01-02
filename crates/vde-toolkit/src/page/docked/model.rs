use std::sync::Arc;

use vde_core::Edge;
use vde_widgets::{Letters, Measure, Rect, Ruler, Sample, Shape, Size, Tint, mixed};

use super::{length_of_all, round_of_a_bar, tall_of};
use crate::{dock::Model, page::Pen};

const SHARE: f32 = 0.8;
const ACROSS: f32 = 148.0;
const UPRIGHT: f32 = 420.0;

#[derive(Debug)]
struct Smaller {
    ruler: Arc<dyn Ruler>,
    share: f32,
}

impl Ruler for Smaller {
    fn width_of(&self, text: &str, size: Size, is_bold: bool) -> f32 {
        self.ruler.width_of(text, size, is_bold) * self.share
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(in crate::page) fn draw_a_model(&mut self, model: &Model<M>, rect: Rect) {
        const ROUND: f32 = 10.0;
        const PAST_THE_CORNERS: f32 = 5.0;
        const FLOATS_BY: f32 = 8.0;
        const OF_THE_LINE: f32 = 0.09;

        let wear = *self.on.wear;
        let Model {
            dock,
            behind,
            floats,
            shown_through,
        } = model;

        let shown = self.on.clip_within(rect);

        behind(rect, self.on);
        self.on.clip_to(shown);

        let (round, past) = (self.on.of(ROUND), self.on.of(PAST_THE_CORNERS));

        self.on
            .border(rect.inset(-past), self.behind, round + past, past);

        let whole = self.on.measure;
        let small = self
            .small
            .get_or_init(|| smaller(whole, share_that_fits(model, rect, whole)));

        let share = small.scale / whole.scale;
        let first = self.on.shapes.len();

        self.on.measure = small;

        let thick = small.of(dock.thick);
        let off = if *floats { small.of(FLOATS_BY) } else { 0.0 };

        let bar = bar_in(rect.inset(off), dock.edge, thick);
        let ground = Tint::solid(wear.ground).faded(1.0 - shown_through);

        if *floats {
            let radius = small.of(round_of_a_bar(dock.thick));

            self.on.shapes.push(Shape::Fill {
                rect: bar,
                tint: ground,
                radius,
            });
            self.on.border(bar, wear.line, radius, self.on.thin());
        } else {
            let outer = self.on.clip_within(bar);

            self.on.shapes.push(Shape::Fill {
                rect,
                tint: ground,
                radius: round,
            });
            self.on.clip_to(outer);
            self.on.fill(
                line_of(bar, dock.edge, self.on.thin()),
                mixed(wear.ground, wear.text, OF_THE_LINE),
                0.0,
            );
        }

        let behind = std::mem::replace(&mut self.behind, wear.ground);

        self.draw_a_dock(dock, bar);
        self.behind = behind;
        self.on.measure = whole;

        for shape in &mut self.on.shapes[first..] {
            if let Some(sample) = sampled(shape, small, share) {
                *shape = sample;
            }
        }
    }
}

pub fn tall_of_a_model<M>(model: &Model<M>, measure: &Measure) -> f32 {
    if matches!(model.dock.edge, Edge::Top | Edge::Bottom) {
        return measure.of(ACROSS);
    }

    let small = smaller(measure, SHARE);

    tall_of(&model.dock, &small).clamp(measure.of(ACROSS), measure.of(UPRIGHT))
}

fn share_that_fits<M>(model: &Model<M>, rect: Rect, measure: &Measure) -> f32 {
    const SMALLEST: f32 = 0.3;
    const AROUND_A_FLOATING_ONE: f32 = 16.0;

    let small = smaller(measure, SHARE);
    let is_upright = matches!(model.dock.edge, Edge::Left | Edge::Right);
    let around = if model.floats {
        small.of(AROUND_A_FLOATING_ONE)
    } else {
        0.0
    };

    let room = if is_upright { rect.height } else { rect.width } - around;
    let wanted = length_of_all(&model.dock, &small).max(1.0);

    (SHARE * room / wanted).clamp(SMALLEST, SHARE)
}

fn smaller(measure: &Measure, share: f32) -> Measure {
    let of = |letters: Letters| Letters {
        width: letters.width * share,
        height: (letters.height * share).round(),
        baseline: (letters.baseline * share).round(),
        capital: letters.capital * share,
    };

    Measure {
        scale: measure.scale * share,
        small: of(measure.small),
        plain: of(measure.plain),
        large: of(measure.large),
        fixed: of(measure.fixed),
        code: of(measure.code),
        ruler: measure
            .ruler
            .clone()
            .map(|ruler| Arc::new(Smaller { ruler, share }) as Arc<dyn Ruler>),
    }
}

fn sampled(shape: &Shape, small: &Measure, share: f32) -> Option<Shape> {
    const BOLD: u16 = 700;
    const REGULAR: u16 = 400;

    let Shape::Text {
        x,
        y,
        text,
        size,
        tint,
        behind,
        is_bold,
    } = shape
    else {
        return None;
    };
    let letters = small.letters(*size);
    let capital = letters.capital.round();
    let pixels = match size {
        Size::Small => 12.0,
        Size::Large => 20.0,
        _ => 13.0,
    };

    Some(Shape::Sample(Box::new(Sample {
        rect: Rect::new(
            *x,
            y + letters.baseline - capital,
            small.width_as(*size, *is_bold, text),
            capital,
        ),
        text: text.clone(),
        family: Arc::default(),
        pixels: pixels * share,
        weight: if *is_bold { BOLD } else { REGULAR },
        is_slanted: false,
        axes: Arc::default(),
        features: Arc::default(),
        file: None,
        tint: *tint,
        behind: *behind,
        centred: false,
    })))
}

const fn bar_in(rect: Rect, edge: Edge, thick: f32) -> Rect {
    match edge {
        Edge::Top => Rect {
            height: thick,
            ..rect
        },
        Edge::Bottom => Rect {
            y: rect.y + rect.height - thick,
            height: thick,
            ..rect
        },
        Edge::Left => Rect {
            width: thick,
            ..rect
        },
        Edge::Right => Rect {
            x: rect.x + rect.width - thick,
            width: thick,
            ..rect
        },
    }
}

const fn line_of(bar: Rect, edge: Edge, thin: f32) -> Rect {
    match edge {
        Edge::Top => Rect {
            y: bar.y + bar.height - thin,
            height: thin,
            ..bar
        },
        Edge::Bottom => Rect {
            height: thin,
            ..bar
        },
        Edge::Left => Rect {
            x: bar.x + bar.width - thin,
            width: thin,
            ..bar
        },
        Edge::Right => Rect { width: thin, ..bar },
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Edge, Rgb};
    use vde_widgets::{Measure, Rect, Shape, Size, Tint};

    use super::{bar_in, sampled, smaller};

    #[test]
    fn what_is_written_in_a_model_is_smaller_by_its_share_and_stands_on_the_same_line() {
        let whole = Measure::like(2.0, 16.0, 34.0);
        let small = smaller(&whole, 0.5);
        let ink = Rgb::new(255, 255, 255);
        let written = Shape::Text {
            x: 10.0,
            y: 20.0,
            text: "14:32".into(),
            size: Size::Plain,
            tint: Tint::solid(ink),
            behind: Rgb::new(0, 0, 0),
            is_bold: true,
        };

        let Some(Shape::Sample(sample)) = sampled(&written, &small, 0.5) else {
            panic!("no sample");
        };

        assert_eq!((small.scale, sample.pixels, sample.weight), (1.0, 6.5, 700));
        assert_eq!(sample.rect.bottom(), 20.0 + small.plain.baseline);
        assert_eq!(small.of(44.0), whole.of(44.0) * 0.5);
    }

    #[test]
    fn a_model_has_its_bar_at_the_edge_that_was_chosen() {
        let whole = Rect::new(10.0, 20.0, 300.0, 100.0);

        assert_eq!(
            bar_in(whole, Edge::Bottom, 30.0),
            Rect::new(10.0, 90.0, 300.0, 30.0)
        );
        assert_eq!(
            bar_in(whole, Edge::Right, 30.0),
            Rect::new(280.0, 20.0, 30.0, 100.0)
        );
    }
}
