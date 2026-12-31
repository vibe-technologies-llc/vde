use vde_widgets::{Rect, named};

use super::{Deed, Pen, tall, tools::wide_of_a_bar_within, wide};
use crate::element::{Afloat, Element};

const AROUND: f32 = 6.0;
const RADIUS: f32 = 11.0;

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn draw_what_is_afloat(
        &mut self,
        afloat: &Afloat<M>,
        over: Rect,
        island: Option<Rect>,
        who: u64,
    ) {
        let is_its_own_card = match afloat.inner.bare() {
            Element::Bar(_) | Element::Zoom(_) | Element::Floating(..) => true,
            Element::AtMost(_, inner) => matches!(inner.bare(), Element::Editor(_)),
            _ => false,
        };
        let around = if is_its_own_card {
            0.0
        } else {
            self.on.of(AROUND)
        };
        let widest = (over.width - 2.0 * around).max(1.0);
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
            x.clamp(over.x, (over.right() - size.0).max(over.x)).round(),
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
