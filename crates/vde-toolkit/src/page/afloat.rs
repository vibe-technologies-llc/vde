use vde_core::Rgb;
use vde_widgets::{Coming, Entrance, Measure, Rect, Wear, named};

use super::{Deed, Pen, tall, tools::wide_of_a_bar_within, wide};
use crate::{
    element::{Afloat, Element, Ground, Slab, SlabGround},
    in_a_card::PLAINLY,
};

const AROUND: f32 = 6.0;
const RADIUS: f32 = 11.0;
const BESIDE_A_ROW: f32 = 4.0;
const BESIDE_A_CARD: f32 = 8.0;

pub(super) struct Dropped<M> {
    whole: Rect,
    from: f32,
    ground: Rgb,
    inner: Element<M>,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_what_is_afloat(
        &mut self,
        afloat: &Afloat<M>,
        over: Rect,
        island: Option<Rect>,
        who: u64,
    ) {
        let is_its_own_card = match afloat.inner.bare() {
            Element::Bar(_) | Element::Zoom(_) | Element::Floating(..) | Element::Slab(_) => true,
            Element::AtMost(_, inner) => matches!(inner.bare(), Element::Editor(_)),

            Element::Area(area) => {
                matches!(area.ground, Ground::Button | Ground::Band) || area.key == PLAINLY
            }

            _ => false,
        };
        let around = if is_its_own_card {
            0.0
        } else {
            self.on.of(AROUND)
        };
        let beside = if matches!(afloat.inner.bare(), Element::Floating(..)) {
            self.on.of(BESIDE_A_CARD)
        } else {
            0.0
        };

        let widest = (over.width - 2.0 * (around + beside)).max(1.0);
        let wanted = match afloat.inner.bare() {
            Element::Bar(all) => wide_of_a_bar_within(all, widest, self.on.measure),
            Element::AtMost(most, inner) => wide(inner, self.on.measure).min(self.on.of(*most)),
            _ => wide(&afloat.inner, self.on.measure),
        };

        let within = wanted.min(widest).ceil();
        let high = tall(&afloat.inner, within, self.on.measure).ceil();

        let size = (within + 2.0 * around, high + 2.0 * around);

        let (x, y) = (afloat.place)(over, size, self.on.measure);

        let card = Rect::new(
            x.clamp(
                over.x + beside,
                (over.right() - beside - size.0).max(over.x + beside),
            )
            .round(),
            y.clamp(over.y, (over.bottom() - size.1).max(over.y))
                .round(),
            size.0,
            size.1,
        );

        if matches!(afloat.inner.bare(), Element::Floating(..)) {
            self.covers_the_editor(over, card);
        }

        let card = match island {
            Some(island) if vde_words::spoken().is_leftward() => Rect {
                x: island.x + island.right() - card.right(),
                ..card
            },
            _ => card,
        };

        self.on.mainland(card);
        self.afloat.push(card);

        if is_its_own_card {
            self.draw(&afloat.inner, card, who);
            return;
        }

        let ground = self.on.wear.ground;
        let radius = self.on.of(RADIUS);
        let behind = std::mem::replace(&mut self.behind, ground);

        self.on.card(card, ground, radius);
        self.target(named((who, "ground")), card, Deed::Nothing, None);
        self.draw(&afloat.inner, card.inset(around), who);
        self.behind = behind;
    }

    pub(super) fn draw_a_slab(&mut self, slab: &Slab<M>, rect: Rect, who: u64) {
        let ground = ground_of_a_slab(slab.ground, self.on.wear);
        let radius = self.on.of(slab.corner);
        let (before, above) = (
            self.on.of(slab.around.before),
            self.on.of(slab.around.above),
        );

        let within = Rect::new(
            (rect.x + before).round(),
            (rect.y + above).round(),
            (rect.width - before - self.on.of(slab.around.after)).max(1.0),
            (rect.height - above - self.on.of(slab.around.below)).max(1.0),
        );
        let behind = std::mem::replace(&mut self.behind, ground);

        self.on.card(rect, ground, radius);
        self.target(named((who, "ground")), rect, Deed::Nothing, None);
        self.draw(&slab.inner, within, named((who, "within")));
        self.behind = behind;
    }

    pub(super) fn draw_a_field_that_drops(
        &mut self,
        inner: &Element<M>,
        below: &Element<M>,
        rect: Rect,
        who: u64,
    ) {
        let (beside, around) = (self.on.of(BESIDE_A_ROW), self.on.of(AROUND));
        let room = (self.view.bottom() - rect.bottom() - around).max(1.0);
        let wanted = tall(below, rect.width - 2.0 * beside, self.on.measure) + 2.0 * beside;

        let whole = Rect {
            height: rect.height + wanted.min(room),
            ..rect
        };

        self.dropped = Some(Dropped {
            whole,
            from: rect.bottom(),
            ground: self.ground_of_a_field(),
            inner: below.clone(),
        });
        self.is_one_with = Some(whole);
        self.draw(inner, rect, who);
        self.is_one_with = None;
    }

    pub(super) fn draw_what_is_dropped(&mut self) {
        const SHADE: f32 = 30.0;

        let Some(Dropped {
            whole,
            from,
            ground,
            inner,
        }) = self.dropped.take()
        else {
            return;
        };
        let (beside, shade, thin) = (self.on.of(BESIDE_A_ROW), self.on.of(SHADE), self.on.thin());
        let (radius, accent, line) = (
            self.on.of(super::RADIUS),
            self.on.wear.accent_ink,
            self.on.wear.line,
        );

        let below = Rect {
            y: from,
            height: whole.bottom() - from,
            ..whole
        };
        let behind = std::mem::replace(&mut self.behind, ground);
        let who = named("what is dropped");

        self.on.come(Coming::from(Entrance::Of(who), (0.0, 0.0)));
        self.on.mainland(below);

        let outer = self.on.clip_within(Rect {
            x: below.x - shade,
            width: below.width + 2.0 * shade,
            height: below.height + shade,
            ..below
        });

        self.on.card(whole, ground, radius);
        self.on.border(whole, accent, radius, thin);
        self.on.fill(
            Rect {
                x: below.x + thin,
                width: below.width - 2.0 * thin,
                height: thin,
                ..below
            },
            line,
            0.0,
        );
        self.on.clip_to(outer);
        self.target(named((who, "ground")), below, Deed::Nothing, None);
        self.draw(&inner, below.inset(beside), who);
        self.on.entered();
        self.behind = behind;
    }

    fn covers_the_editor(&mut self, over: Rect, card: Rect) {
        let written = self
            .targets
            .iter_mut()
            .rev()
            .filter(|target| target.rect == over)
            .find_map(|target| match &mut target.deed {
                Deed::Edit { board, .. } => Some(board),
                _ => None,
            });

        if let Some(board) = written {
            board.covered = Some(card);
        }
    }
}

const fn ground_of_a_slab(ground: SlabGround, wear: &Wear) -> Rgb {
    match ground {
        SlabGround::Bar => wear.bar,
        SlabGround::Page => wear.ground,
        SlabGround::Raised => wear.raised,
    }
}

pub(super) fn wide_of_a_slab<M>(slab: &Slab<M>, measure: &Measure) -> f32 {
    let inner = wide(&slab.inner, measure);

    if inner < f32::MAX {
        inner + measure.of(slab.around.before + slab.around.after)
    } else {
        inner
    }
}

pub(super) fn tall_of_a_slab<M>(slab: &Slab<M>, width: f32, measure: &Measure) -> f32 {
    let within = (width - measure.of(slab.around.before + slab.around.after)).max(1.0);

    tall(&slab.inner, within, measure) + measure.of(slab.around.above + slab.around.below)
}
