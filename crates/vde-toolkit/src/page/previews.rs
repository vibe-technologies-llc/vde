use vde_core::Rgb;
use vde_widgets::{Icon, Ink, Measure, Rect, mixed, named};

use super::{Deed, Pen};
use crate::previews::{
    AROUND_ROWS, Arranged, FOOT, HEAD, INSIDE, LIST, Preview, Previews, ROW, Spread,
};

const CORNER: f32 = 9.0;
const CORNER_OF_A_ROW: f32 = 7.0;
const CORNER_OF_A_CROSS: f32 = 5.0;
const CORNER_OF_THE_LARGE: f32 = 5.0;
const CORNER_OF_THE_LEAF: f32 = 11.0;
const HOVER: f32 = 0.07;
const PRESS: f32 = 0.13;
const IN_FRONT: f32 = 0.2;
const BEFORE_THE_NAME: f32 = 8.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_previews(&mut self, arranged: &Arranged<M>, rect: Rect) {
        match &arranged.shown.spread {
            Spread::Cards(cards) => self.draw_the_cards_of_windows(arranged, cards, rect),
            Spread::List => self.draw_the_list_of_windows(&arranged.previews, rect),
        }
    }

    fn draw_the_cards_of_windows(&mut self, arranged: &Arranged<M>, cards: &[Rect], rect: Rect) {
        let Previews {
            windows, another, ..
        } = &arranged.previews;
        let outer = arranged
            .is_on_its_way()
            .then(|| self.on.clip_within(self.view));

        for (window, card) in windows.iter().zip(cards) {
            let card = Rect::new(
                (rect.x + self.on.of(card.x)).round(),
                (rect.y + self.on.of(card.y)).round(),
                self.on.of(card.width).round(),
                self.on.of(card.height).round(),
            );

            self.draw_the_card_of_a_window(window, card);
        }

        if let Some((name, means)) = another
            && let Some(foot) = arranged.shown.foot
        {
            let at = Rect {
                y: (rect.y + self.on.of(foot)).round(),
                height: self.on.of(FOOT),
                ..self.view
            };

            self.draw_what_opens_another(name, means, at, self.behind);
        }

        if let Some(outer) = outer {
            self.on.clip_to(outer);
        }
    }

    fn draw_the_list_of_windows(&mut self, previews: &Previews<M>, rect: Rect) {
        const TINTED: f32 = 0.035;

        let wear = *self.on.wear;
        let list = Rect {
            width: self.on.of(LIST).round(),
            ..self.view
        };
        let large = Rect {
            x: list.right(),
            width: (self.view.right() - list.right()).max(0.0),
            ..self.view
        };
        let foot = self.on.of(previews.foot());
        let ground = mixed(self.behind, wear.text, TINTED);
        let thin = self.on.thin();

        self.on.fill(list, ground, self.on.of(CORNER_OF_THE_LEAF));
        self.on.fill(
            Rect {
                x: list.right() - self.on.of(CORNER_OF_THE_LEAF),
                width: self.on.of(CORNER_OF_THE_LEAF),
                ..list
            },
            ground,
            0.0,
        );
        self.on.fill(
            Rect {
                width: thin,
                ..large
            },
            wear.line,
            0.0,
        );

        let outer = self.on.clip_within(Rect {
            height: (list.height - foot).max(0.0),
            ..list
        });

        self.draw_the_rows_of_windows(previews, rect, list, ground);
        self.on.clip_to(outer);

        if let Some((name, means)) = &previews.another {
            let at = Rect {
                y: list.bottom() - foot,
                height: foot,
                ..list
            };

            self.draw_what_opens_another(name, means, at, ground);
        }

        let shown = self
            .look
            .previewed
            .and_then(|who| {
                previews
                    .windows
                    .iter()
                    .find(|window| who_of_a_preview(&window.window) == who)
            })
            .or_else(|| previews.windows.iter().find(|window| window.is_in_front))
            .or(previews.windows.first());

        if let Some(shown) = shown {
            self.draw_the_large_one(previews, shown, large);
        }
    }

    fn draw_the_large_one(&mut self, previews: &Previews<M>, window: &Preview<M>, large: Rect) {
        let (wide, tall) = window.within(previews.room_for_the_large());

        let slot = large.centered(self.on.of(wide), self.on.of(tall));
        let (radius, line) = (self.on.of(CORNER_OF_THE_LARGE), self.on.wear.line);
        let thin = self.on.thin();
        let behind = self.behind;

        if self.look.shows_live_windows && !window.is_put_away {
            self.miniatures.push((window.window.clone(), slot));
        } else {
            self.draw_in_place_of_a_window(window, slot, behind);
        }

        self.on.border(slot.inset(-thin), line, radius + thin, thin);
        self.target(
            named(("the large one", &window.window)),
            slot,
            Deed::Say(window.brought.clone()),
            window.menu.clone(),
        );
        self.told(&window.title);

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }
    }

    fn draw_what_opens_another(&mut self, name: &str, means: &M, foot: Rect, ground: Rgb) {
        const SIGN: f32 = 16.0;
        const BESIDE: f32 = 9.0;
        const AFTER: f32 = 11.0;

        let wear = *self.on.wear;
        let who = named("another window");
        let (around, thin) = (self.on.of(AROUND_ROWS), self.on.thin());
        let row = Rect::new(
            foot.x + around,
            foot.bottom() - around - self.on.of(ROW),
            foot.width - 2.0 * around,
            self.on.of(ROW),
        );

        self.on.fill(
            Rect {
                height: thin,
                ..foot
            },
            wear.raised,
            0.0,
        );

        let over = mixed(ground, wear.text, HOVER);
        let behind = self.light(who, row, (ground, over), self.on.of(CORNER_OF_A_ROW), true);
        let sign = Rect {
            x: row.x + self.on.of(BESIDE),
            width: self.on.of(SIGN),
            ..row
        };
        let left = sign.right() + self.on.of(AFTER);

        self.on
            .icon_within(sign, SIGN, Icon::Plus, wear.faint, behind);
        self.on.left(
            Rect {
                x: left,
                width: (row.right() - left).max(0.0),
                ..row
            },
            name,
            Ink::of(wear.faint, behind),
        );
        self.target(who, row, Deed::Say(means.clone()), None);
        self.told(name);

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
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

        if self.look.shows_live_windows && self.is_wholly_seen(slot) {
            self.miniatures.push((window.window.clone(), slot));
        } else {
            self.draw_in_place_of_a_window(window, slot, behind);
        }

        self.ring_in(who_of_a_preview(&window.window), card, radius);
    }

    fn is_wholly_seen(&self, slot: Rect) -> bool {
        const NEARLY: f32 = 0.5;

        let view = self.view.inset(-NEARLY);

        view.x <= slot.x
            && view.y <= slot.y
            && slot.right() <= view.right()
            && slot.bottom() <= view.bottom()
    }

    fn draw_the_rows_of_windows(
        &mut self,
        previews: &Previews<M>,
        rect: Rect,
        list: Rect,
        ground: Rgb,
    ) {
        const BESIDE: f32 = 9.0;
        const CROSS: f32 = 22.0;
        const SIGN: f32 = 12.0;
        const BEFORE_A_CROSS: f32 = 6.0;
        const BESIDE_A_CROSS: f32 = 5.0;

        let wear = *self.on.wear;
        let (tall, around) = (self.on.of(ROW), self.on.of(AROUND_ROWS));
        let radius = self.on.of(CORNER_OF_A_ROW);

        for (at, window) in previews.windows.iter().enumerate() {
            let row = Rect::new(
                list.x + around,
                (rect.y + around + at as f32 * tall).round(),
                list.width - 2.0 * around,
                tall.round(),
            );

            if row.bottom() < list.y || row.y > list.bottom() {
                self.target_a_window(window, row);
                continue;
            }

            let who = who_of_a_preview(&window.window);
            let is_reached =
                self.is_pointed(row) || self.look.is_led_by_keys && self.look.focused == Some(who);
            let over = mixed(ground, wear.text, HOVER);

            let behind = self.light(who, row, (ground, over), radius, true);
            let side = self.on.of(CROSS);
            let cross = Rect::new(
                row.right() - self.on.of(BESIDE_A_CROSS) - side,
                row.y + (row.height - side) / 2.0,
                side,
                side,
            );
            let right = if is_reached {
                cross.x - self.on.of(BEFORE_A_CROSS)
            } else {
                row.right() - self.on.of(BESIDE)
            };
            let left = row.x + self.on.of(BESIDE);
            let tone = match (window.is_in_front, window.is_put_away) {
                (true, _) => wear.accent_ink,
                (false, true) => wear.faint,
                (false, false) => wear.text,
            };

            self.on.left(
                Rect {
                    x: left,
                    width: (right - left).max(0.0),
                    ..row
                },
                &window.title,
                Ink::of(tone, behind),
            );
            self.target_a_window(window, row);

            if is_reached {
                self.draw_a_cross_of_a_window(window, cross, SIGN, behind);
            }

            self.ring_in(who, row, radius);
        }
    }

    fn target_a_window(&mut self, window: &Preview<M>, rect: Rect) {
        self.target(
            who_of_a_preview(&window.window),
            rect,
            Deed::Preview {
                brought: window.brought.clone(),
                closed: window.closed.clone(),
            },
            window.menu.clone(),
        );
        self.told(&window.title);
    }

    fn draw_a_cross_of_a_window(
        &mut self,
        window: &Preview<M>,
        cross: Rect,
        side: f32,
        behind: Rgb,
    ) {
        let wear = *self.on.wear;
        let who = named(("closes", &window.window));
        let is_pointed = self.is_pointed(cross);
        let over = mixed(behind, wear.text, PRESS);

        let ground = self.light(
            who,
            cross,
            (behind, over),
            self.on.of(CORNER_OF_A_CROSS),
            true,
        );
        let ink = if is_pointed { wear.text } else { wear.faint };

        self.on.icon_within(cross, side, Icon::Close, ink, ground);
        self.target(who, cross, Deed::Say(window.closed.clone()), None);
        self.told(vde_words::common::close());

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }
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

        self.target_a_window(window, rect);

        behind
    }

    fn draw_the_head_of_a_window(&mut self, window: &Preview<M>, head: Rect, behind: Rgb) {
        const SIDE_OF_AN_ICON: f32 = 16.0;
        const SIDE_OF_A_CROSS: f32 = 14.0;
        const AROUND_A_CROSS: f32 = 4.0;

        let wear = *self.on.wear;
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

        self.draw_a_cross_of_a_window(window, cross, SIDE_OF_A_CROSS, behind);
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

pub(super) fn wide_of<M>(arranged: &Arranged<M>, measure: &Measure) -> f32 {
    measure.of(arranged.shown.size.0)
}

pub(super) fn tall_of<M>(arranged: &Arranged<M>, measure: &Measure) -> f32 {
    measure.of(arranged.height_unscrolled())
}
