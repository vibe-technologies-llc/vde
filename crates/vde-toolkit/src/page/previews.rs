use vde_core::Rgb;
use vde_widgets::{Icon, Ink, Measure, Rect, mixed, named};

use super::{Deed, Pen};
use crate::previews::{
    AROUND, AROUND_ROWS, BETWEEN, BETWEEN_ROWS, HEAD, INSIDE, Preview, Previews, ROW, Spread,
    card_around,
};

const CORNER: f32 = 9.0;
const CORNER_OF_A_ROW: f32 = 7.0;
const HOVER: f32 = 0.07;
const PRESS: f32 = 0.13;
const IN_FRONT: f32 = 0.2;
const BEFORE_THE_NAME: f32 = 8.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_previews(&mut self, previews: &Previews<M>, rect: Rect) {
        match previews.spread() {
            Spread::Cards { share } => self.draw_the_cards_of_windows(previews, rect, share),
            Spread::Rows => self.draw_the_rows_of_windows(previews, rect),
        }
    }

    fn draw_the_cards_of_windows(&mut self, previews: &Previews<M>, rect: Rect, share: f32) {
        let around = self.on.of(AROUND);
        let mut at = (rect.x + around, rect.y + around);

        for (window, picture) in previews.windows.iter().zip(previews.pictures(share)) {
            let (wide, tall) = card_around(picture);

            let card = Rect::new(
                at.0.round(),
                at.1.round(),
                self.on.of(wide).round(),
                self.on.of(tall).round(),
            );

            self.draw_the_card_of_a_window(window, card);

            if previews.is_upright {
                at.1 += self.on.of(tall + BETWEEN);
            } else {
                at.0 += self.on.of(wide + BETWEEN);
            }
        }
    }

    fn draw_the_card_of_a_window(&mut self, window: &Preview<M>, card: Rect) {
        let wear = *self.on.wear;
        let within = card.inset(self.on.of(INSIDE));
        let head = Rect {
            height: self.on.of(HEAD),
            ..within
        };
        let below = self.on.of(HEAD + INSIDE);

        let slot = Rect {
            y: within.y + below,
            height: within.height - below,
            ..within
        };
        let radius = self.on.of(CORNER);

        let behind = self.draw_under_a_window(window, card, wear.raised, radius);

        self.draw_the_head_of_a_window(window, head, behind);

        if self.look.shows_live_windows {
            self.miniatures.push((window.window.clone(), slot));
        } else {
            self.draw_in_place_of_a_window(window, slot, behind);
        }

        self.ring_in(who_of_a_preview(&window.window), card, radius);
    }

    fn draw_the_rows_of_windows(&mut self, previews: &Previews<M>, rect: Rect) {
        let (tall, gap, around) = (
            self.on.of(ROW),
            self.on.of(BETWEEN_ROWS),
            self.on.of(AROUND_ROWS),
        );
        let ground = self.on.wear.ground;
        let outer = self.on.clip_within(Rect {
            y: self.view.y + around,
            height: (self.view.height - 2.0 * around).max(0.0),
            ..self.view
        });

        for (at, window) in previews.windows.iter().enumerate() {
            let row = Rect::new(
                rect.x + around,
                (rect.y + around + at as f32 * (tall + gap)).round(),
                rect.width - 2.0 * around,
                tall.round(),
            );
            let radius = self.on.of(CORNER_OF_A_ROW);

            let behind = self.draw_under_a_window(window, row, ground, radius);

            self.draw_the_head_of_a_window(
                window,
                row.inset(self.on.of((ROW - HEAD) / 2.0)),
                behind,
            );
            self.ring_in(who_of_a_preview(&window.window), row, radius);
        }

        self.on.clip_to(outer);
    }

    fn draw_under_a_window(
        &mut self,
        window: &Preview<M>,
        rect: Rect,
        usual: Rgb,
        radius: f32,
    ) -> Rgb {
        let wear = *self.on.wear;
        let who = who_of_a_preview(&window.window);
        let rest = if window.is_in_front {
            mixed(usual, wear.accent, IN_FRONT)
        } else {
            usual
        };

        let over = mixed(rest, wear.text, HOVER);

        self.on.fill(rect, rest, radius);

        let behind = self.light(who, rect, (rest, over), radius, true);

        self.target(
            who,
            rect,
            Deed::Preview {
                brought: window.brought.clone(),
                closed: window.closed.clone(),
            },
            window.menu.clone(),
        );
        self.told(&window.title);

        behind
    }

    fn draw_the_head_of_a_window(&mut self, window: &Preview<M>, head: Rect, behind: Rgb) {
        const SIDE_OF_AN_ICON: f32 = 16.0;
        const SIDE_OF_A_CROSS: f32 = 14.0;
        const AROUND_A_CROSS: f32 = 4.0;

        let wear = *self.on.wear;
        let who = named(("closes", &window.window));
        let icon = Rect {
            width: self.on.of(SIDE_OF_AN_ICON),
            ..head
        };
        let sign = Rect {
            x: head.right() - self.on.of(SIDE_OF_A_CROSS),
            y: head.y + self.on.of((HEAD - SIDE_OF_A_CROSS) / 2.0),
            width: self.on.of(SIDE_OF_A_CROSS),
            height: self.on.of(SIDE_OF_A_CROSS),
        };
        let cross = sign.inset(-self.on.of(AROUND_A_CROSS));

        if let Some(picture) = &window.picture {
            self.on
                .picture_amid(icon, self.on.of(SIDE_OF_AN_ICON), picture);
        } else {
            self.on
                .icon_within(icon, SIDE_OF_AN_ICON, Icon::Window, wear.faint, behind);
        }

        let name_from = icon.right() + self.on.of(BEFORE_THE_NAME);
        let name = Rect {
            x: name_from,
            width: (cross.x - name_from).max(0.0),
            ..head
        };
        let tone = match (window.is_in_front, window.is_put_away) {
            (true, _) => wear.accent_ink,
            (false, true) => wear.faint,
            (false, false) => wear.text,
        };

        self.on.left(name, &window.title, Ink::of(tone, behind));

        let is_pointed = self.is_pointed(cross);
        let over = mixed(behind, wear.text, PRESS);
        let radius = self.on.of(CORNER_OF_A_ROW);

        let ground = self.light(who, cross, (behind, over), radius, true);

        let ink = if is_pointed { wear.text } else { wear.faint };

        self.on
            .icon_within(cross, SIDE_OF_A_CROSS, Icon::Close, ink, ground);
        self.target(who, cross, Deed::Say(window.closed.clone()), None);
        self.told(vde_words::common::close());

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }
    }

    fn draw_in_place_of_a_window(&mut self, window: &Preview<M>, slot: Rect, behind: Rgb) {
        const SIDE: f32 = 32.0;
        const TINT: f32 = 0.05;

        let wear = *self.on.wear;
        let ground = mixed(behind, wear.text, TINT);

        self.on.fill(slot, ground, self.on.of(CORNER_OF_A_ROW));

        if let Some(picture) = &window.picture {
            self.on.picture_amid(slot, self.on.of(SIDE), picture);
        } else {
            self.on
                .icon_within(slot, SIDE, Icon::Window, wear.faint, ground);
        }
    }
}

pub fn who_of_a_preview(window: &str) -> u64 {
    named(("preview", window))
}

pub(super) fn wide_of<M>(previews: &Previews<M>, measure: &Measure) -> f32 {
    measure.of(previews.size().0)
}

pub(super) fn tall_of<M>(previews: &Previews<M>, measure: &Measure) -> f32 {
    measure.of(previews.size().1)
}
