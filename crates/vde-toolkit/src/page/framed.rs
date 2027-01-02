use std::collections::HashSet;

use vde_aloud::{Landmark, Node, Role, State};
use vde_core::Rgb;
use vde_widgets::{
    ChoiceBar, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Size, Style, Tint,
    Touch, mixed, named, options_in,
};

use super::{
    ASIDE, BEFORE_THE_TEXT, Deed, ICON, LiesOn, Pen, RADIUS, ROW, Widened, Widening,
    areas::{CARD, begins_with_a_field_or_button, ends_with_a_button},
    ground_of_a_card,
    heard::name_of_a_sign,
    line_height, lines_of_several,
    table::GRIP,
    tall, tall_of_its_letters,
};
use crate::{
    element::{Element, Frame, Ground, Setting, Shown, Spot},
    heard::Label,
    in_a_card::BESIDE,
    words,
};

const ASIDE_OF_THE_FRAME: f32 = 240.0;
const RAIL: f32 = 52.0;
const WIDEST_SIGN_ALONE: f32 = 60.0;
const BESIDE_THE_SPOTS: f32 = 10.0;
const BESIDE_THE_SIGNS: f32 = 6.0;
const CORNER_OF_THE_PAGE: f32 = 10.0;
const BESIDE_A_HEADING: f32 = 11.0;
const MIDDLE_OF_A_HEADING: f32 = 20.0;
const BELOW_A_HEADING: f32 = 5.0;
const AROUND_THE_HEAD: (f32, f32) = (14.0, 6.0);
const AROUND_THE_FOOT: (f32, f32) = (14.0, 6.0);
const AROUND_THE_FOOT_OF_A_SIDE: f32 = 8.0;
const BESIDE_A_ROW: f32 = 16.0;
const FULL: f32 = 3.0;
const BELOW_A_SPOT: f32 = 12.0;
const AFTER_THE_SIGN: f32 = 10.0;
const BELOW_THE_TRACK: f32 = 10.0;
const SIGN: f32 = 18.0;
const AROUND_THE_END: f32 = 24.0;
const OVER_THE_ROW: f32 = 0.09;
const ALMOST_FULL: f32 = 0.9;
const BESIDE_A_SMALL_TRACK: f32 = 4.0;
const LOWER_ABOVE_A_TRACK: f32 = 2.0;
const CHEVRON: f32 = 12.0;
const BEFORE_THE_CHEVRON: f32 = 7.0;

pub const DOT: f32 = 10.0;
pub const AFTER_THE_DOT: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct Spacing {
    least: f32,
    above: f32,
    around: f32,
    lies: RowsLie,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowsLie {
    InACard,
    BetweenLines,
    AsFacts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct SidePane {
    pub lies: Rect,
    pub stands: Stands,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Sides {
    left: Option<SidePane>,
    right: Option<SidePane>,
}

pub enum Lead<'a> {
    Nothing,
    Dot(Rgb),
    Drawn(&'a crate::element::Pen),
}

pub const ROOMY: Spacing = Spacing {
    least: 38.0,
    above: 0.0,
    around: 4.0,
    lies: RowsLie::InACard,
};
pub const SNUG: Spacing = Spacing {
    least: 42.0,
    above: 1.0,
    around: 0.0,
    lies: RowsLie::BetweenLines,
};
pub const FACTS: Spacing = Spacing {
    least: 34.0,
    above: 1.0,
    around: 0.0,
    lies: RowsLie::AsFacts,
};

impl Sides {
    pub const fn keeps(&mut self, side: SidePane) {
        match side.stands {
            Stands::Left => self.left = Some(side),
            Stands::Right => self.right = Some(side),
        }
    }

    fn top_between(self, view: Rect, past_the_corner: f32) -> Rect {
        let begins = self
            .left
            .map_or(view.x, |side| side.lies.right() + past_the_corner);
        let ends = self
            .right
            .map_or(view.right(), |side| side.lies.x - past_the_corner);

        Rect {
            x: begins,
            width: (ends - begins).max(0.0),
            ..view
        }
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_edges_of_the_sides(&mut self, view: Rect) {
        let sides = std::mem::take(&mut self.sides);
        let past_the_corner = self.on.of(CORNER_OF_THE_PAGE).round() - self.on.thin();

        let across = sides.top_between(view, past_the_corner);

        for side in [sides.left, sides.right].into_iter().flatten() {
            self.draw_the_edge_of_a_side(side, across);
        }
    }

    pub(super) fn draw_the_frame(&mut self, frame: &Frame<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let mut body = rect;
        let mut grip = None;

        if let Some(aside) = &frame.aside {
            let thin = self.on.thin();
            let (wide, least, most) = if aside.is_a_rail {
                let wide = self.on.of(RAIL).round();

                (wide, wide, wide)
            } else {
                self.widths_of_the_aside(aside.wide, rect.width)
            };
            let side = Rect {
                width: wide,
                ..rect
            };
            let behind = std::mem::replace(&mut self.behind, wear.bar);

            self.on.fill(side, wear.bar, 0.0);

            let beside = self.on.of(if aside.is_a_rail {
                BESIDE_THE_SIGNS
            } else {
                BESIDE_THE_SPOTS
            });
            let foot = aside
                .foot
                .as_ref()
                .map(|foot| (foot, self.foot_of_a_side(foot, side, beside)));
            let above = if begins_with_a_heading(&aside.view) {
                0.0
            } else {
                beside
            };

            let within = Rect::new(
                side.x + beside,
                side.y + above,
                side.width - 2.0 * beside,
                (side.height - above - foot.map_or(0.0, |(_, lies)| lies.height)).max(0.0),
            );

            self.free_beside = beside - thin;
            self.free_below = beside;

            if self.hearing.is_some() {
                self.open_group(side, || {
                    Node::of(named((who, "navigation landmark")), Role::Landmark)
                        .with_landmark(Landmark::Navigation)
                });
            }

            self.draw_the_side_bar(&aside.view, within, named((who, "aside")));
            self.free_beside = 0.0;
            self.free_below = 0.0;

            self.on.come(Coming {
                is_there: true,
                ..Coming::from(
                    Entrance::Of(named((who, "what holds the foot"))),
                    (0.0, 0.0),
                )
            });

            if let Some((foot, lies)) = foot {
                self.draw_the_foot_of_a_side(foot, lies, beside, named((who, "foot of the aside")));
            }

            if self.hearing.is_some() {
                self.close_group();
            }

            self.on.entered();

            self.behind = behind;

            body.x = side.right();
            body.width -= side.width;
            grip = Some((
                side,
                aside.is_a_rail,
                Widening {
                    of: Widened::Aside,
                    is_stacked: false,
                    from: side.x,
                    faces: 1.0,
                    wide,
                    least,
                    most,
                    whole: None,
                    resized: aside.resized.clone(),
                },
            ));
        }

        if let Some(head) = &frame.head {
            let taken = self.draw_a_bar(head, body, AROUND_THE_HEAD, true, named((who, "head")));

            body.y += taken;
            body.height -= taken;
        }

        if let Some(foot) = &frame.foot {
            body.height -=
                self.draw_a_bar(foot, body, AROUND_THE_FOOT, false, named((who, "foot")));
        }

        let view = std::mem::replace(&mut self.view, body);
        let outer = self.on.clip_within(body);

        if self.hearing.is_some() {
            self.open_group(body, || {
                Node::of(named((who, "main landmark")), Role::Landmark)
                    .with_landmark(Landmark::Main)
            });
        }

        self.draw(&frame.body, body, named((who, "body")));

        if self.hearing.is_some() {
            self.close_group();
        }

        self.on.clip_to(outer);
        self.view = view;

        if let Some((side, is_a_rail, widening)) = grip {
            self.draw_the_edge_of_a_side(
                SidePane {
                    lies: side,
                    stands: Stands::Left,
                },
                rect,
            );

            if !is_a_rail {
                self.draw_the_grip(side, widening, named((who, "grip")));
            }
        }
    }

    fn foot_of_a_side(&self, foot: &Element<M>, side: Rect, beside: f32) -> Rect {
        let inner = tall(foot, side.width - 2.0 * beside, self.on.measure);
        let around = 2.0 * self.on.of(AROUND_THE_FOOT_OF_A_SIDE);

        let height = (inner + around + self.on.thin()).round();

        Rect {
            y: side.bottom() - height,
            height,
            ..side
        }
    }

    fn draw_the_foot_of_a_side(&mut self, foot: &Element<M>, lies: Rect, beside: f32, who: u64) {
        const RISES_BY: f32 = 24.0;

        let (thin, around) = (self.on.thin(), self.on.of(AROUND_THE_FOOT_OF_A_SIDE));
        let (bar, line) = (self.on.wear.bar, self.on.wear.raised);

        self.on
            .come(Coming::from(Entrance::Of(who), (0.0, self.on.of(RISES_BY))));
        self.on.fill(lies, bar, 0.0);
        self.on.fill(
            Rect {
                height: thin,
                ..lies
            },
            line,
            0.0,
        );
        self.draw(
            foot,
            Rect::new(
                lies.x + beside,
                lies.y + thin + around,
                lies.width - 2.0 * beside,
                lies.height - thin - 2.0 * around,
            ),
            who,
        );
        self.on.entered();
    }

    pub(super) fn draw_the_edge_of_a_side(&mut self, side: SidePane, across: Rect) {
        let (bar, line) = (self.on.wear.bar, self.on.wear.line);
        let thin = self.on.thin();
        let round = self.on.of(CORNER_OF_THE_PAGE).round();
        let lies = side.lies;

        if side.stands == Stands::Left && (lies.y - self.view.y).abs() < 1.0 {
            self.side_ends = Some(lies.right());
        }

        let shape = 3.0 * round;

        let (left, line_at, shape_at, top_from, top_to) = match side.stands {
            Stands::Left => {
                let left = lies.right() - thin;

                (left, left, left, left + round, across.right())
            }

            Stands::Right => {
                let right = lies.x + thin;

                (
                    right - round,
                    lies.x,
                    right - shape,
                    across.x,
                    right - round,
                )
            }
        };
        let corner = Rect::new(left, lies.y, round, round);
        let page = Rect::new(shape_at, lies.y, shape, shape);
        let outside = Rect::new(
            page.x - round,
            page.y - round,
            shape + 2.0 * round,
            shape + 2.0 * round,
        );

        let outer = self.on.clip_within(corner);

        self.on.border(outside, bar, 2.0 * round, round);
        self.on.border(page, line, round, thin);
        self.on.clip_to(outer);

        self.on.fill(
            Rect::new(top_from, lies.y, (top_to - top_from).max(0.0), thin),
            line,
            0.0,
        );
        self.on.fill(
            Rect::new(
                line_at,
                corner.bottom(),
                thin,
                (lies.bottom() - corner.bottom()).max(0.0),
            ),
            line,
            0.0,
        );
    }

    fn draw_the_side_bar(&mut self, element: &Element<M>, rect: Rect, who: u64) {
        let targets = self.targets.len();
        let from = self.hearing.as_mut().map(|hearing| {
            hearing.catch_up(targets);
            hearing.pieces.len()
        });

        self.is_in_the_side_bar = true;
        self.draw(element, rect, who);
        self.is_in_the_side_bar = false;

        let targets = self.targets.len();

        if let (Some(hearing), Some(from)) = (&mut self.hearing, from) {
            hearing.catch_up(targets);
            hearing.gathers_into_lists(from);
        }
    }

    fn widths_of_the_aside(&self, chosen: Option<f32>, width: f32) -> (f32, f32, f32) {
        const NARROWEST_ASIDE: f32 = 160.0;
        const WIDEST_ASIDE: f32 = 420.0;
        const USUAL_LETTERS: f32 = 17.0;
        const GROWS_TO: f32 = 1.3;
        const USUAL_SHARE: f32 = 0.36;
        const WIDEST_SHARE: f32 = 0.5;

        let grows = (self.on.measure.plain.height / self.on.of(USUAL_LETTERS)).clamp(1.0, GROWS_TO);
        let usual = (self.on.of(ASIDE_OF_THE_FRAME) * grows).min(width * USUAL_SHARE);
        let least = self.on.of(NARROWEST_ASIDE).min(usual).round();
        let most = self
            .on
            .of(WIDEST_ASIDE)
            .min(width * WIDEST_SHARE)
            .max(least)
            .round();

        let wanted = match self.look.widened {
            Some((Widened::Aside, pixels)) => pixels,
            _ => chosen.map_or(usual, |chosen| self.on.of(chosen)),
        };

        (wanted.clamp(least, most).round(), least, most)
    }

    fn draw_the_grip(&mut self, side: Rect, widening: Widening<M>, who: u64) {
        const BEFORE_THE_LINE: f32 = 3.0;
        const LIT: f32 = 2.0;

        let wear = *self.on.wear;
        let thin = self.on.thin();
        let around = Rect {
            x: side.right() - self.on.of(BEFORE_THE_LINE),
            width: self.on.of(GRIP),
            ..side
        };
        let is_held = matches!(self.look.widened, Some((Widened::Aside, _)));

        let is_lit = is_held || self.look.widened.is_none() && self.is_pointed(around);
        let lit = self.on.of(LIT).max(thin);
        let below = self.on.of(CORNER_OF_THE_PAGE).round();

        let bright = Rect::new(
            side.right() - lit,
            side.y + below,
            lit,
            (side.height - below).max(0.0),
        );

        self.on.glow(
            ("grip", who),
            bright,
            mixed(wear.line, wear.accent, 0.55),
            0.0,
            is_lit,
        );
        self.grip_an_edge(bright, who);
        self.call(who, || Label::named(words::edge_of_the_side_list()));
        self.target(who, around, Deed::Widen(widening), None);
    }

    fn draw_a_bar(
        &mut self,
        element: &Element<M>,
        within: Rect,
        (across, down): (f32, f32),
        is_above: bool,
        who: u64,
    ) -> f32 {
        let (across, down) = (self.on.of(across), self.on.of(down));

        let after = if ends_with_a_button(element) {
            down
        } else {
            across
        };
        let before = if !is_above && after == down && begins_with_a_field_or_button(element) {
            down
        } else {
            across
        };

        let width = (within.width - before - after).max(1.0);
        let inner = tall(element, width, self.on.measure);

        let height = tall_within(inner, down);
        let top = if is_above {
            within.y
        } else {
            within.bottom() - height
        };
        let (thin, line) = (self.on.thin(), self.on.wear.line);

        let edge = if is_above { top + height - thin } else { top };

        self.on.fill(
            Rect {
                y: edge,
                height: thin,
                ..within
            },
            line,
            0.0,
        );
        self.draw(
            element,
            Rect::new(within.x + before, top + down, width, inner),
            who,
        );
        height
    }

    pub(super) fn draw_the_rows(
        &mut self,
        all: &[Element<M>],
        spacing: Spacing,
        rect: Rect,
        who: u64,
    ) {
        let is_ruled = spacing.lies == RowsLie::BetweenLines;
        let radius = self.on.of(if spacing.lies == RowsLie::InACard {
            CARD
        } else {
            RADIUS + 4.0
        });
        let thin = self.on.thin();
        let line = self.on.wear.line;
        let raised = if is_ruled {
            ground_of_a_card(self.on.wear)
        } else {
            self.on.wear.raised
        };

        let edge = if is_ruled { line } else { raised };
        let tells_facts = spacing.lies == RowsLie::AsFacts && all.first().is_some_and(is_a_fact);
        let outer_facts = std::mem::replace(&mut self.tells_facts, tells_facts);
        let behind = std::mem::replace(&mut self.behind, raised);
        let lay_on = self.lies_on;

        if spacing.lies == RowsLie::InACard {
            self.lies_on = LiesOn::Card;
        }

        let card = named((who, "rows"));

        self.on.moving(Moving::Growing {
            who: Glider::Of(card),
            rect,
            tint: Tint::solid(raised),
            line: Tint::solid(edge),
            radius,
            thin,
        });
        self.cut_while_it_grows(card);

        let lies_from = std::mem::replace(&mut self.lies_from, rect.y);
        let mut top = rect.y + self.on.of(spacing.around);
        let mut above = None;
        let said_twice = names_said_twice(all);

        for (place, element) in all.iter().enumerate() {
            let name = name_of_a_row(element);
            let goes_with = above
                .filter(|_| says_only_its_name(element))
                .filter(|_| name.is_some_and(|name| said_twice.contains(name)));

            let who = self.alone(named((who, "row", goes_with, name.ok_or(place))));
            let beside = beside_a_row(element, spacing, self.on.measure);
            let width = (rect.width - 2.0 * beside).max(1.0);
            let inner = tall(element, width, self.on.measure);
            let height = tall_of_a_row(element, spacing, width, self.on.measure);

            let is_marked = matches!(element, Element::Area(area) if area.is_chosen);
            let marked = mixed(self.on.wear.ground, self.on.wear.accent, 0.2);

            self.glides(who, Rect { y: top, ..rect });
            self.behind = if is_marked { marked } else { raised };

            if is_marked {
                let row = Rect {
                    y: top,
                    height,
                    ..rect
                };

                self.mark_a_row(row, (place == 0, place + 1 == all.len()), spacing, marked);
            }

            if place > 0 && is_ruled {
                self.on
                    .fill(Rect::new(rect.x, top, rect.width, thin), line, 0.0);
            }

            let card_begins = std::mem::replace(&mut self.lies_from, top);

            self.draw(
                element,
                Rect::new(
                    rect.x + beside,
                    top + ((height - inner) / 2.0).round(),
                    width,
                    inner,
                ),
                who,
            );
            self.lies_from = card_begins;
            self.on.entered();
            top += height;
            above = above.filter(|_| says_only_its_name(element)).or(name);
        }

        self.on.entered();
        self.tells_facts = outer_facts;
        self.lies_from = lies_from;
        self.behind = behind;
        self.lies_on = lay_on;
    }

    fn mark_a_row(
        &mut self,
        row: Rect,
        (is_first, is_last): (bool, bool),
        spacing: Spacing,
        marked: Rgb,
    ) {
        const WITHIN_THE_CARD: f32 = 7.0;

        if spacing.lies == RowsLie::InACard {
            let around = self.on.of(spacing.around);
            let radius = self.on.of(WITHIN_THE_CARD);
            let spot = Rect {
                x: row.x + around,
                width: row.width - 2.0 * around,
                ..row
            };

            self.on.fill(spot, marked, radius);
            return;
        }

        let radius = self.on.of(RADIUS + 4.0);
        let thin = self.on.thin();
        let edge_below = if is_last { thin } else { 0.0 };

        let spot = Rect::new(
            row.x + thin,
            row.y + thin,
            row.width - 2.0 * thin,
            row.height - thin - edge_below,
        );
        let above = if is_first { 0.0 } else { radius };
        let below = if is_last { 0.0 } else { radius };
        let outer = self.on.clip_within(spot);

        self.on.fill(
            Rect {
                y: spot.y - above,
                height: spot.height + above + below,
                ..spot
            },
            marked,
            radius,
        );
        self.on.clip_to(outer);
    }

    pub(super) fn draw_the_heading_of_a_side(&mut self, text: &str, rect: Rect, who: u64) {
        let beside = self.on.of(BESIDE_A_HEADING);
        let within = Rect::new(
            rect.x + beside,
            rect.y + above_a_heading(self.on.measure),
            (rect.width - 2.0 * beside).max(1.0),
            line_of_a_heading(self.on.measure),
        );

        self.draw(&Element::label(text), within, who);
    }

    pub(super) fn draw_a_spot(&mut self, spot: &Spot<M>, rect: Rect, who: u64) {
        let deed = self.deed_of(spot.means.as_ref(), spot.menu.as_ref());
        let whole = Rect {
            height: tall_of_a_spot(spot, self.on.measure).min(rect.height),
            ..rect
        };
        let has_a_track_below =
            spot.full.is_some() && !is_a_sign_alone(rect.width, self.on.measure);
        let lower = if has_a_track_below {
            self.on.of(LOWER_ABOVE_A_TRACK)
        } else {
            0.0
        };
        let row = Rect {
            y: rect.y + lower,
            height: self
                .on
                .of(ROW)
                .max(line_height(Size::Plain, self.on.measure))
                .min(rect.height),
            ..rect
        };

        if spot.is_chosen {
            self.chosen_spots.push(who);
        }

        if self.is_seen(rect) {
            let wear = *self.on.wear;
            let radius = self.on.of(RADIUS);
            let can_be_pressed = !matches!(deed, Deed::Nothing);
            let entry = named((who, &spot.text));
            let chosen = mixed(self.behind, wear.accent, 0.2);

            let rest = if spot.is_chosen { chosen } else { self.behind };

            let behind = if spot.is_chosen && self.has_one_mark() {
                self.mark_if_chosen(entry, (whole, chosen, radius), true);
                self.outline_if_marked(who, whole, radius);
                chosen
            } else {
                if spot.is_chosen {
                    self.on.fill(whole, chosen, radius);
                }

                let behind = self.light(who, whole, (rest, rest), radius, can_be_pressed);

                self.mark_if_chosen(entry, (whole, chosen, radius), spot.is_chosen);
                behind
            };

            let aside = self.on.of(ASIDE);
            let side = self.on.of(SIGN);

            let is_alone = is_a_sign_alone(row.width, self.on.measure);

            let sign = Rect {
                x: if is_alone {
                    row.centered(side, side).x
                } else {
                    row.x + aside
                },
                width: side,
                ..if is_alone { row } else { whole }
            };
            let ink = if spot.is_chosen {
                wear.accent_ink
            } else {
                mixed(wear.text, wear.faint, 0.3)
            };

            self.on.icon_within(sign, SIGN, spot.icon, ink, behind);

            let left = if is_alone {
                row.x + aside - self.on.of(BESIDE_A_SMALL_TRACK)
            } else {
                sign.right() + self.on.of(AFTER_THE_SIGN)
            };
            let right = if is_alone {
                left
            } else if spot.end.is_some() {
                row.right() - row.height
            } else {
                row.right() - aside
            };
            let is_almost_full = spot.full.is_some_and(|full| full > ALMOST_FULL);

            let right = if spot.told.is_empty() || is_alone {
                right
            } else {
                let ink = if is_almost_full {
                    wear.warning
                } else if spot.is_chosen {
                    wear.accent_ink
                } else {
                    wear.faint
                };

                let wide = self.on.measure.width_in(Size::Small, &spot.told).ceil();
                let told = Rect {
                    x: left,
                    width: (right - left).max(0.0),
                    ..row
                };

                self.on
                    .right(told, &spot.told, Ink::of(ink, behind).small());
                right - wide - self.on.of(BEFORE_THE_TEXT)
            };

            let text = Rect {
                x: left,
                width: (right - left).max(0.0),
                ..row
            };

            if !is_alone {
                let ink = if spot.is_chosen {
                    wear.accent_ink
                } else {
                    self.colour_of(spot.tone)
                };

                self.on.left(text, &spot.text, Ink::of(ink, behind));
            }

            if let Some(full) = spot.full {
                let thick = self.on.of(FULL);
                let track = Rect::new(
                    left,
                    whole.bottom() - self.on.of(BELOW_THE_TRACK) - thick,
                    if is_alone {
                        row.width - 2.0 * (left - row.x)
                    } else {
                        (row.right() - aside - left).max(0.0)
                    },
                    thick,
                );

                let taken = Rect {
                    width: (track.width * full.clamp(0.0, 1.0)).max(thick),
                    ..track
                };
                let ink = if is_almost_full {
                    wear.warning
                } else {
                    mixed(behind, wear.text, 0.5)
                };

                self.on
                    .fill(track, mixed(behind, wear.text, 0.14), thick / 2.0);

                if let Some(soon) = spot.soon {
                    let soon = Rect {
                        width: (track.width * soon.clamp(0.0, 1.0)).max(thick),
                        ..track
                    };

                    self.on.fill(soon, wear.accent, thick / 2.0);
                }

                self.on.fill(taken, ink, thick / 2.0);
            }

            self.ring(who, whole);
        }

        let is_an_entry = self.is_in_the_side_bar;

        if is_an_entry {
            self.open_group(whole, || {
                Node::of(named((who, "entry")), Role::ListItem).in_state(State::Selectable)
            });
        }

        self.call(who, || {
            let label = if is_an_entry {
                Label::of(Role::ListItem, spot.text.as_str())
            } else {
                Label::named(spot.text.as_str())
            };

            label.about(spot.told.as_str()).chosen(spot.is_chosen)
        });
        self.target(who, whole, deed, spot.menu.clone());

        if !spot.text.is_empty()
            && self.on.measure.width_of(&spot.text) > row.width - self.on.of(32.0)
            && let Some(target) = self.targets.last_mut()
            && target.told.is_none()
        {
            target.told = Some(spot.text.clone());
        }

        if let Some((icon, means)) = spot
            .end
            .as_ref()
            .filter(|_| !is_a_sign_alone(rect.width, self.on.measure))
        {
            let who = named((who, "end"));
            let at = Rect {
                x: row.right() - row.height,
                width: row.height,
                ..row
            };
            let is_pointed = self.is_pointed(at);
            let wear = *self.on.wear;

            let ink = if is_pointed { wear.text } else { wear.faint };
            let (side, radius) = (self.on.of(AROUND_THE_END), self.on.of(RADIUS));
            let over = mixed(self.behind, wear.text, OVER_THE_ROW);

            let ground = self.light(
                who,
                at.centered(side, side),
                (self.behind, over),
                radius,
                true,
            );

            self.on.icon_within(at, ICON, *icon, ink, ground);
            self.call(who, || {
                Label::named(name_of_a_sign(*icon)).about(spot.text.as_str())
            });
            self.target(who, at, Deed::Say(means.clone()), None);
            self.ring(who, at);
        }

        if is_an_entry {
            self.close_group();
        }
    }

    pub(super) fn draw_what_is_shown(&mut self, shown: &Shown<M>, rect: Rect, who: u64) {
        let deed = self.deed_of(shown.means.as_ref(), shown.menu.as_ref());
        let picture = Rect {
            height: self.on.of(shown.tall),
            ..rect
        };

        if self.is_seen(rect) {
            let wear = *self.on.wear;
            let radius = self.on.of(RADIUS + 3.0);
            let thick = self.on.of(2.0);
            let corner = self.on.of(4.0);
            let raised = ground_of_a_card(&wear);

            let (edge, line) = if shown.is_chosen {
                (wear.accent, thick)
            } else {
                (wear.raised, self.on.thin())
            };
            let inner = picture.inset(line);
            let outer = self.on.clip_within(inner);

            if !shown.is_open {
                self.on.fill(picture, raised, radius);
            }

            (shown.draw)(inner, self.on);
            self.light_a_picture(
                who,
                (inner, rect),
                (wear.text, 0.0),
                !matches!(deed, Deed::Nothing),
            );
            self.on.clip_to(outer);
            self.on
                .border(picture.inset(-corner), self.behind, radius + corner, corner);
            self.on.border(picture, edge, radius, line);
            self.outline_if_marked(who, picture, radius);

            if !shown.name.is_empty() {
                let below = Rect::new(
                    rect.x,
                    picture.bottom() + self.on.of(BEFORE_THE_TEXT),
                    rect.width,
                    line_height(Size::Small, self.on.measure),
                );
                let ink = if shown.is_chosen {
                    wear.text
                } else {
                    wear.faint
                };

                self.on.middle(
                    below,
                    &shown.name,
                    Ink::of(ink, self.behind).small().bold_if(shown.is_chosen),
                );
            }

            self.ring(who, picture);
        }

        self.call(who, || {
            Label::named(shown.name.as_str()).chosen(shown.is_chosen)
        });
        self.target(who, rect, deed, shown.menu.clone());
    }

    pub(super) fn light_a_picture(
        &mut self,
        who: u64,
        (at, reached): (Rect, Rect),
        (ink, radius): (Rgb, f32),
        can_be_pressed: bool,
    ) {
        const POINTED: f32 = 0.1;
        const HELD: f32 = 0.1;

        let touch = if can_be_pressed {
            self.touch_of(who, reached)
        } else {
            Touch::Rest
        };

        let lights = [
            ("lit picture", POINTED, touch != Touch::Rest),
            ("held picture", HELD, touch == Touch::Held),
        ];

        for (part, seen_by, is_on) in lights {
            self.on.moving(Moving::Glow {
                who: named((part, who)),
                rect: at,
                tint: Tint::solid(ink).faded(seen_by),
                radius,
                is_on,
            });
        }
    }

    pub(super) fn draw_several(&mut self, options: &[(String, bool, M)], rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let style = Style {
            ground: self.behind,
            inset: wear.lifted,
            ..Style::of(&wear, self.on.measure)
        };
        let (per_line, _) = lines_of_several(options, rect.width, self.on.measure);
        let lines = options.len().div_ceil(per_line).max(1);
        let tall = rect.height / lines as f32;

        for (line, of_the_line) in options.chunks(per_line).enumerate() {
            let along = Rect {
                y: (rect.y + tall * line as f32).round(),
                width: (rect.width * of_the_line.len() as f32 / per_line as f32).round(),
                height: tall.round(),
                ..rect
            };
            let track = ChoiceBar::below(along, &style, self.on);
            let parts = options_in(of_the_line.len(), along);

            for (place, ((name, is_chosen, means), part)) in
                of_the_line.iter().zip(parts).enumerate()
            {
                let who = named((who, line * per_line + place));
                let is_pointed = self.is_pointed(part);
                let (rest, ink) = match (is_chosen, is_pointed) {
                    (true, _) => (
                        track.tint,
                        wear.readable(wear.accent_ink, wear.text, track.tint),
                    ),

                    (false, true) => (track.colour, wear.text),
                    (false, false) => (track.colour, wear.faint),
                };
                let marked = track.marked(part);

                if *is_chosen {
                    self.on.fill(marked, rest, track.radius);
                }

                let touch = self.touch_of_a_part(who, part);
                let over = mixed(rest, wear.text, OVER_THE_ROW);

                let behind = self.light_a_part((who, 0), marked, (rest, over), track.radius, touch);

                self.on.middle(part, name, Ink::of(ink, behind).small());
                self.ring(who, part);
                self.call(who, || {
                    Label::of(Role::CheckBox, name.as_str()).turned(*is_chosen)
                });
                self.target(who, part, Deed::Say(means.clone()), None);
            }
        }
    }

    pub(super) fn draw_what_drops(
        &mut self,
        (lead, text): (Lead<'_>, &str),
        is_quiet: bool,
        rect: Rect,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let aside = self.on.of(ASIDE);
        let side = self.on.of(CHEVRON);
        let is_a_well = self.lies_in_a_card() && !is_quiet;
        let over = mixed(self.behind, wear.text, OVER_THE_ROW);

        let rest = match (is_quiet, is_a_well) {
            (true, _) if self.opened == Some(who) => over,
            (true, _) => self.behind,
            (false, true) => wear.ground,
            (false, false) => wear.lifted,
        };
        let lit = mixed(rest, wear.text, 0.07);

        if rest != self.behind {
            self.on.fill(rect, rest, radius);
        }

        let behind = self.light(who, rect, (rest, lit), radius, true);

        if is_a_well {
            let thin = self.on.thin();

            self.on.border(rect, wear.line, radius, thin);
        }

        let mark = Rect {
            x: rect.right() - aside - side,
            width: side,
            ..rect
        };

        self.on
            .icon_within(mark, CHEVRON, Icon::Down, wear.faint, behind);

        let mut left = rect.x + aside;

        match lead {
            Lead::Nothing => {}

            Lead::Dot(colour) => {
                let side = self.on.of(DOT);
                let within = Rect {
                    x: left,
                    width: side,
                    ..rect
                };

                self.on.dot(within, DOT, colour);
                left += side + self.on.of(AFTER_THE_DOT);
            }

            Lead::Drawn(pen) => {
                let side = self.on.of(super::LEAD);
                let top = (rect.y + (rect.height - side) / 2.0).round();

                pen(Rect::new(left, top, side, side), self.on);
                left += side + self.on.of(super::AFTER_THE_LEAD);
            }
        }

        let words = Rect {
            x: left,
            width: (mark.x - left - self.on.of(BEFORE_THE_CHEVRON)).max(0.0),
            ..rect
        };

        self.on.left(words, text, Ink::of(wear.text, behind));
        self.tells_if_cut(named((who, "drop")), words, Size::Plain, false, text);
    }
}

pub fn wide_of_what_drops(text: &str, lead: f32, measure: &Measure) -> f32 {
    let around = measure.of(2.0 * super::ASIDE + BEFORE_THE_CHEVRON + CHEVRON);

    (measure.width_of(text) + around + lead)
        .min(measure.of(super::WIDEST_DROP))
        .ceil()
}

fn tall_of_a_row<M>(element: &Element<M>, spacing: Spacing, width: f32, measure: &Measure) -> f32 {
    const AROUND_TWO_LINES: f32 = 7.0;
    const AROUND_LARGE_LETTERS: f32 = 6.0;
    const TWO_LINES: f32 = 48.0;
    const CLOSER: f32 = 2.0;

    if spacing.lies == RowsLie::InACard {
        let inner = tall(element, width, measure);

        let tall = match element.bare() {
            _ if is_told_by_a_setting(element, |about, _| !about.is_empty()) => {
                let spare = measure.of(TWO_LINES) - tall_of_its_letters(element, measure);

                inner - measure.of(CLOSER)
                    + (2.0 * measure.of(AROUND_LARGE_LETTERS) - spare).max(0.0)
            }

            _ if is_told_by_a_setting(element, |about, control| {
                about.is_empty() && matches!(control, Setting::Offers(_))
            }) =>
            {
                measure.of(super::ROW).max(measure.plain.height)
            }

            Element::Several(_, all) if all.iter().any(tells_two_lines) => {
                inner + 2.0 * measure.of(AROUND_TWO_LINES)
            }

            _ => inner,
        };

        return tall.max(measure.of(spacing.least)).round();
    }

    (tall(element, width, measure) + 2.0 * measure.of(spacing.above))
        .max(measure.of(spacing.least))
        .round()
}

fn begins_with_a_heading<M>(element: &Element<M>) -> bool {
    match element.bare() {
        Element::HeadingOfASide(_) => true,
        Element::Scrolled(_, inner) => begins_with_a_heading(inner),
        Element::Several(_, all) => all.first().is_some_and(begins_with_a_heading),
        _ => false,
    }
}

const fn tall_within(inner: f32, around: f32) -> f32 {
    (inner + 2.0 * around).round()
}

fn line_of_a_heading(measure: &Measure) -> f32 {
    const USUAL: f32 = 16.0;

    measure.of(USUAL).max(measure.small.height.ceil())
}

fn above_a_heading(measure: &Measure) -> f32 {
    (measure.of(MIDDLE_OF_A_HEADING) - line_of_a_heading(measure) / 2.0).max(0.0)
}

pub fn tall_of_a_heading_of_a_side(measure: &Measure) -> f32 {
    above_a_heading(measure) + line_of_a_heading(measure) + measure.of(BELOW_A_HEADING)
}

fn name_of_a_row<M>(element: &Element<M>) -> Option<&str> {
    match element.bare() {
        Element::Area(area) => name_of_a_row(&area.inner),

        Element::Setting { name, .. } | Element::Offering { name, .. } => {
            Some(name.as_str()).filter(|name| !name.is_empty())
        }

        _ => None,
    }
}

fn names_said_twice<M>(all: &[Element<M>]) -> HashSet<&str> {
    let mut seen = HashSet::with_capacity(all.len());

    all.iter()
        .filter_map(name_of_a_row)
        .filter(|name| !seen.insert(*name))
        .collect()
}

fn is_a_fact<M>(element: &Element<M>) -> bool {
    matches!(
        element.bare(),
        Element::Setting {
            control: Setting::Said(_),
            ..
        }
    )
}

fn is_told_by_a_setting<M>(
    element: &Element<M>,
    is_so: impl Fn(&str, &Setting<M>) -> bool + Copy,
) -> bool {
    match element.bare() {
        Element::Setting { about, control, .. } => is_so(about, control),
        Element::Several(_, all) => all.iter().any(|one| is_told_by_a_setting(one, is_so)),
        _ => false,
    }
}

fn tells_two_lines<M>(element: &Element<M>) -> bool {
    match element.bare() {
        Element::Words(words) => !words.about.is_empty(),
        Element::Several(_, all) => all.iter().any(tells_two_lines),
        _ => false,
    }
}

fn says_only_its_name<M>(element: &Element<M>) -> bool {
    match element.bare() {
        Element::Area(area) => says_only_its_name(&area.inner),
        Element::Setting { about, .. } => about.is_empty(),
        _ => false,
    }
}

pub fn tall_of_rows<M>(all: &[Element<M>], spacing: Spacing, width: f32, measure: &Measure) -> f32 {
    let rows: f32 = all
        .iter()
        .map(|element| {
            let beside = beside_a_row(element, spacing, measure);
            let within = (width - 2.0 * beside).max(1.0);

            tall_of_a_row(element, spacing, within, measure)
        })
        .sum();

    rows + 2.0 * measure.of(spacing.around)
}

fn beside_a_row<M>(element: &Element<M>, spacing: Spacing, measure: &Measure) -> f32 {
    if spacing.lies == RowsLie::InACard && brings_its_own_room(element) {
        measure.of(spacing.around)
    } else {
        measure.of(BESIDE_A_ROW)
    }
}

fn brings_its_own_room<M>(element: &Element<M>) -> bool {
    match element {
        Element::Called(_, inner)
        | Element::Told(_, inner)
        | Element::Raises(_, inner)
        | Element::Sought(_, inner)
        | Element::Shuffled(.., inner) => brings_its_own_room(inner),

        Element::Around(room, _) => room.before >= BESIDE,
        Element::Area(area) if area.is_chosen => brings_its_own_room(&area.inner),

        Element::Area(area) => {
            matches!(
                area.ground,
                Ground::Opened | Ground::Folded | Ground::Unfolded
            ) || matches!(&area.inner, Element::Around(..))
        }

        _ => false,
    }
}

fn is_a_sign_alone(width: f32, measure: &Measure) -> bool {
    width < measure.of(WIDEST_SIGN_ALONE)
}

pub fn tall_of_a_spot<M>(spot: &Spot<M>, measure: &Measure) -> f32 {
    let below = spot.full.map_or(0.0, |_| measure.of(BELOW_A_SPOT));

    measure.of(ROW).max(line_height(Size::Plain, measure)) + below
}

pub fn tall_of_what_is_shown<M>(shown: &Shown<M>, measure: &Measure) -> f32 {
    let name = if shown.name.is_empty() {
        0.0
    } else {
        measure.of(BEFORE_THE_TEXT) + line_height(Size::Small, measure)
    };

    measure.of(shown.tall) + name
}
