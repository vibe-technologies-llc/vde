use std::{ops::Range, rc::Rc, sync::Arc};

use vde_core::{Edge, Picture, Rgb, is_found_in};
use vde_widgets::{
    Coming, Entrance, Icon, Ink, Measure, Rect, Sample, Shape, Size, Tint, mixed, named,
};

use super::{
    Among, Deed, Pen, areas::who_of_an_area, line_height, news::tall_of_nothing, stretches, tall,
    wide,
};
use crate::{
    heard::Label,
    launched::{AppTile, Best, Evenly, FoundRow, Joined, Launched, Leafed, Placed},
};

const SIDE: f32 = 196.0;
const SIDE_GROWS_TO: f32 = 1.3;
const USUAL_LETTERS: f32 = 17.0;
const CORNER_OF_THE_PAGE: f32 = 10.0;
const ROW: f32 = 34.0;
const FIELD: f32 = 30.0;
const TILE: Tiled = Tiled {
    above: 11.0,
    side: 32.0,
    between: 6.0,
    below: 7.0,
};
const BEST: f32 = 12.0;
const SIDE_OF_THE_BEST: f32 = 36.0;
const ACTION: f32 = 28.0;
const BEFORE_THE_ACTIONS: f32 = 8.0;
const BELOW_THE_ACTIONS: f32 = 10.0;
const POINTED: f32 = 0.07;

struct Tiled {
    above: f32,
    side: f32,
    between: f32,
    below: f32,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_what_is_launched(&mut self, launched: &Launched<M>, rect: Rect, who: u64) {
        match launched {
            Launched::Leafed(leafed) => self.draw_the_leafed(leafed, rect, who),
            Launched::Tile(tile) => self.draw_an_app_tile(tile, rect, who),
            Launched::Row(row) => self.draw_a_found_row(row, rect, who),
            Launched::Best(best) => self.draw_the_best(best, rect, who),
            Launched::Evenly(evenly) => self.draw_evenly(evenly, rect, who),
            Launched::Placed(placed) => self.draw_what_is_placed(placed, rect),
            Launched::Field(icon, text) => self.draw_a_still_field(*icon, text, rect),

            Launched::Single(inner) => {
                let bar = self.on.wear.bar;
                let behind = std::mem::replace(&mut self.behind, bar);

                self.draw(inner, rect, who);
                self.behind = behind;
            }

            Launched::Nothing(icon, title, about) => {
                const ABOVE_THE_MIDDLE: f32 = 20.0;

                let tall = tall_of_nothing(self.on.measure);
                let middle = rect.centered(rect.width, tall);
                let top = middle.y - self.on.of(ABOVE_THE_MIDDLE);

                self.draw_nothing(
                    *icon,
                    title,
                    about,
                    Rect {
                        y: top.max(rect.y).round(),
                        ..middle
                    },
                );
            }
        }
    }

    fn draw_the_leafed(&mut self, leafed: &Leafed<M>, rect: Rect, who: u64) {
        let wide = width_of_the_side(self.on.measure).min(rect.width / 2.0);
        let side = Rect {
            width: wide,
            ..rect
        };

        let page = Rect {
            x: side.right(),
            width: rect.width - wide,
            ..rect
        };
        let wear = *self.on.wear;
        let outer = std::mem::replace(&mut self.behind, wear.bar);

        if let Some(menu) = &leafed.menu {
            self.target(
                named((who, "anywhere")),
                rect,
                Deed::Nothing,
                Some(Rc::clone(menu)),
            );
        }

        self.is_in_the_side_bar = true;
        self.draw(&leafed.side, side, named((who, "side")));
        self.is_in_the_side_bar = false;
        self.behind = wear.ground;

        let within = self.lay_the_page(page);

        if self.model.is_none() {
            self.beside_the_side = Some(within);
        }

        let view = std::mem::replace(&mut self.view, within);
        let clip = self.on.clip_within(within);

        self.draw(&leafed.page, within, named((who, "page")));
        self.on.clip_to(clip);
        self.view = view;
        self.behind = outer;
    }

    fn lay_the_page(&mut self, page: Rect) -> Rect {
        const AROUND_IT: f32 = 6.0;
        const CORNER: f32 = 8.0;

        let wear = *self.on.wear;
        let thin = self.on.thin();

        let Some(joined) = self.joined else {
            let around = self.on.of(AROUND_IT).round();
            let radius = self.on.of(CORNER);
            let card = Rect::new(
                page.x,
                page.y + around,
                page.width - around,
                page.height - 2.0 * around,
            );

            self.on.fill(card, wear.ground, radius);
            self.on.border(card, wear.line, radius, thin);
            return card.inset(thin);
        };

        let line_at = |edge: Edge| edge == Edge::Left || edge == joined.bar;
        let edge_of_the_leaf = |edge| if joined.touches(edge) { 0.0 } else { thin };
        let (right, top, bottom) = (
            edge_of_the_leaf(Edge::Right),
            edge_of_the_leaf(Edge::Top),
            edge_of_the_leaf(Edge::Bottom),
        );

        let lies = Rect::new(
            page.x,
            page.y + top,
            page.width - right,
            page.height - top - bottom,
        );

        self.fill_the_page(lies, joined);

        let round = self.on.of(CORNER_OF_THE_PAGE).round();
        let past = 3.0 * round;
        let beyond = |edge| if line_at(edge) { 0.0 } else { past };
        let lined = Rect::new(
            lies.x,
            lies.y - beyond(Edge::Top),
            lies.width + beyond(Edge::Right),
            lies.height + beyond(Edge::Top) + beyond(Edge::Bottom),
        );
        let clip = self.on.clip_within(lies);

        self.on.border(lined, wear.line, round, thin);
        self.on.clip_to(clip);

        let inside = |edge| if line_at(edge) { thin } else { 0.0 };

        Rect::new(
            lies.x + inside(Edge::Left),
            lies.y + inside(Edge::Top),
            lies.width - inside(Edge::Left) - inside(Edge::Right),
            lies.height - inside(Edge::Top) - inside(Edge::Bottom),
        )
    }

    fn fill_the_page(&mut self, lies: Rect, joined: Joined) {
        const CORNER_OF_THE_LEAF: f32 = 12.0;

        let ground = self.on.wear.ground;
        let round = self.on.of(CORNER_OF_THE_PAGE).round();
        let of_the_leaf = (self.on.of(CORNER_OF_THE_LEAF) - self.on.thin()).max(0.0);
        let half = (lies.width / 2.0).round();

        let (is_above, is_below) = (joined.bar == Edge::Top, joined.bar == Edge::Bottom);

        let parts = [
            (
                Rect {
                    width: half,
                    ..lies
                },
                round,
                [!is_above, true, !is_below],
            ),
            (
                Rect {
                    x: lies.x + half,
                    width: lies.width - half,
                    ..lies
                },
                of_the_leaf,
                [
                    joined.touches(Edge::Top) || joined.touches(Edge::Right),
                    false,
                    joined.touches(Edge::Bottom) || joined.touches(Edge::Right),
                ],
            ),
        ];

        for (part, radius, [is_square_above, is_the_left_one, is_square_below]) in parts {
            let above = if is_square_above { 2.0 * radius } else { 0.0 };
            let below = if is_square_below { 2.0 * radius } else { 0.0 };
            let clip = self.on.clip_within(part);

            self.on.fill(
                Rect::new(
                    if is_the_left_one {
                        part.x
                    } else {
                        part.x - 2.0 * radius
                    },
                    part.y - above,
                    part.width + 2.0 * radius,
                    part.height + above + below,
                ),
                ground,
                radius,
            );
            self.on.clip_to(clip);
        }
    }

    fn draw_an_app_tile(&mut self, tile: &AppTile<M>, rect: Rect, who: u64) {
        const CORNER: f32 = 9.0;
        const ASIDE: f32 = 4.0;

        let deed = self.deed_of(tile.means.as_ref(), tile.menu.as_ref());

        if self.is_seen(rect) {
            let wear = *self.on.wear;
            let radius = self.on.of(CORNER);
            let rest = self.behind;

            let over = mixed(rest, wear.text, POINTED);
            let can_be_pressed = !matches!(deed, Deed::Nothing);

            let behind = self.light(who, rect, (rest, over), radius, can_be_pressed);

            let side = self.on.of(TILE.side);
            let picture = Rect::new(rect.x, rect.y + self.on.of(TILE.above), rect.width, side);
            let aside = self.on.of(ASIDE);

            let name = Rect::new(
                rect.x + aside,
                picture.bottom() + self.on.of(TILE.between),
                rect.width - 2.0 * aside,
                line_height(Size::Small, self.on.measure),
            );

            self.draw_its_picture(
                (picture, side),
                tile.picture.as_ref(),
                (tile.icon, TILE.side * 0.7),
                behind,
            );
            self.on
                .middle(name, &tile.name, Ink::of(wear.text, behind).small());
            self.ring(who, rect);
        }

        self.call(who, || Label::named(tile.name.clone()));
        self.target(who, rect, deed, tile.menu.clone());
    }

    fn draw_its_picture(
        &mut self,
        (around, side): (Rect, f32),
        picture: Option<&Picture>,
        (icon, of_the_icon): (Icon, f32),
        behind: Rgb,
    ) {
        match picture {
            Some(picture) => self.on.picture_amid(around, side, picture),

            None => {
                let ink = self.on.wear.faint;

                self.on.icon_within(around, of_the_icon, icon, ink, behind);
            }
        }
    }

    fn draw_a_found_row(&mut self, row: &FoundRow<M>, rect: Rect, who: u64) {
        const CORNER: f32 = 7.0;
        const ASIDE: f32 = 9.0;
        const PICTURE: f32 = 20.0;
        const SIGN: f32 = 16.0;
        const BETWEEN: f32 = 11.0;

        let deed = self.deed_of(row.means.as_ref(), row.menu.as_ref());

        if self.is_seen(rect) {
            let wear = *self.on.wear;
            let radius = self.on.of(CORNER);
            let rest = self.behind;

            let over = mixed(rest, wear.text, POINTED);
            let can_be_pressed = !matches!(deed, Deed::Nothing);

            let behind = self.light(who, rect, (rest, over), radius, can_be_pressed);

            let (aside, side, between) =
                (self.on.of(ASIDE), self.on.of(PICTURE), self.on.of(BETWEEN));

            let picture = Rect {
                x: rect.x + aside,
                width: side,
                ..rect
            };

            self.draw_its_picture(
                (picture, side),
                row.picture.as_ref(),
                (row.icon, SIGN),
                behind,
            );

            let left = picture.right() + between;
            let end = rect.right() - aside;

            let right = if row.about.is_empty() {
                end
            } else {
                let most = Rect {
                    x: left + (end - left) * 0.45,
                    width: (end - left) * 0.55,
                    ..rect
                };

                end - self
                    .on
                    .right(most, &row.about, Ink::of(wear.faint, behind).small())
                    - between
            };
            let name = Rect {
                x: left,
                width: (right - left).max(0.0),
                ..rect
            };

            self.write_what_was_found(name, row, behind);
            self.ring(who, rect);
        }

        self.call(who, || {
            Label::named(row.name.clone()).about(row.about.clone())
        });
        self.target(who, rect, deed, row.menu.clone());
    }

    fn write_what_was_found(&mut self, rect: Rect, row: &FoundRow<M>, behind: Rgb) {
        let ink = Ink::of(self.on.wear.text, behind);
        let fitted = self.on.measure.fitted(&row.name, rect.width);
        let bold = where_it_is_called(&fitted, &row.sought);

        let Some(bold) = bold else {
            self.on.left(rect, &fitted, ink);
            return;
        };

        let mut left = rect.x;
        let parts = [
            (&fitted[..bold.start], false),
            (&fitted[bold.clone()], true),
            (&fitted[bold.end..], false),
        ];

        for (part, is_bold) in parts {
            if part.is_empty() {
                continue;
            }

            let ink = ink.bold_if(is_bold);
            let width = self.on.measure.width_as(Size::Plain, is_bold, part);
            let room = (rect.right() - left).max(0.0);

            self.on.left(
                Rect {
                    x: left,
                    width: if is_bold { width } else { room },
                    ..rect
                },
                part,
                ink,
            );
            left += width;
        }
    }

    fn draw_the_best(&mut self, best: &Best<M>, rect: Rect, who: u64) {
        const CORNER: f32 = 9.0;
        const BETWEEN: f32 = 13.0;
        const CHOSEN: f32 = 0.19;

        let wear = *self.on.wear;
        let radius = self.on.of(CORNER);
        let chosen = mixed(self.behind, wear.accent, CHOSEN);

        let over = mixed(chosen, wear.text, 0.05);
        let deed = self.deed_of(best.means.as_ref(), best.menu.as_ref());

        self.on.fill(rect, chosen, radius);

        let behind = self.light(who, rect, (chosen, over), radius, true);

        let aside = self.on.of(BEST);
        let side = self.on.of(SIDE_OF_THE_BEST);

        let head = tall_of_the_head_of_the_best(best, self.on.measure);
        let picture = Rect::new(
            rect.x + aside,
            rect.y + aside + ((head - side) / 2.0).round(),
            side,
            side,
        );

        if best.picture.is_some() {
            self.draw_its_picture(
                (picture, side),
                best.picture.as_ref(),
                (best.icon, 22.0),
                behind,
            );
        } else {
            self.on
                .icon_within(picture, 22.0, best.icon, wear.accent_ink, behind);
        }

        let ends = Rect {
            x: picture.right(),
            width: rect.right() - aside - picture.right(),
            ..picture
        };
        let taken = self
            .on
            .right(ends, &best.key, Ink::of(wear.accent_ink, behind).small());

        let left = picture.right() + self.on.of(BETWEEN);
        let width = (ends.right() - taken - self.on.of(BETWEEN) - left).max(0.0);
        let small = line_height(Size::Small, self.on.measure);

        let of_the_name = tall_of_the_name_of_the_best(best, self.on.measure);
        let top = picture.y + ((side - of_the_name - small) / 2.0).round();

        let name = Rect::new(left, top, width, of_the_name);

        self.write_a_sample(name, &best.name, pixels_of_the_best(best), behind);

        if !best.about.is_empty() {
            self.on.left(
                Rect::new(left, name.bottom(), width, small),
                &best.about,
                Ink::of(wear.faint, behind).small(),
            );
        }

        self.call(who, || {
            Label::named(best.name.clone())
                .about(best.about.clone())
                .chosen(true)
        });
        self.target(who, rect, deed, best.menu.clone());
        self.ring(who, rect);
        self.draw_the_actions(
            best,
            Rect {
                y: rect.y + aside,
                height: head,
                ..picture
            },
            rect,
            (chosen, who),
        );
    }

    fn write_a_sample(&mut self, rect: Rect, text: &str, pixels: f32, behind: Rgb) {
        const BOLD: u16 = 600;
        const USUAL: f32 = 13.0;

        let share = pixels / USUAL;
        let fitted = self
            .on
            .measure
            .fitted_as(Size::Plain, true, text, rect.width / share);
        let capital = (self.on.measure.plain.capital * share).round();

        self.on.shapes.push(Shape::Sample(Box::new(Sample {
            rect: Rect::new(
                rect.x,
                (rect.y + (rect.height - capital) / 2.0).round(),
                rect.width,
                capital,
            ),
            text: fitted.into(),
            family: Arc::default(),
            pixels,
            weight: BOLD,
            is_slanted: false,
            axes: Arc::default(),
            features: Arc::default(),
            file: None,
            tint: Tint::solid(self.on.wear.accent_ink),
            behind,
            centred: false,
        })));
    }

    fn draw_the_actions(
        &mut self,
        best: &Best<M>,
        picture: Rect,
        rect: Rect,
        (ground, who): (Rgb, u64),
    ) {
        const ASIDE: f32 = 10.0;
        const SIGN: f32 = 15.0;
        const BETWEEN: f32 = 8.0;
        const APART: f32 = 4.0;
        const OUTWARD: f32 = 2.0;
        const CORNER: f32 = 7.0;

        let wear = *self.on.wear;
        let (aside, sign, between) = (self.on.of(ASIDE), self.on.of(SIGN), self.on.of(BETWEEN));
        let radius = self.on.of(CORNER);
        let end = rect.right() - self.on.of(BEST);
        let mut left = picture.x - self.on.of(OUTWARD);

        for (place, (icon, text, means)) in best.actions.iter().enumerate() {
            let who = named((who, "action", place));
            let words = self.on.measure.width_of(text);
            let button = Rect::new(
                left,
                picture.bottom() + self.on.of(BEFORE_THE_ACTIONS),
                (2.0 * aside + sign + between + words).ceil(),
                self.on.of(ACTION).max(self.on.measure.plain.height),
            );

            if button.right() > end {
                break;
            }

            let over = mixed(ground, wear.text, 0.1);
            let behind = self.light(who, button, (ground, over), radius, true);
            let at = Rect {
                x: button.x + aside,
                width: sign,
                ..button
            };

            self.on.icon_within(at, SIGN, *icon, wear.text, behind);
            self.on.left(
                Rect {
                    x: at.right() + between,
                    width: words,
                    ..button
                },
                text,
                Ink::of(wear.text, behind),
            );
            self.call(who, || Label::named(text.clone()));
            self.target(who, button, Deed::Say(means.clone()), None);
            self.ring(who, button);
            left = button.right() + self.on.of(APART);
        }
    }

    fn draw_evenly(&mut self, evenly: &Evenly<M>, rect: Rect, who: u64) {
        let places = places_of_evenly(evenly, rect, self.on.measure);
        let mut in_the_hand = None;

        for (place, (element, rect)) in evenly.all.iter().zip(places).enumerate() {
            if self.is_in_the_hand(element) {
                in_the_hand = Some((place, element, rect));
            } else {
                self.draw(element, rect, named((who, place)));
            }
        }

        if let Some((place, element, rect)) = in_the_hand {
            self.draw(element, rect, named((who, place)));
        }
    }

    fn draw_what_is_placed(&mut self, placed: &Placed<M>, rect: Rect) {
        const CORNER: f32 = 9.0;
        const A_LINE: f32 = 1.5;
        const SHADE: f32 = 0.2;

        let who = who_is_placed(&placed.key);
        let wear = *self.on.wear;
        let radius = self.on.of(CORNER);
        let held = self
            .look
            .shuffled
            .filter(|(held, _)| *held == who)
            .map(|(_, at)| at);
        let at = held.map_or(rect, |at| Rect {
            x: at.0.round(),
            y: at.1.round(),
            ..rect
        });
        let first = self.targets.len();

        self.on.come(Coming {
            is_held: held.is_some() || self.look.is_adrift,
            is_there: true,
            ..Coming::from(Entrance::Of(named((who, "placed"))), (0.0, 0.0))
                .at((at.x - self.view.x, at.y - self.lies_from))
        });

        let behind = self.behind;
        let clip = if held.is_some() {
            let raised = mixed(behind, wear.text, 0.1);
            let clip = self.on.clip;

            self.on.clip_to(None);
            self.on.shade(at, self.on.of(12.0), SHADE);
            self.on.fill(at, raised, radius);
            self.behind = raised;
            Some(clip)
        } else {
            None
        };

        if let Some(menu) = &placed.menu {
            self.target(who, at, Deed::Nothing, Some(Rc::clone(menu)));
        }

        self.draw(&placed.inner, at, who);
        self.behind = behind;

        if placed.carried.is_some() && self.targets.get(first).is_none_or(|own| own.who != who) {
            self.target(who, at, Deed::Nothing, None);
            self.targets[first..].rotate_right(1);
        }

        if placed.is_chosen && held.is_none() {
            let thick = self.on.of(A_LINE).max(1.0);

            self.on.border(rect, wear.accent, radius, thick);
        }

        if let Some(clip) = clip {
            self.on.clip_to(clip);
        }

        self.on.entered();
        self.note_the_area(who, &placed.key, rect);

        let leaves = placed.can_leave.then_some(self.model).flatten();
        let Some(target) = self.targets.get_mut(first) else {
            return;
        };

        target.shuffled.clone_from(&placed.carried);

        if placed.carried.is_some() {
            target.among = Some(Among {
                group: named(placed.group),
                is_upright: !placed.is_in_a_grid,
                is_in_a_grid: placed.is_in_a_grid,
                is_brought: false,
                stands_among: None,
                leaves,
            });
        }
    }

    fn draw_a_still_field(&mut self, icon: Icon, text: &str, rect: Rect) {
        const CORNER: f32 = 7.0;
        const ASIDE: f32 = 9.0;
        const SIGN: f32 = 15.0;
        const BETWEEN: f32 = 8.0;

        let wear = *self.on.wear;
        let (radius, thin) = (self.on.of(CORNER), self.on.thin());
        let sign = Rect {
            x: rect.x + self.on.of(ASIDE),
            width: self.on.of(SIGN),
            ..rect
        };
        let left = sign.right() + self.on.of(BETWEEN);

        self.on.fill(rect, wear.raised, radius);
        self.on.border(rect, wear.line, radius, thin);
        self.on
            .icon_within(sign, SIGN, icon, wear.faint, wear.raised);
        self.on.left(
            Rect {
                x: left,
                width: (rect.right() - left - self.on.of(ASIDE)).max(0.0),
                ..rect
            },
            text,
            Ink::of(wear.faint, wear.raised),
        );
    }
}

pub fn who_is_placed(key: &str) -> u64 {
    who_of_an_area(key)
}

pub fn is_laid_by_its_leaf<M>(launched: &Launched<M>) -> bool {
    matches!(launched, Launched::Leafed(_))
}

pub fn reaches_to_the_foot<M>(launched: &Launched<M>) -> bool {
    match launched {
        Launched::Leafed(_) | Launched::Nothing(..) => true,
        Launched::Placed(placed) => stretches(&placed.inner),
        Launched::Single(inner) => stretches(inner),
        _ => false,
    }
}

pub fn wide_of<M>(launched: &Launched<M>, measure: &Measure) -> f32 {
    match launched {
        Launched::Placed(placed) => wide(&placed.inner, measure),
        _ => f32::MAX,
    }
}

pub fn tall_of<M>(launched: &Launched<M>, width: f32, measure: &Measure) -> f32 {
    let small = line_height(Size::Small, measure);
    let plain = line_height(Size::Plain, measure);
    let row = |least: f32| measure.of(least).max(plain + measure.of(6.0));

    match launched {
        Launched::Leafed(_) => 0.0,
        Launched::Single(inner) => tall(inner, width, measure),
        Launched::Nothing(..) => tall_of_nothing(measure),
        Launched::Tile(_) => measure.of(TILE.above + TILE.side + TILE.between + TILE.below) + small,
        Launched::Row(_) => row(ROW),
        Launched::Field(..) => row(FIELD),

        Launched::Best(best) => {
            let head = measure.of(BEST) + tall_of_the_head_of_the_best(best, measure);

            if best.actions.is_empty() {
                head + measure.of(BEST)
            } else {
                head + measure.of(BEFORE_THE_ACTIONS + BELOW_THE_ACTIONS)
                    + measure.of(ACTION).max(measure.plain.height)
            }
        }

        Launched::Evenly(evenly) => {
            let whole = Rect::new(0.0, 0.0, width, 0.0);

            places_of_evenly(evenly, whole, measure)
                .iter()
                .map(Rect::bottom)
                .fold(0.0, f32::max)
        }

        Launched::Placed(placed) => tall(&placed.inner, width, measure),
    }
}

const fn pixels_of_the_best<M>(best: &Best<M>) -> f32 {
    const OF_A_NUMBER: f32 = 20.0;
    const OF_A_NAME: f32 = 15.0;

    if best.is_a_number {
        OF_A_NUMBER
    } else {
        OF_A_NAME
    }
}

fn tall_of_the_name_of_the_best<M>(best: &Best<M>, measure: &Measure) -> f32 {
    const LINE: f32 = 1.25;

    let grown = measure.plain.height / measure.of(USUAL_LETTERS);

    measure.of(pixels_of_the_best(best) * LINE) * grown
}

fn tall_of_the_head_of_the_best<M>(best: &Best<M>, measure: &Measure) -> f32 {
    let lines = tall_of_the_name_of_the_best(best, measure) + line_height(Size::Small, measure);

    lines.round().max(measure.of(SIDE_OF_THE_BEST))
}

pub fn width_of_the_side(measure: &Measure) -> f32 {
    let grows = (measure.plain.height / measure.of(USUAL_LETTERS)).clamp(1.0, SIDE_GROWS_TO);

    (measure.of(SIDE) * grows).round()
}

fn places_of_evenly<M>(evenly: &Evenly<M>, within: Rect, measure: &Measure) -> Vec<Rect> {
    let gap = measure.of(evenly.gap);
    let fit = ((within.width + gap) / (measure.of(evenly.least) + gap)).floor() as usize;
    let columns = fit.clamp(1, evenly.most.max(1));

    let wide = (within.width - gap * (columns - 1) as f32) / columns as f32;

    let left_of = |column: usize| (within.x + column as f32 * (wide + gap)).round();
    let mut top = within.y;

    evenly
        .all
        .chunks(columns)
        .flat_map(|row| {
            let tallest = row
                .iter()
                .map(|element| tall(element, wide, measure))
                .fold(0.0, f32::max);
            let y = top;

            top += tallest + gap;
            (0..row.len())
                .map(|column| {
                    let left = left_of(column);

                    Rect::new(left, y, left_of(column + 1) - gap - left, tallest)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn where_it_is_called(name: &str, sought: &[String]) -> Option<Range<usize>> {
    let lower = name.to_lowercase();

    if lower.len() != name.len() {
        return None;
    }

    sought
        .iter()
        .filter(|word| !word.is_empty() && is_found_in(&lower, word))
        .find_map(|word| {
            let begins_a_word = |at: usize| {
                lower[..at]
                    .chars()
                    .next_back()
                    .is_none_or(|before| !before.is_alphanumeric())
            };
            let found = lower
                .match_indices(word.as_str())
                .map(|(at, _)| at)
                .collect::<Vec<_>>();

            let at = found
                .iter()
                .copied()
                .find(|at| begins_a_word(*at))
                .or_else(|| found.first().copied())?;
            let range = at..at + word.len();

            (name.is_char_boundary(range.start) && name.is_char_boundary(range.end))
                .then_some(range)
        })
}

#[cfg(test)]
mod tests {
    use vde_widgets::{Measure, Rect};

    use super::{places_of_evenly, where_it_is_called};
    use crate::{element::Element, launched::Evenly};

    fn evenly(count: usize) -> Evenly<()> {
        Evenly {
            most: 5,
            least: 80.0,
            gap: 2.0,
            all: (0..count).map(|_| Element::gap(20.0)).collect(),
        }
    }

    #[test]
    fn what_lies_evenly_ends_at_the_same_edge_in_every_row_and_breaks_where_it_is_narrow() {
        let measure = Measure::like(1.0, 8.0, 17.0);

        for (width, columns) in [(444.0, 5), (443.0, 5), (300.0, 3), (40.0, 1)] {
            let places = places_of_evenly(&evenly(7), Rect::new(10.0, 0.0, width, 0.0), &measure);

            assert_eq!(places[columns - 1].right(), (10.0 + width).round());
            assert_eq!(places[0].x, 10.0);

            if columns < 7 {
                assert_eq!((places[columns].x, places[columns].y), (10.0, 22.0));
            }
        }
    }

    #[test]
    fn what_was_typed_is_found_where_a_word_begins_before_it_is_found_within_one() {
        let sought = |word: &str| vec![word.to_owned()];

        assert_eq!(
            where_it_is_called("Profile files", &sought("fi")),
            Some(8..10)
        );
        assert_eq!(where_it_is_called("FileZilla", &sought("fi")), Some(0..2));
        assert_eq!(where_it_is_called("Profile", &sought("fi")), Some(3..5));
        assert_eq!(where_it_is_called("Chess", &sought("fi")), None);
    }
}
