use std::sync::Arc;

use vde_core::Edge;
use vde_widgets::{Letters, Measure, Rect, Ruler, Sample, Shape, Size, Tint, mixed, named};

use super::{length_of_all, round_of_a_bar, tall_of};
use crate::{
    dock::{LeafOfAModel, Model},
    launched::{Joined, Reaches, StandsAt},
    page::{Pen, who_of_an_area},
};

const SHARE: f32 = 0.8;
const LARGEST: f32 = 1.4;
const ACROSS: f32 = 148.0;
const UPRIGHT: f32 = 420.0;
const WITH_A_LEAF: f32 = 320.0;
const FLOATS_BY: f32 = 8.0;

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
        const OF_THE_LINE: f32 = 0.09;

        let wear = *self.on.wear;
        let Model {
            dock,
            behind,
            floats,
            shown_through,
            leaf,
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

        if let Some(leaf) = leaf {
            self.draw_the_leaf_of_a_model(leaf, model, rect, bar);
        }

        self.behind = behind;
        self.on.measure = whole;

        for shape in &mut self.on.shapes[first..] {
            if let Some(sample) = sampled(shape, small, share) {
                *shape = sample;
            }
        }
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    fn draw_the_leaf_of_a_model(
        &mut self,
        leaf: &LeafOfAModel<M>,
        model: &Model<M>,
        rect: Rect,
        bar: Rect,
    ) {
        const AWAY: f32 = 6.0;
        const RADIUS: f32 = 12.0;

        let wear = *self.on.wear;
        let edge = model.dock.edge;
        let is_upright = matches!(edge, Edge::Left | Edge::Right);

        let (away, gap) = if model.floats {
            (self.on.of(FLOATS_BY), self.on.of(AWAY))
        } else {
            (0.0, 0.0)
        };
        let free = free_beside(rect, bar, edge, gap);

        let free = if model.floats && !is_upright {
            Rect {
                x: free.x + away,
                width: free.width - 2.0 * away,
                ..free
            }
        } else if model.floats {
            Rect {
                y: free.y + away,
                height: free.height - 2.0 * away,
                ..free
            }
        } else {
            free
        };

        let (wide, tall) = (
            self.on.of(leaf.wide).min(free.width).round(),
            self.on.of(leaf.tall).min(free.height).round(),
        );
        let button = leaf.button.as_deref().and_then(|key| {
            let who = who_of_an_area(key);

            self.targets.iter().find(|target| target.who == who)
        });
        let middle = button.map_or((bar.x, bar.y), |target| {
            (
                target.rect.x + target.rect.width / 2.0,
                target.rect.y + target.rect.height / 2.0,
            )
        });
        let along = |from: f32, room: f32, length: f32, middle: f32| {
            let last = from + room - length;
            let wished = match leaf.stands {
                StandsAt::ItsButton => middle - length / 2.0,
                StandsAt::TheStart => from,
                StandsAt::TheMiddle => from + (room - length) / 2.0,
                StandsAt::TheEnd => last,
            };

            wished.clamp(from, last.max(from)).round()
        };

        let at = match edge {
            Edge::Bottom => (
                along(free.x, free.width, wide, middle.0),
                free.bottom() - tall,
            ),
            Edge::Top => (along(free.x, free.width, wide, middle.0), free.y),
            Edge::Left => (free.x, along(free.y, free.height, tall, middle.1)),
            Edge::Right => (
                free.right() - wide,
                along(free.y, free.height, tall, middle.1),
            ),
        };
        let card = Rect::new(at.0, at.1.round(), wide, tall);
        let radius = self.on.of(RADIUS);
        let joined = (!model.floats).then(|| joined_in(card, rect, edge));

        let clip = self.on.clip_within(rect);

        match joined {
            Some(joined) => {
                crate::face::lay_a_joined_card(card, joined, (wear.bar, radius), self.on)
            }

            None => self.on.card(card, wear.bar, radius),
        }

        if joined.is_some() {
            self.on.entered();
            self.on.entered();
        }

        let view = std::mem::replace(&mut self.view, card);
        let outer = std::mem::replace(&mut self.joined, joined);
        let behind = std::mem::replace(&mut self.behind, wear.bar);

        self.model = Some(rect);
        self.draw(&leaf.view, card, named("leaf of a model"));
        self.model = None;
        self.joined = outer;
        self.behind = behind;
        self.view = view;
        self.on.clip_to(clip);
    }
}

fn joined_in(card: Rect, screen: Rect, edge: Edge) -> Joined {
    const NEAR: f32 = 1.0;

    let only = Joined::to(edge);
    let is_upright = matches!(edge, Edge::Left | Edge::Right);

    Joined {
        reaches: Reaches {
            left: only.reaches.left || !is_upright && card.x <= screen.x + NEAR,
            right: only.reaches.right || !is_upright && card.right() >= screen.right() - NEAR,
            top: only.reaches.top || is_upright && card.y <= screen.y + NEAR,
            bottom: only.reaches.bottom || is_upright && card.bottom() >= screen.bottom() - NEAR,
        },
        ..only
    }
}

fn free_beside(rect: Rect, bar: Rect, edge: Edge, gap: f32) -> Rect {
    match edge {
        Edge::Bottom => Rect {
            height: bar.y - gap - rect.y,
            ..rect
        },
        Edge::Top => Rect {
            y: bar.bottom() + gap,
            height: rect.bottom() - bar.bottom() - gap,
            ..rect
        },
        Edge::Left => Rect {
            x: bar.right() + gap,
            width: rect.right() - bar.right() - gap,
            ..rect
        },
        Edge::Right => Rect {
            width: bar.x - gap - rect.x,
            ..rect
        },
    }
}

pub fn tall_of_a_model<M>(model: &Model<M>, measure: &Measure) -> f32 {
    let least = if model.leaf.is_some() {
        WITH_A_LEAF
    } else {
        ACROSS
    };

    if matches!(model.dock.edge, Edge::Top | Edge::Bottom) {
        return measure.of(least);
    }

    let small = smaller(measure, SHARE);

    tall_of(&model.dock, &small).clamp(measure.of(least), measure.of(UPRIGHT))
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

    let most = if model.leaf.is_some() || is_upright {
        SHARE
    } else {
        LARGEST
    };
    let of_the_bar = (SHARE * room / wanted).clamp(SMALLEST, most);

    model.leaf.as_ref().map_or(of_the_bar, |leaf| {
        share_of_a_leaf(leaf, model, rect, measure).clamp(SMALLEST, of_the_bar)
    })
}

fn share_of_a_leaf<M>(
    leaf: &LeafOfAModel<M>,
    model: &Model<M>,
    rect: Rect,
    measure: &Measure,
) -> f32 {
    const ABOVE_IT: f32 = 20.0;
    const OF_THE_WIDTH: f32 = 0.92;

    let is_upright = matches!(model.dock.edge, Edge::Left | Edge::Right);
    let off = if model.floats { 2.0 * FLOATS_BY } else { 0.0 };
    let beside = model.dock.thick + off;

    let (across, down) = if is_upright {
        (beside, off)
    } else {
        (off, beside)
    };

    let of_the_height =
        (rect.height - measure.of(ABOVE_IT)) / measure.of(leaf.tall + down).max(1.0);
    let of_the_width = rect.width * OF_THE_WIDTH / measure.of(leaf.wide + across).max(1.0);

    of_the_height.min(of_the_width)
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
