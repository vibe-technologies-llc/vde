use vde_aloud::Role;
use vde_core::Rgb;
use vde_widgets::{
    Along, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Size, Tint, Touch, Wear,
    draw_a_switch_on, light_around_a_knob, mixed,
};
use vde_words::{common, numbers};

use super::{
    Deed, GIVES_WAY_FOR, OVER_THE_MAIN_ONE, Pen, heard::name_of_a_sign, line_height, named, tall,
    wide,
};
use crate::{
    element::{Element, Tone},
    heard::Label,
    quick::{
        Beside, Blank, Chip, Heed, Lead, Mark, Password, Quick, Row, RowEnd, Seek, Slider, Square,
        Switch, Title, Unlock,
    },
    soft_graph, words,
};

const BETWEEN_PAIRS: f32 = 8.0;
const BOXED: f32 = 10.0;
const BETWEEN_SQUARES: f32 = 2.0;
const FOOT: f32 = 42.0;
const TOGGLE: f32 = 54.0;
const DOT: f32 = 30.0;
const DEEPER: f32 = 22.0;
const LEVEL: f32 = 34.0;
const SEEK: f32 = 18.0;
const ROW_OF_ONE: f32 = 34.0;
const TEXT_OF_A_ROW: f32 = 35.0;
const ROW_OF_TWO: f32 = 46.0;
const TITLE: f32 = 34.0;
const HEADING: f32 = 28.0;
const CHIP: f32 = 28.0;
const HEED: f32 = 34.0;
const KEY: (f32, f32) = (30.0, 34.0);
const PASSWORD: f32 = 34.0;
const SQUARE: f32 = 28.0;
const CURVE: (f32, f32) = (54.0, 28.0);
const SWITCH: (f32, f32) = (32.0, 18.0);
const BLANK_SIGN: f32 = 30.0;
const RADIUS: f32 = 8.0;
const WORKING_IN_A_TILE: f32 = 16.0;
const MOST_LINES_CENTRED: usize = 6;

#[derive(Clone, Copy)]
struct Paints {
    hover: Rgb,
    press: Rgb,
    chosen: Rgb,
    warned: Rgb,
    soft: Rgb,
}

impl Paints {
    fn of(wear: &Wear) -> Self {
        Self {
            hover: mixed(wear.raised, wear.text, 0.05),
            press: mixed(wear.raised, wear.text, 0.13),
            chosen: mixed(wear.ground, wear.accent, 0.2),
            warned: mixed(wear.ground, wear.warning, 0.13),
            soft: mixed(wear.faint, wear.text, 0.6),
        }
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_quick(&mut self, quick: &Quick<M>, rect: Rect, who: u64) {
        match quick {
            Quick::Pairs(all) => self.draw_the_pairs(all, rect, who),
            Quick::Rounded(radius, inner) => self.draw_what_is_rounded(*radius, inner, rect, who),
            Quick::Squares(side, all) => self.draw_the_squares(*side, all, rect, who),
            Quick::Boxed(inner) => self.draw_what_is_boxed(inner, BOXED, rect, who),
            Quick::Opened(inner) => self.draw_what_is_boxed(inner, 0.0, rect, who),
            Quick::Footed(inner) => self.draw_the_foot(inner, rect, who),

            Quick::Arriving(name, place, inner) => {
                let is_pushed = self.look.pages_come_from > 0.0;
                let fills_the_card = rect.width + self.on.of(FOOT) > self.view.width;
                let within = if fills_the_card {
                    self.view
                } else {
                    rect.shared_with(&self.view)
                };
                let side = self.side_it_comes_from(who, (*place, named(name)));

                let aside = if is_pushed {
                    side.share() * within.width
                } else {
                    0.0
                };
                let outer = self.on.clip_within(within);

                self.on.come(Coming {
                    is_there_with_what_holds_it: true,
                    takes_the_place_of_another: !is_pushed,
                    ..Coming::from(Entrance::Page(named(("arriving", name))), (aside, 0.0))
                });
                self.draw(inner, rect, named((who, name)));
                self.on.entered();
                self.on.clip_to(outer);
            }

            Quick::Switch(toggle) => self.draw_a_switch(toggle, rect, who),
            Quick::Slider(level) => self.draw_a_slider(level, rect, who),
            Quick::Seek(seek) => self.draw_a_seek(seek, rect, who),
            Quick::Row(row) => self.draw_a_row(row, rect, who),
            Quick::Title(title) => self.draw_a_title(title, rect, who),
            Quick::Heading(text, end) => self.draw_a_heading(text, end, rect),
            Quick::Chip(chip) => self.draw_a_chip(chip, rect, who),
            Quick::Heed(heed) => self.draw_a_heed(heed, rect, who),
            Quick::Blank(blank) => self.draw_a_blank(blank, rect),
            Quick::Digits(digits) => self.draw_the_digits(digits, rect),
            Quick::Centred(text) => self.draw_what_is_centred(text, rect),
            Quick::Password(password) => self.draw_a_password(password, rect, who),
            Quick::Unlock(unlock) => self.draw_an_unlock(unlock, rect, who),
        }
    }

    fn draw_the_pairs(&mut self, all: &[Element<M>], rect: Rect, who: u64) {
        let between = self.on.of(BETWEEN_PAIRS);
        let width = ((rect.width - between) / 2.0).floor();
        let mut top = rect.y;

        for (row, pair) in all.chunks(2).enumerate() {
            let height = pair
                .iter()
                .map(|element| tall(element, width, self.on.measure))
                .fold(0.0, f32::max);

            for (place, element) in pair.iter().enumerate() {
                let at = Rect::new(
                    rect.x + (width + between) * place as f32,
                    top,
                    width,
                    height,
                );

                let moves = self.alone(named(("pair", name_of_one(element))));

                self.on.come(Coming {
                    is_there_with_what_holds_it: true,
                    waits: GIVES_WAY_FOR,
                    ..Coming::from(Entrance::Of(moves), (0.0, 0.0))
                        .at((at.x - rect.x, at.y - rect.y))
                });
                self.draw(element, at, named((who, "pair", row, place)));
                self.on.entered();
            }

            top += height + between;
        }
    }

    fn draw_what_is_rounded(&mut self, radius: f32, inner: &Element<M>, rect: Rect, who: u64) {
        const PAST_THE_CORNERS: f32 = 5.0;

        let (radius, past) = (self.on.of(radius), self.on.of(PAST_THE_CORNERS));
        let behind = self.behind;

        self.draw(inner, rect, named((who, "rounded")));
        self.on
            .border(rect.inset(-past), behind, radius + past, past);
    }

    fn draw_the_squares(&mut self, side: f32, all: &[Square<M>], rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let side_of_one = self.on.of(side);
        let between = self.on.of(BETWEEN_SQUARES);
        let mut left = rect.x;

        for (place, square) in all.iter().enumerate() {
            let who = named((who, "square", place));
            let at = Rect {
                x: left,
                width: side_of_one,
                ..rect
            }
            .centered(side_of_one, side_of_one);
            let ink = if square.means.is_some() {
                wear.text
            } else {
                wear.off
            };

            if let Some(means) = &square.means {
                self.draw_a_square(at, square.icon, side / 2.0, ink, who);
                self.target(who, at, Deed::Say(means.clone()), None);

                if let Some(target) = self.targets.last_mut() {
                    target.told = Some(square.told.clone());
                }

                self.ring(who, at);
            } else {
                let behind = self.behind;

                self.on
                    .icon_within(at, side / 2.0, square.icon, ink, behind);
            }

            left += side_of_one + between;
        }
    }

    fn draw_what_is_boxed(&mut self, inner: &Element<M>, around: f32, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS + 2.0);
        let thin = self.on.thin();
        let behind = std::mem::replace(&mut self.behind, wear.raised);

        self.on.fill(rect, wear.raised, radius);
        self.on.border(rect, wear.line, radius, thin);
        self.draw(inner, rect.inset(self.on.of(around)), named((who, "boxed")));
        self.behind = behind;
    }

    fn draw_the_foot(&mut self, inner: &Element<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let thin = self.on.thin();
        let aside = self.on.of(BETWEEN_PAIRS);
        let line = Rect {
            x: self.view.x,
            width: self.view.width,
            height: thin,
            ..rect
        };
        let tall_within = tall(inner, rect.width, self.on.measure).min(rect.height);

        let within = Rect {
            x: rect.x + aside,
            width: (rect.width - 2.0 * aside).max(0.0),
            y: (rect.y + thin + (rect.height - thin - tall_within) / 2.0).round(),
            height: tall_within,
        };

        self.on.fill(line, wear.line, 0.0);
        self.draw(inner, within, named((who, "foot")));
    }

    fn draw_a_switch(&mut self, toggle: &Switch<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let paints = Paints::of(&wear);
        let radius = self.on.of(RADIUS + 2.0);
        let thin = self.on.thin();
        let deed = self.deed_of(toggle.means.as_ref(), None);
        let deeper = self.on.of(DEEPER);
        let arrow = toggle.deeper.as_ref().map(|_| Rect {
            x: rect.right() - deeper,
            width: deeper,
            ..rect
        });
        let body = Rect {
            width: rect.width - arrow.map_or(0.0, |arrow| arrow.width),
            ..rect
        };

        let touch = if matches!(deed, Deed::Nothing) {
            Touch::Rest
        } else {
            self.touch_of(who, body)
        };
        let is_over_the_arrow = arrow.is_some_and(|arrow| self.is_pointed(arrow));

        let (rest, over) = if toggle.is_on {
            (paints.chosen, mixed(paints.chosen, wear.text, 0.08))
        } else {
            (wear.raised, paints.hover)
        };

        self.on.fill(rect, rest, radius);

        let behind = self.light_a_part((who, 0), rect, (rest, over), radius, touch);

        if !toggle.is_on {
            self.on.border(rect, wear.line, radius, thin);
        }

        let side = self.on.of(DOT);
        let dot = Rect {
            x: rect.x + self.on.of(8.0),
            width: side,
            ..rect
        }
        .centered(side, side);
        let (disc, ink) = if toggle.is_on {
            (wear.accent, wear.on_accent)
        } else {
            (wear.lifted, wear.faint)
        };

        self.on.fill(dot, disc, side / 2.0);

        if toggle.is_working {
            let turns = self.on.of(WORKING_IN_A_TILE);

            self.on.moving(Moving::Orbit {
                rect: dot.centered(turns, turns),
                tint: Tint::solid(ink),
            });
        } else {
            self.on.icon_within(dot, 17.0, toggle.icon, ink, disc);
        }

        let left = dot.right() + self.on.of(7.0);
        let width = (body.right() - self.on.of(1.0) - left).max(0.0);
        let first = line_height(Size::Plain, self.on.measure);
        let second = line_height(Size::Small, self.on.measure);

        let top = (rect.y + (rect.height - first - second) / 2.0).round();
        let about = match (toggle.failed.is_some(), toggle.is_on) {
            (true, _) => wear.danger,
            (false, true) => paints.soft,
            (false, false) => wear.faint,
        };

        self.on.left(
            Rect::new(left, top, width, first),
            &toggle.name,
            Ink::of(wear.text, behind).bold(),
        );
        self.on.left(
            Rect::new(left, top + first, width, second),
            &toggle.about,
            Ink::of(about, behind).small(),
        );
        self.call(who, || {
            Label::of(Role::Switch, toggle.name.as_str())
                .about(toggle.about.as_str())
                .turned(toggle.is_on)
        });
        self.target(who, body, deed, None);

        if let (Some(why), Some(target)) = (&toggle.failed, self.targets.last_mut()) {
            target.told = Some(why.clone());
        }

        self.ring(who, rect);

        if let (Some(arrow), Some(deeper)) = (arrow, &toggle.deeper) {
            let who = named((who, "deeper"));
            let lit = arrow.inset(thin);

            let under = self.light(who, lit, (behind, paints.press), radius - thin, true);

            self.on.fill(
                Rect {
                    width: thin,
                    y: arrow.y + thin,
                    height: arrow.height - 2.0 * thin,
                    ..arrow
                },
                wear.line,
                0.0,
            );

            let ink = if is_over_the_arrow {
                wear.text
            } else {
                wear.faint
            };

            self.on.icon_within(arrow, 13.0, Icon::Right, ink, under);
            self.call(who, || {
                Label::named(toggle.name.as_str()).about(common::open())
            });
            self.target(who, arrow, Deed::Say(deeper.clone()), None);
            self.ring(who, arrow);
        }
    }

    fn draw_a_square(&mut self, at: Rect, icon: Icon, size: f32, ink: Rgb, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let over = mixed(self.behind, wear.text, 0.1);
        let is_held = self.touch_of(who, at) == Touch::Held;

        let behind = self.light(who, at, (self.behind, over), radius, true);

        self.draw_a_sign_that_answers(who, at, (icon, size), (ink, behind), is_held);
    }

    fn draw_a_slider(&mut self, level: &Slider<M>, rect: Rect, who: u64) {
        const NUMBER: f32 = 40.0;
        const NAME: f32 = 62.0;
        const LONG_NAME: f32 = 92.0;
        const PICTURE: f32 = 17.0;

        let wear = *self.on.wear;
        let paints = Paints::of(&wear);
        let square = self.on.of(SQUARE);
        let between = self.on.of(8.0);

        let start = match &level.lead {
            Lead::Press { icon, means, told } => {
                let at = Rect {
                    width: square,
                    ..rect
                }
                .centered(square, square);
                let ink = if level.is_muted {
                    wear.faint
                } else {
                    paints.soft
                };

                if let Some(means) = means {
                    let who = named((who, "lead"));

                    self.draw_a_square(at, *icon, 16.0, ink, who);
                    self.target(who, at, Deed::Say(means.clone()), None);

                    if let Some(target) = self.targets.last_mut() {
                        target.told = Some(told.clone());
                    }

                    self.ring(who, at);
                } else {
                    let behind = self.behind;

                    self.on.icon_within(at, 16.0, *icon, ink, behind);
                }

                at.right()
            }

            Lead::Named {
                icon,
                picture,
                name,
                is_long,
            } => {
                let side = self.on.of(PICTURE);
                let at = Rect {
                    x: rect.x + between,
                    width: side,
                    ..rect
                };
                let behind = self.behind;

                if let Some(picture) = picture {
                    self.on.picture_amid(at, side, picture);
                } else {
                    self.on.icon_within(at, PICTURE, *icon, wear.faint, behind);
                }

                let wide = if *is_long { LONG_NAME } else { NAME };
                let named = Rect {
                    x: at.right() + between,
                    width: self.on.of(wide),
                    ..rect
                };

                self.on.left(named, name, Ink::of(wear.text, behind));
                named.right()
            }
        };

        let after = if level.end.is_some() || level.keeps_room {
            square + self.on.of(4.0)
        } else {
            0.0
        };
        let full = self
            .on
            .measure
            .width_in(Size::Small, &words::percent(numbers().whole(100)));
        let wide = self.on.of(NUMBER).max(full.ceil());

        let number = Rect {
            x: rect.right() - after - wide,
            width: wide,
            ..rect
        };
        let rail_left = start + between;

        let rail = Rect {
            x: rail_left,
            width: (number.x - between - rail_left).max(1.0),
            ..rect
        }
        .centered((number.x - between - rail_left).max(1.0), self.on.of(6.0));
        let behind = self.behind;

        self.draw_a_rail(level, rail, rect, who);
        self.on
            .right(number, &level.said, Ink::of(wear.faint, behind).small());

        if let Some((icon, means, told)) = &level.end {
            let who = named((who, "end"));
            let at = Rect {
                x: rect.right() - square,
                width: square,
                ..rect
            }
            .centered(square, square);

            self.draw_a_square(at, *icon, 13.0, paints.soft, who);
            self.target(who, at, Deed::Say(means.clone()), None);

            if let Some(target) = self.targets.last_mut() {
                target.told = Some(told.clone());
            }

            self.ring(who, at);
        }
    }

    fn draw_a_rail(&mut self, level: &Slider<M>, rail: Rect, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let done = (rail.width * level.number.share()).round();
        let reach = self.on.of(9.0);
        let whole = Rect {
            x: rail.x - reach,
            width: rail.width + 2.0 * reach,
            ..rect
        };
        let is_held = self.look.held == Some(who);

        let is_near = is_held || self.is_pointed(whole);
        let side = self.on.of(if is_near { 18.0 } else { 16.0 });
        let colour = if level.is_muted {
            wear.off
        } else {
            wear.accent
        };
        let knob = Rect::new(
            (rail.x + done - side / 2.0).round(),
            (rail.y + (rail.height - side) / 2.0).round(),
            side,
            side,
        );
        let middle = if is_held { wear.ground } else { colour };
        let round = rail.height / 2.0;

        let touch = self.touch_while_slid(who, whole);

        self.on.fill(rail, wear.lifted, round);
        light_around_a_knob(&level.key, knob, colour, touch, self.on);

        let filled = Rect {
            width: done,
            ..rail
        };
        let edge = knob.inset(self.on.of(1.0).max(1.0));
        let core = knob.inset(self.on.of(3.0));

        for (part, rect, colour, radius) in [
            ("filled", filled, colour, round),
            ("knob", knob, colour, knob.width / 2.0),
            ("edge", edge, wear.ground, edge.width / 2.0),
            ("core", core, middle, core.width / 2.0),
        ] {
            self.on.moving(Moving::Gliding {
                who: Glider::Of(named(("quick", part, &level.key))),
                along: Along::Across,
                rect,
                tint: Tint::solid(colour),
                radius,
                is_held,
            });
        }

        let deed = Deed::Slide {
            number: level.number,
            track: rail,
            slid: level.slid.clone(),
        };

        self.call(who, || {
            let name = match &level.lead {
                Lead::Named { name, .. } => name.as_str(),
                Lead::Press { icon, .. } => name_of_a_sign(*icon),
            };

            Label::named(name).about(level.said.as_str())
        });
        self.target(who, whole, deed, None);
        self.ring(who, whole);
    }

    fn draw_a_seek(&mut self, seek: &Seek<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let behind = self.behind;
        let between = self.on.of(8.0);

        let ink = Ink::of(wear.faint, behind).small();
        let gone = self.on.measure.width_in(Size::Small, &seek.gone).ceil();
        let whole = self.on.measure.width_in(Size::Small, &seek.whole).ceil();
        let left = rect.x + gone + between;

        let width = (rect.right() - whole - between - left).max(1.0);
        let bar = Rect {
            x: left,
            width,
            ..rect
        }
        .centered(width, self.on.of(4.0));
        let round = bar.height / 2.0;

        self.on.left(rect, &seek.gone, ink);
        self.on.right(rect, &seek.whole, ink);
        self.on.fill(bar, wear.lifted, round);
        self.on.fill(
            Rect {
                width: (bar.width * seek.share.clamp(0.0, 1.0) as f32).round(),
                ..bar
            },
            wear.accent,
            round,
        );

        let Some(sought) = &seek.sought else {
            return;
        };
        let side = self.on.of(12.0);
        let knob = Rect::new(
            (bar.x + bar.width * seek.share.clamp(0.0, 1.0) as f32 - side / 2.0).round(),
            (bar.y + (bar.height - side) / 2.0).round(),
            side,
            side,
        );
        let around = Rect {
            x: bar.x - side / 2.0,
            width: bar.width + side,
            ..rect
        };
        let number = vde_widgets::Number {
            value: seek.share.clamp(0.0, 1.0),
            least: 0.0,
            most: 1.0,
            step: 0.005,
            unit: "%",
            is_whole: false,
            is_slid: true,
            is_said_at_the_end: false,
        };

        let touch = self.touch_while_slid(who, around);

        light_around_a_knob(&who.to_string(), knob, wear.text, touch, self.on);
        self.on.fill(knob, wear.text, side / 2.0);

        let deed = Deed::Slide {
            number,
            track: bar,
            slid: sought.clone(),
        };

        self.call(who, || {
            Label::named(words::position()).about(words::named_and_told(&seek.gone, &seek.whole))
        });
        self.target(who, around, deed, None);
        self.ring(who, around);
    }

    fn draw_a_row(&mut self, row: &Row<M>, rect: Rect, who: u64) {
        const SIGN: f32 = 17.0;

        let wear = *self.on.wear;
        let paints = Paints::of(&wear);
        let radius = self.on.of(RADIUS);
        let deed = match &row.end {
            RowEnd::Switch(_, means) | RowEnd::Turning(_, means) => Deed::Say(means.clone()),
            _ => self.deed_of(row.means.as_ref(), row.menu.as_ref()),
        };
        let is_pointed = self.is_pointed(rect);
        let is_reached = self.look.is_led_by_keys
            && [who, named((who, "end"))]
                .iter()
                .any(|who| self.look.focused == Some(*who));

        let (rest, over) = if row.is_chosen {
            (paints.chosen, mixed(paints.chosen, wear.text, 0.08))
        } else {
            (self.behind, paints.hover)
        };

        if row.is_chosen {
            self.on.fill(rect, paints.chosen, radius);
        }

        let behind = self.light(
            who,
            rect,
            (rest, over),
            radius,
            !matches!(deed, Deed::Nothing),
        );

        self.ring(who, rect);
        self.call(who, || label_of_a_row(row));
        self.target(who, rect, deed, row.menu.clone());

        let aside = self.on.of(8.0);
        let between = self.on.of(10.0);
        let mut left = rect.x + aside;

        match &row.lead {
            Some(Mark::Icon(icon) | Mark::IconIn(icon, _)) => {
                let side = self.on.of(match row.lead {
                    Some(Mark::IconIn(_, wide)) => wide,
                    _ => SIGN,
                });
                let at = Rect {
                    x: left,
                    width: side,
                    ..rect
                };
                let ink = if row.is_chosen {
                    wear.accent_ink
                } else {
                    paints.soft
                };

                self.on.icon_within(at, SIGN, *icon, ink, behind);
                left = at.right() + between;
            }

            Some(Mark::Picture(picture, side)) => {
                let side = self.on.of(*side);
                let at = Rect {
                    x: left,
                    width: side,
                    ..rect
                };

                self.on.picture_amid(at, side, picture);
                left = at.right() + between;
            }

            None => {}
        }

        let right = self.draw_the_row_end(row, rect, behind, (who, is_pointed || is_reached));
        let width = (right - left).max(0.0);
        let ink = Ink::of(wear.text, behind);

        if row.about.is_empty() {
            let line = Rect {
                x: left,
                width,
                ..rect
            };

            self.on.left(line, &row.name, ink);
            return;
        }

        let first = line_height(Size::Plain, self.on.measure);
        let second = line_height(Size::Small, self.on.measure);

        let top = (rect.y + (rect.height - first - second) / 2.0).round();
        let about = match row.about_tone {
            Tone::Faint if row.is_chosen => paints.soft,
            tone => self.colour_of(tone),
        };

        self.on
            .left(Rect::new(left, top, width, first), &row.name, ink);
        self.on.left(
            Rect::new(left, top + first, width, second),
            &row.about,
            Ink::of(about, behind).small(),
        );
    }

    fn draw_the_row_end(
        &mut self,
        row: &Row<M>,
        rect: Rect,
        behind: Rgb,
        (who, is_near): (u64, bool),
    ) -> f32 {
        let wear = *self.on.wear;
        let paints = Paints::of(&wear);
        let edge = rect.right() - self.on.of(8.0);
        let between = self.on.of(8.0);
        let faint = if row.is_chosen {
            wear.accent_ink
        } else {
            wear.faint
        };
        let at_the_edge = |width: f32, height: f32| {
            Rect {
                x: edge - width,
                width,
                ..rect
            }
            .centered(width, height)
        };

        match &row.end {
            RowEnd::Nothing => edge,

            RowEnd::Icon(icon) => {
                let side = self.on.of(15.0);
                let at = at_the_edge(side, side);

                self.on.icon_within(at, 15.0, *icon, faint, behind);
                at.x - between
            }

            RowEnd::Told(text) => {
                let room = Rect {
                    x: rect.x + rect.width * 0.35,
                    width: (edge - rect.x - rect.width * 0.35).max(0.0),
                    ..rect
                };

                edge - self.on.right(room, text, Ink::of(faint, behind).small()) - between
            }

            RowEnd::Into { told, is_unfolded } => {
                let side = self.on.of(12.0);
                let at = at_the_edge(side, side);
                let icon = if *is_unfolded {
                    Icon::Down
                } else {
                    Icon::Right
                };
                let room = Rect {
                    x: rect.x + rect.width * 0.35,
                    width: (at.x - self.on.of(4.0) - rect.x - rect.width * 0.35).max(0.0),
                    ..rect
                };
                let written = self.on.right(room, told, Ink::of(faint, behind).small());

                self.on.icon_within(at, 12.0, icon, faint, behind);
                at.x - self.on.of(4.0) - written - between
            }

            RowEnd::Charge(share) => {
                let text = words::percent(numbers().whole(u64::from(*share)));
                let room = Rect {
                    x: rect.x,
                    width: edge - rect.x,
                    ..rect
                };

                let written = self.on.right(room, &text, Ink::of(faint, behind).small());
                let side = self.on.of(14.0);

                let at = Rect {
                    x: edge - written - self.on.of(4.0) - side,
                    width: side,
                    ..rect
                };

                let icon = Icon::of_a_charge(f32::from(*share) / 100.0);

                self.on.icon_within(at, 14.0, icon, faint, behind);
                at.x - between
            }

            RowEnd::Press(text, means) => {
                let who = named((who, "end"));
                let width = self.on.measure.width_in(Size::Small, text).ceil() + self.on.of(20.0);
                let at = at_the_edge(width, self.on.of(24.0));
                let radius = self.on.of(RADIUS);
                let over = mixed(wear.lifted, wear.text, 0.1);

                self.on.fill(at, wear.lifted, radius);

                let under = self.light(who, at, (wear.lifted, over), radius, true);

                self.on
                    .middle(at, text, Ink::of(paints.soft, under).small());
                self.call(who, || Label::named(text.as_str()).about(row.name.as_str()));
                self.target(who, at, Deed::Say(means.clone()), None);
                self.ring(who, at);
                at.x - between
            }

            RowEnd::Play(means) => {
                let who = named((who, "end"));
                let side = self.on.of(SQUARE);
                let at = at_the_edge(side, side);

                self.draw_a_square(at, Icon::Playing, 14.0, paints.soft, who);
                self.call(who, || Label::named(words::play()).about(row.name.as_str()));
                self.target(who, at, Deed::Say(means.clone()), None);
                self.ring(who, at);
                at.x - between
            }

            RowEnd::Working => {
                let side = self.on.of(14.0);
                let at = at_the_edge(side, side);

                self.on.moving(Moving::Orbit {
                    rect: at,
                    tint: Tint::solid(wear.accent),
                });
                at.x - between
            }

            RowEnd::Curve(curve) => {
                let (graph, kept) = &**curve;
                let at = at_the_edge(self.on.of(CURVE.0), self.on.of(CURVE.1));

                soft_graph::draw(graph, at, kept, self.on);
                at.x - between
            }

            RowEnd::Switch(is_on, _) | RowEnd::Turning(is_on, _) => {
                let at = at_the_edge(self.on.of(SWITCH.0), self.on.of(SWITCH.1));

                self.draw_the_switch(who, *is_on, at, rect);

                if matches!(row.end, RowEnd::Turning(..)) {
                    return self.draw_what_works_before(at) - between;
                }

                at.x - between
            }

            RowEnd::More { at_rest, means } => {
                let who = named((who, "end"));
                let side = self.on.of(SQUARE);
                let at = at_the_edge(side, self.on.of(24.0));

                self.call(who, || Label::named(words::more()).about(row.name.as_str()));
                self.target(who, at, Deed::Say(means.clone()), None);

                if is_near {
                    let radius = self.on.of(RADIUS);
                    let over = mixed(wear.lifted, wear.text, 0.1);

                    self.on.fill(at, wear.lifted, radius);

                    let under = self.light(who, at, (wear.lifted, over), radius, true);

                    self.on
                        .icon_within(at, 14.0, Icon::More, paints.soft, under);
                    self.ring(who, at);
                    return at.x - between;
                }

                let room = Rect {
                    x: rect.x + rect.width * 0.35,
                    width: (edge - rect.x - rect.width * 0.35).max(0.0),
                    ..rect
                };

                edge - self.on.right(room, at_rest, Ink::of(faint, behind).small()) - between
            }
        }
    }

    fn draw_a_title(&mut self, title: &Title<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let paints = Paints::of(&wear);
        let behind = self.behind;
        let mut left = rect.x + self.on.of(8.0);

        if let Some(back) = &title.back {
            let who = named((who, "back"));
            let side = self.on.of(SQUARE);
            let at = Rect {
                x: rect.x + self.on.of(2.0),
                width: side,
                ..rect
            }
            .centered(side, side);

            self.draw_a_square(at, Icon::Back, 16.0, paints.soft, who);
            self.target(who, at, Deed::Say(back.clone()), None);

            if let Some(target) = self.targets.last_mut() {
                target.told = Some(words::back().to_owned());
            }

            self.ring(who, at);
            left = rect.x + self.on.of(TEXT_OF_A_ROW);
        }

        let mut right = rect.right() - self.on.of(8.0);

        if let Some((is_on, means)) = &title.turned {
            let who = named((who, "switch"));
            let (width, height) = (self.on.of(SWITCH.0), self.on.of(SWITCH.1));

            let at = Rect {
                x: right - width,
                width,
                ..rect
            }
            .centered(width, height);

            let touch = self.touch_of(who, at);

            let key = format!("title {}", title.name);

            draw_a_switch_on(self.behind, (&key, *is_on), at, touch, self.on);
            self.call(who, || {
                Label::of(Role::Switch, title.name.as_str()).turned(*is_on)
            });
            self.target(who, at, Deed::Say(means.clone()), None);
            self.ring(who, at);
            right = at.x - self.on.of(8.0);

            if let Some(word) = &title.working {
                let sign = self.draw_what_works_before(at);
                let said = Rect {
                    x: left,
                    width: (sign - self.on.of(8.0) - left).max(0.0),
                    ..rect
                };
                let ink = Ink::of(wear.faint, behind).small();

                right = sign - self.on.of(16.0) - self.on.right(said, word, ink);
            }
        }

        let name = Rect {
            x: left,
            width: (right - left).max(0.0),
            ..rect
        };

        self.note_words(name, named((who, "title")), Role::Heading, &title.name);
        self.on
            .left(name, &title.name, Ink::of(wear.text, behind).bold());
    }

    fn draw_a_heading(&mut self, text: &str, end: &Beside, rect: Rect) {
        let wear = *self.on.wear;
        let behind = self.behind;
        let aside = self.on.of(8.0);
        let above = self.on.of(4.0);

        let line = Rect {
            x: rect.x + aside,
            y: rect.y + above,
            width: (rect.width - 2.0 * aside).max(0.0),
            height: (rect.height - above).max(0.0),
        };

        self.on
            .left(line, text, Ink::of(wear.faint, behind).small().bold());

        let heading = named(("heading", text));
        let beside = match end {
            Beside::Told(told, _) => words::named_and_told(text, told),
            Beside::Nothing | Beside::Working => text.to_owned(),
        };

        self.note_words(line, heading, Role::Heading, &beside);

        match end {
            Beside::Nothing => {}

            Beside::Told(told, tone) => {
                let ink = self.colour_of(*tone);

                self.on
                    .right(line, told, Ink::of(ink, behind).small().bold());
            }

            Beside::Working => {
                let side = self.on.of(14.0);
                let at = Rect {
                    x: line.right() - side,
                    width: side,
                    ..line
                }
                .centered(side, side);

                self.on.moving(Moving::Orbit {
                    rect: at,
                    tint: Tint::solid(wear.accent),
                });
            }
        }
    }

    fn draw_a_chip(&mut self, chip: &Chip<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let paints = Paints::of(&wear);
        let radius = self.on.of(RADIUS);
        let deed = self.deed_of(chip.means.as_ref(), None);
        let can_be_pressed = !matches!(deed, Deed::Nothing);

        let rest = if chip.is_flat {
            self.behind
        } else if chip.tone == Tone::Warning {
            paints.warned
        } else {
            wear.lifted
        };
        let over = if chip.is_flat {
            wear.lifted
        } else {
            mixed(rest, wear.text, 0.1)
        };

        let ink = match chip.tone {
            Tone::Plain => paints.soft,
            tone => self.colour_of(tone),
        };

        if rest != self.behind {
            self.on.fill(rect, rest, radius);
        }

        let under = self.light(who, rect, (rest, over), radius, can_be_pressed);

        let between = self.on.of(6.0);
        let mut left = rect.x + self.on.of(if chip.is_flat { 8.0 } else { 10.0 });

        if let Some(icon) = chip.icon {
            let side = self.on.of(16.0);
            let at = Rect {
                x: left,
                width: side,
                ..rect
            };

            self.on.icon_within(at, 16.0, icon, ink, under);
            left = if chip.is_flat {
                rect.x + self.on.of(TEXT_OF_A_ROW)
            } else {
                at.right() + between
            };
        }

        let written = self.on.left(
            Rect {
                x: left,
                width: (rect.right() - left).max(0.0),
                ..rect
            },
            &chip.text,
            Ink::of(ink, under).small(),
        );

        if let Some(icon) = chip.after {
            let at = Rect {
                x: left + written + between,
                width: self.on.of(12.0),
                ..rect
            };

            self.on.icon_within(at, 12.0, icon, ink, under);
        }

        self.call(who, || Label::named(chip.text.as_str()));
        self.target(who, rect, deed, None);
        self.ring(who, rect);
    }

    fn draw_a_heed(&mut self, heed: &Heed<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let paints = Paints::of(&wear);
        let radius = self.on.of(RADIUS + 1.0);
        let side = self.on.of(15.0);
        let icon = Rect {
            x: rect.x + self.on.of(10.0),
            width: side,
            ..rect
        };
        let mut right = rect.right() - self.on.of(6.0);

        self.on.fill(rect, paints.warned, radius);
        self.on
            .icon_within(icon, 15.0, heed.icon, wear.warning, paints.warned);

        if let Some((text, means)) = &heed.press {
            let who = named((who, "press"));
            let width = self.on.measure.width_in(Size::Small, text).ceil() + self.on.of(20.0);
            let at = Rect {
                x: right - width,
                width,
                ..rect
            }
            .centered(width, self.on.of(24.0));
            let over = mixed(wear.lifted, wear.text, 0.1);
            let radius = self.on.of(RADIUS);

            self.on.fill(at, wear.lifted, radius);

            let under = self.light(who, at, (wear.lifted, over), radius, true);

            self.on
                .middle(at, text, Ink::of(paints.soft, under).small());
            self.call(who, || {
                Label::named(text.as_str()).about(heed.text.as_str())
            });
            self.target(who, at, Deed::Say(means.clone()), None);
            self.ring(who, at);
            right = at.x - self.on.of(8.0);
        }

        let left = icon.right() + self.on.of(8.0);
        let line = Rect {
            x: left,
            width: (right - left).max(0.0),
            ..rect
        };

        self.note_words(line, named(("heed", &heed.text)), Role::Label, &heed.text);
        self.on.left(
            line,
            &heed.text,
            Ink::of(wear.warning, paints.warned).small(),
        );
    }

    fn draw_a_blank(&mut self, blank: &Blank, rect: Rect) {
        let wear = *self.on.wear;
        let behind = self.behind;

        self.note_words(
            rect,
            named(("blank", &blank.title)),
            Role::Heading,
            &blank.title,
        );
        self.note_words(
            rect,
            named(("blank", &blank.text)),
            Role::Paragraph,
            &blank.text,
        );

        let side = self.on.of(BLANK_SIGN);
        let mut top = rect.y + self.on.of(14.0);

        let sign = Rect::new(rect.x, top, rect.width, side);

        self.on
            .icon_within(sign, BLANK_SIGN, blank.icon, wear.faint, behind);
        top += side + self.on.of(8.0);

        let title = line_height(Size::Plain, self.on.measure);

        self.on.middle(
            Rect::new(rect.x, top, rect.width, title),
            &blank.title,
            Ink::of(wear.text, behind).bold(),
        );
        top += title + self.on.of(6.0);

        let line = line_height(Size::Small, self.on.measure);

        let across = rect.width - self.on.of(32.0);
        let lines = self.on.measure.wrapped(Size::Small, &blank.text, across, 6);

        for text in &*lines {
            self.on.middle(
                Rect::new(rect.x, top, rect.width, line),
                text,
                Ink::of(wear.faint, behind).small(),
            );
            top += line;
        }
    }

    fn draw_what_is_centred(&mut self, text: &str, rect: Rect) {
        self.note_words(rect, named(("centred", text)), Role::Label, text);

        let wear = *self.on.wear;
        let behind = self.behind;
        let height = line_height(Size::Small, self.on.measure);
        let lines = self
            .on
            .measure
            .wrapped(Size::Small, text, rect.width, MOST_LINES_CENTRED);

        for (place, line) in (0..).zip(&*lines) {
            let row = Rect {
                y: rect.y + height * place as f32,
                height,
                ..rect
            };

            self.on
                .middle(row, line, Ink::of(wear.text, behind).small());
        }
    }

    fn draw_the_digits(&mut self, digits: &str, rect: Rect) {
        self.note_words(rect, named(("digits", digits)), Role::Label, digits);

        let wear = *self.on.wear;
        let (width, height) = (self.on.of(KEY.0), self.on.of(KEY.1));
        let between = self.on.of(5.0);
        let radius = self.on.of(7.0);
        let count = digits.chars().count() as f32;

        let whole = count * width + (count - 1.0).max(0.0) * between;
        let mut left = (rect.x + (rect.width - whole) / 2.0).round();

        for digit in digits.chars() {
            let key = Rect::new(left, rect.y, width, height);
            let edge = Rect {
                y: key.bottom() - self.on.of(2.0),
                height: self.on.of(2.0),
                ..key
            };

            self.on.fill(key, wear.lifted, radius);
            self.on.fill(edge, wear.off, radius.min(edge.height / 2.0));
            self.on.middle(
                key,
                &digit.to_string(),
                Ink::of(wear.text, wear.lifted).sized(Size::Large),
            );
            left += width + between;
        }
    }

    fn draw_a_password(&mut self, password: &Password<M>, rect: Rect, who: u64) {
        const BORDER_OF_WHAT_IS_TYPED_INTO: f32 = 2.0;
        const WHILE_IT_IS_CHECKED: &str = "••••••••••";

        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let thin = self.on.thin();
        let ground = self.ground_of_a_field();
        let typing = &password.typing;
        let field_of = named(("typing", &typing.key));
        let is_focused = self.look.focused == Some(field_of);
        let square = self.on.of(SQUARE);
        let eye = Rect {
            x: rect.right() - self.on.of(4.0) - square,
            width: square,
            ..rect
        }
        .centered(square, square);
        let icon = Rect {
            x: rect.x + self.on.of(10.0),
            width: self.on.of(14.0),
            ..rect
        };

        let left = if typing.icon.is_some() {
            icon.right() + self.on.of(9.0)
        } else {
            icon.x + self.on.of(1.0)
        };

        let ends = if password.show.is_some() {
            eye.x - self.on.of(4.0)
        } else {
            rect.right() - self.on.of(10.0)
        };
        let field = Rect {
            x: left,
            width: (ends - left).max(0.0),
            ..rect
        };
        let edge = if password.is_wrong {
            wear.danger
        } else if is_focused {
            wear.accent_ink
        } else {
            wear.line
        };
        let thick = if password.is_wrong || is_focused {
            self.on.of(BORDER_OF_WHAT_IS_TYPED_INTO)
        } else {
            thin
        };

        self.on.fill(rect, ground, radius);
        self.light_a_field(field_of, rect, ground, radius);
        self.on.border(rect, edge, radius, thick);

        if let Some(sign) = typing.icon {
            self.on.icon_within(icon, 14.0, sign, wear.faint, ground);
        }

        if password.is_busy && typing.text.is_empty() {
            self.on
                .left(field, WHILE_IT_IS_CHECKED, Ink::of(wear.faint, ground));
        } else {
            self.write_secret_in(typing, field, is_focused);
        }

        self.take_what_is_secret(typing, rect, field);

        let Some(show) = &password.show else {
            return;
        };

        let shows = named((who, "eye"));
        let sign = if typing.is_hidden {
            Icon::Eye
        } else {
            Icon::EyeShut
        };
        let behind = std::mem::replace(&mut self.behind, ground);

        let ink = if typing.is_hidden {
            wear.faint
        } else {
            wear.accent_ink
        };

        self.draw_a_square(eye, sign, 15.0, ink, shows);
        self.behind = behind;
        self.target(shows, eye, Deed::Say(show.clone()), None);

        if let Some(target) = self.targets.last_mut() {
            target.told = Some(if typing.is_hidden {
                words::show_the_password().to_owned()
            } else {
                words::hide_the_password().to_owned()
            });
        }

        self.ring(shows, eye);
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    fn draw_an_unlock(&mut self, unlock: &Unlock<M>, rect: Rect, who: u64) {
        const ARROW: f32 = 26.0;
        const SIGN: f32 = 14.0;

        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let thin = self.on.thin();
        let ground = self.ground_of_a_field();
        let typing = &unlock.typing;
        let field_of = named(("typing", &typing.key));
        let is_focused = self.look.focused == Some(field_of);
        let side = self.on.of(ARROW);
        let button = Rect {
            x: rect.right() - self.on.of(4.0) - side,
            width: side,
            ..rect
        }
        .centered(side, side);
        let icon = Rect {
            x: rect.x + self.on.of(10.0),
            width: self.on.of(SIGN),
            ..rect
        };
        let left = icon.right() + self.on.of(9.0);

        let field = Rect {
            x: left,
            width: (button.x - self.on.of(4.0) - left).max(0.0),
            ..rect
        };
        let edge = if unlock.is_wrong {
            wear.danger
        } else if is_focused {
            wear.accent_ink
        } else {
            wear.line
        };

        self.on.fill(rect, ground, radius);
        self.light_a_field(field_of, rect, ground, radius);
        self.on.border(rect, edge, radius, thin);
        self.on
            .icon_within(icon, SIGN, Icon::Lock, wear.faint, ground);
        self.write_secret_in(typing, field, is_focused);
        self.take_what_is_secret(typing, rect, field);

        let press = named((who, "go"));
        let is_ready = typing.entered.is_some() && !typing.text.is_empty();
        let rest = if is_ready { wear.accent } else { ground };
        let over = mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE);
        let ink = if is_ready { wear.on_accent } else { wear.faint };

        let round = self.on.of(6.0);

        self.on.fill(button, rest, round);

        let behind = self.light(press, button, (rest, over), round, is_ready);

        self.on.icon_within(button, SIGN, Icon::Arrow, ink, behind);

        if let Some(entered) = typing.entered.clone().filter(|_| is_ready) {
            let is_reached = self.look.focused == Some(press);

            self.call(press, || {
                Label::named(words::unlock()).untold_unless(is_reached)
            });
            self.target(press, button, Deed::Say(entered), None);
            self.ring(press, button);
        }
    }
}

fn name_of_one<M>(element: &Element<M>) -> &str {
    match element.bare() {
        Element::Quick(quick) => quick.name(),
        _ => "",
    }
}

fn label_of_a_row<M>(row: &Row<M>) -> Label {
    let end = match &row.end {
        RowEnd::Told(told) | RowEnd::Into { told, .. } => told.clone(),
        RowEnd::Charge(share) => words::percent(numbers().whole(u64::from(*share))),
        RowEnd::More { at_rest, .. } => at_rest.clone(),
        _ => String::new(),
    };
    let about: Vec<&str> = [row.about.as_str(), end.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    let label = Label::named(row.name.as_str())
        .about(about.join(", "))
        .chosen(row.is_chosen);

    match row.end {
        RowEnd::Switch(is_on, _) | RowEnd::Turning(is_on, _) => Label {
            role: Some(Role::Switch),
            ..label.turned(is_on)
        },
        _ => label,
    }
}

pub fn wide_of<M>(quick: &Quick<M>, measure: &Measure) -> f32 {
    match quick {
        Quick::Rounded(_, inner) => wide(inner, measure),

        Quick::Squares(side, all) => {
            let between = measure.of(BETWEEN_SQUARES) * all.len().saturating_sub(1) as f32;

            measure.of(*side) * all.len() as f32 + between
        }

        Quick::Arriving(.., inner) => wide(inner, measure),

        Quick::Chip(chip) => {
            let padding = if chip.is_flat { 16.0 } else { 20.0 };
            let before_the_text = if chip.is_flat {
                TEXT_OF_A_ROW - 8.0
            } else {
                22.0
            };
            let icon = chip.icon.map_or(0.0, |_| measure.of(before_the_text));
            let after = chip.after.map_or(0.0, |_| measure.of(18.0));

            measure.width_in(Size::Small, &chip.text).ceil() + icon + after + measure.of(padding)
        }

        _ => f32::MAX,
    }
}

pub fn tall_of<M>(quick: &Quick<M>, width: f32, measure: &Measure) -> f32 {
    let text = measure.plain.height + measure.small.height;

    match quick {
        Quick::Pairs(all) => {
            let between = measure.of(BETWEEN_PAIRS);
            let each = ((width - between) / 2.0).floor();
            let rows = all.chunks(2).map(|pair| {
                pair.iter()
                    .map(|element| tall(element, each, measure))
                    .fold(0.0, f32::max)
            });
            let count = all.len().div_ceil(2);

            rows.sum::<f32>() + between * count.saturating_sub(1) as f32
        }

        Quick::Rounded(_, inner) => tall(inner, width, measure),
        Quick::Squares(side, _) => measure.of(*side),

        Quick::Boxed(inner) => {
            let around = 2.0 * measure.of(BOXED);

            tall(inner, (width - around).max(1.0), measure) + around
        }

        Quick::Footed(_) => measure.of(FOOT),
        Quick::Arriving(.., inner) | Quick::Opened(inner) => tall(inner, width, measure),
        Quick::Switch(_) => measure.of(TOGGLE).max(text + measure.of(14.0)),
        Quick::Slider(_) => measure.of(LEVEL),
        Quick::Seek(_) => measure.of(SEEK).max(measure.small.height),

        Quick::Row(row) if row.about.is_empty() => measure.of(ROW_OF_ONE),
        Quick::Row(_) => measure.of(ROW_OF_TWO).max(text + measure.of(10.0)),

        Quick::Title(_) => measure.of(TITLE),
        Quick::Heading(..) => measure.of(HEADING),
        Quick::Chip(_) => measure.of(CHIP),
        Quick::Heed(_) => measure.of(HEED),

        Quick::Blank(blank) => {
            let lines = measure.wrapped(Size::Small, &blank.text, width - measure.of(32.0), 6);

            measure.of(14.0 + BLANK_SIGN + 8.0 + 6.0 + 14.0)
                + line_height(Size::Plain, measure)
                + line_height(Size::Small, measure) * lines.len() as f32
        }

        Quick::Digits(_) => measure.of(KEY.1),

        Quick::Centred(text) => {
            let lines = measure.wrapped(Size::Small, text, width, MOST_LINES_CENTRED);

            line_height(Size::Small, measure) * lines.len() as f32
        }

        Quick::Password(_) | Quick::Unlock(_) => measure.of(PASSWORD),
    }
}
