use vde_widgets::{Coming, Entrance, Icon, Ink, Measure, Rect, Size, Touch, mixed, named};

use super::{
    AROUND, CHOSEN, COUNT, Fit, HOVER, QUIETER, Run, Segment, among_the_icons, count_within,
    is_of_letters, parted_to_fit, steady_width, tall_of_a_count, tall_of_a_line, wide_of_a_count,
};
use crate::{
    dock::{CarriedSign, DeskTile, Desktops, Half, Lines, Music, Ordered, Running, Small, Told},
    element::{Sign, Tone, Turned},
    heard::{Label, said_and_chord},
    page::{Deed, Pen},
    soft_graph,
};

const COVER: f32 = 24.0;
const BESIDE_A_COVER: f32 = 10.0;
const BUTTON: f32 = 24.0;
const SIGN_OF_A_BUTTON: f32 = 14.0;
const AROUND_A_BUTTON: f32 = 5.0;
const WIDEST_TITLE: f32 = 140.0;
const CURVE: (f32, f32) = (44.0, 24.0);
const BESIDE_A_CURVE: f32 = 9.0;
const AROUND_WHAT_STANDS: f32 = 6.0;
const BETWEEN_WHAT_STANDS: f32 = 3.0;
const BESIDE_THE_MAPS: f32 = 6.0;
const BETWEEN_MAPS: f32 = 5.0;
const ROUND_OF_A_MAP: f32 = 4.0;
const NUMBERED: f32 = 24.0;
const BETWEEN_NUMBERED: f32 = 2.0;
const BESIDE_THE_DATE: f32 = 7.0;
const BESIDE_THE_TIME: f32 = 10.0;
const BEFORE_A_SHARE: f32 = 4.0;
const AFTER_A_SMALL_TEXT: f32 = 6.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_small(&mut self, small: &Small<M>, segment: Segment, run: Run, fit: &Fit) {
        self.come_along(&small.key, run.at(segment), run);
        self.draw_what_a_small_is(small, segment, run, fit);
        self.on.entered();
    }

    pub(super) fn draw_what_a_small_is(
        &mut self,
        small: &Small<M>,
        segment: Segment,
        run: Run,
        fit: &Fit,
    ) {
        let wear = *self.on.wear;
        let sign = &small.sign;
        let who = who_of_a_small(small);
        let (tile, reach) = (run.at(segment), self.reach(segment, run));
        let deed = match small.leaf {
            Some(leaf) => Deed::Raise(leaf),
            None => self.deed_of(sign.means.as_ref(), sign.menu.as_ref()),
        };
        let is_open = small.leaf.is_some() && self.look.raised == small.leaf;
        let can_be_pressed = !matches!(deed, Deed::Nothing);

        let is_pointed = can_be_pressed && self.is_pointed(reach);

        let behind = if can_be_pressed {
            self.light_a_cell(who, tile, reach, is_open, fit)
        } else {
            self.behind
        };
        let ink = match sign.tone {
            Tone::Faint if is_pointed || is_open => wear.text,
            Tone::Plain => mixed(behind, wear.text, QUIETER),
            tone => self.colour_of(tone),
        };
        let around = self.on.of(fit.between_signs / 2.0);

        if let Some(drawn) = &sign.picture {
            self.on.picture_amid(tile, self.on.of(fit.sign), drawn);
        } else if is_of_letters(sign) {
            self.on
                .middle(tile, &sign.text, Ink::of(ink, behind).small().bold());
        } else if run.is_upright || sign.text.is_empty() {
            self.on.icon_within(tile, fit.sign, sign.icon, ink, behind);
        } else {
            let icon = Rect {
                x: tile.x + around,
                width: self.on.of(fit.sign),
                ..tile
            };
            let left = icon.right() + self.on.of(AFTER_A_SMALL_TEXT);

            self.on.icon_within(icon, fit.sign, sign.icon, ink, behind);
            self.on.left(
                Rect {
                    x: left,
                    width: tile.right() - left,
                    ..tile
                },
                &sign.text,
                Ink::of(ink, behind).small(),
            );
        }

        self.target(who, reach, deed, sign.menu.clone());
        self.told(&small.told);

        if let Some(target) = self.targets.last_mut() {
            target.wheeled.clone_from(&sign.wheeled);

            if let Some(order) = &small.order {
                target.among = Some(among_the_icons(run, matches!(order, Ordered::Apart(_))));
                target.shuffled = match order {
                    Ordered::Taken(said) | Ordered::Apart(said) => Some(said.clone()),
                    Ordered::Passed => None,
                };
            }
        }

        self.ring_in(who, tile, self.on.of(fit.round));
    }

    pub(super) fn draw_what_runs(
        &mut self,
        running: &Running<M>,
        segment: Segment,
        run: Run,
        fit: &Fit,
    ) {
        const PAST_ITS_ENDS: f32 = 2.0;

        let wear = *self.on.wear;
        let who = named(("running", &running.key));
        let (cell, reach) = (run.at(segment), self.reach(segment, run));

        self.come_along(&running.key, cell, run);

        let is_open = self.look.raised == Some(running.leaf);
        let behind = self.light_a_cell(who, cell, reach, is_open, fit);
        let (wide, tall) = self.size_of_a_curve(cell, run);
        let text = Ink::of(wear.text, behind).small();

        let (curve, told) = if run.is_upright {
            let top = cell.y + self.on.of(AROUND_WHAT_STANDS);
            let curve = Rect::new(cell.x + (cell.width - wide) / 2.0, top, wide, tall);

            let below = if running.curve.is_some() {
                curve.bottom() + self.on.of(BETWEEN_WHAT_STANDS)
            } else {
                top
            };

            (
                curve,
                Rect {
                    y: below,
                    height: tall_of_a_line(Size::Small, self.on.measure),
                    ..cell
                },
            )
        } else {
            let curve = Rect::new(
                cell.x + self.on.of(fit.cell),
                cell.y + ((cell.height - tall) / 2.0).round(),
                wide,
                tall,
            );
            let left = if running.curve.is_some() {
                curve.right() + self.on.of(BESIDE_A_CURVE)
            } else {
                curve.x
            };

            (
                curve,
                Rect {
                    x: left,
                    width: (cell.right() - self.on.of(fit.cell) - left).max(0.0),
                    ..cell
                },
            )
        };

        if let Some((graph, kept)) = &running.curve {
            let past = self.on.of(PAST_ITS_ENDS);
            let whole = Rect {
                x: curve.x - past,
                width: curve.width + 2.0 * past,
                ..curve
            };

            soft_graph::draw(graph, whole, kept, self.on);
        }

        if run.is_upright {
            let fits = self.on.measure.width_in(Size::Small, &running.text) <= told.width;
            let shown = if fits {
                running.text.as_str()
            } else {
                running
                    .text
                    .trim_end_matches(|letter: char| !letter.is_numeric())
            };

            self.on.middle(told, shown, text);
        } else {
            self.on.left(told, &running.text, text);
        }

        self.target(who, reach, Deed::Raise(running.leaf), running.menu.clone());
        self.told(&running.told);
        self.ring_in(who, cell, self.on.of(fit.round));
        self.on.entered();
    }

    fn size_of_a_curve(&self, cell: Rect, run: Run) -> (f32, f32) {
        let wide = self.on.of(CURVE.0);

        (
            if run.is_upright {
                wide.min(cell.width - self.on.thin() * 2.0)
            } else {
                wide
            },
            self.on.of(CURVE.1),
        )
    }

    pub(super) fn draw_the_music(
        &mut self,
        music: &Music<M>,
        segment: Segment,
        run: Run,
        fit: &Fit,
    ) {
        self.come_along("music", run.at(segment), run);
        self.draw_what_the_music_is(music, segment, run, fit);
        self.on.entered();
    }

    pub(super) fn draw_what_the_music_is(
        &mut self,
        music: &Music<M>,
        segment: Segment,
        run: Run,
        fit: &Fit,
    ) {
        const ROUND_OF_A_COVER: f32 = 5.0;
        const ROUND_OF_A_BUTTON: f32 = 6.0;

        let wear = *self.on.wear;
        let who = who_of_the_music(music);
        let (cell, reach) = (run.at(segment), self.reach(segment, run));
        let is_open = self.look.raised == Some(music.leaf);

        let under = self.light_a_cell(who, cell, reach, is_open, fit);

        self.target(who, reach, Deed::Raise(music.leaf), music.menu.clone());
        self.told(&music.told);

        if let Some(target) = self.targets.last_mut()
            && let Some(said) = &music.carried
        {
            target.among = Some(among_the_icons(run, true));
            target.shuffled = Some(said.clone());
        }

        let side = self.on.of(COVER);
        let cover = if run.is_upright {
            cell.centered(side, side)
        } else {
            Rect {
                x: cell.x + self.on.of(fit.cell),
                width: side,
                ..cell
            }
            .centered(side, side)
        };

        if let Some(drawn) = &music.cover {
            let (round, past) = (self.on.of(ROUND_OF_A_COVER), self.on.of(3.0));

            self.on.picture(cover, drawn);
            self.on
                .border(cover.inset(-past), under, round + past, past);
        } else {
            self.on
                .icon_within(cover, fit.sign, Icon::Music, wear.text, under);
        }

        if run.is_upright {
            self.ring_in(who, cell, self.on.of(fit.round));
            return;
        }

        let mut left = cover.right();

        if let Some(title) = &music.title {
            let wide = wide_of_a_title(title, self.on.measure);

            left += self.on.of(BESIDE_A_COVER);
            self.on.left(
                Rect {
                    x: left,
                    width: wide,
                    ..cell
                },
                title,
                Ink::of(wear.text, under),
            );
            left += wide;
        }

        let button = self.on.of(BUTTON);

        left += self.on.of(AROUND_A_BUTTON);

        for (place, square) in music.buttons.iter().enumerate() {
            let who = named(("music", place));
            let at = Rect {
                x: left,
                width: button,
                ..cell
            }
            .centered(button, button);
            let within = run.within(self.view).at(Segment {
                start: left,
                length: button,
            });

            let touch = if square.means.is_some() {
                self.touch_of(who, within)
            } else {
                Touch::Rest
            };
            let ink = if square.means.is_some() {
                wear.text
            } else {
                wear.dim
            };

            let over = mixed(under, wear.text, HOVER);
            let round = self.on.of(ROUND_OF_A_BUTTON);

            let behind = self.light_a_part((who, place), at, (under, over), round, touch);

            self.on
                .icon_within(at, SIGN_OF_A_BUTTON, square.icon, ink, behind);

            if let Some(means) = &square.means {
                self.target(who, within, Deed::Say(means.clone()), music.menu.clone());
                self.told(&square.told);
                self.ring_in(who, at, round);
            }

            left += button;
        }

        self.ring_in(who, cell, self.on.of(fit.round));
    }

    pub(super) fn draw_the_desks(
        &mut self,
        desks: &Desktops<M>,
        segment: Segment,
        run: Run,
        fit: &Fit,
    ) {
        let cells = desks_in(run.at(segment), desks, run, fit, self.on.measure);

        for (place, (desk, cell)) in desks.all.iter().zip(cells).enumerate() {
            let who = named(("desk", place));
            let reach = run.within(self.view).at(if run.is_upright {
                Segment {
                    start: cell.y,
                    length: cell.height,
                }
            } else {
                Segment {
                    start: cell.x,
                    length: cell.width,
                }
            }
            .wider(self.on.of(between_the_desks(desks) / 2.0)));
            let reach = if desks.are_maps || !run.is_upright {
                reach
            } else {
                cell
            };

            if desks.are_maps {
                self.draw_a_map(who, desk, cell, reach);
            } else {
                self.draw_a_numbered_desk(who, desk, cell, reach);
            }

            self.call(who, || {
                Label::named(desk.name.as_str()).chosen(desk.is_shown)
            });
            self.target(
                who,
                reach,
                Deed::Say(desk.means.clone()),
                desks.menu.clone(),
            );
            self.ring_in(who, cell, self.on.of(ROUND_OF_A_MAP));
        }
    }

    fn draw_a_map(&mut self, who: u64, desk: &DeskTile<M>, map: Rect, reach: Rect) {
        const OF_A_WINDOW: f32 = 0.34;
        const OF_AN_EDGE: f32 = 0.26;
        const WHEN_POINTED: f32 = 0.5;
        const ROUND_OF_A_WINDOW: f32 = 1.0;

        let wear = *self.on.wear;
        let radius = self.on.of(ROUND_OF_A_MAP);
        let is_pointed = self.is_pointed(reach) || self.is_marked(who);
        let chosen = mixed(self.behind, wear.accent, CHOSEN);
        let over = mixed(self.behind, wear.text, HOVER);

        self.on
            .glow(("over a desk", who), map, over, radius, is_pointed);
        self.on
            .glow(("shown desk", who), map, chosen, radius, desk.is_shown);

        let inside = map.inset(self.on.thin());
        let ground = match (desk.is_shown, is_pointed) {
            (true, _) => chosen,
            (false, true) => over,
            (false, false) => self.behind,
        };

        for window in &desk.windows {
            let (left, top) = (
                (inside.x + inside.width * window.left).round(),
                (inside.y + inside.height * window.top).round(),
            );

            let at = Rect::new(
                left,
                top,
                (inside.x + inside.width * (window.left + window.wide)).round() - left,
                (inside.y + inside.height * (window.top + window.tall)).round() - top,
            )
            .shared_with(&inside);
            let least = self.on.thin() * 2.0;

            if at.width < least || at.height < least {
                continue;
            }

            let colour = if window.is_active && desk.is_shown {
                wear.accent
            } else {
                mixed(ground, wear.text, OF_A_WINDOW)
            };
            let round = self.on.of(ROUND_OF_A_WINDOW);
            let thin = self.on.thin();

            self.on
                .fill(at.inset(-thin).shared_with(&inside), ground, round + thin);
            self.on.fill(at, colour, round);
        }

        let edge = match (desk.is_shown, desk.asks_to_be_seen, is_pointed) {
            (true, ..) => wear.accent,
            (false, true, _) => wear.warning,
            (false, false, true) => mixed(self.behind, wear.text, WHEN_POINTED),
            (false, false, false) => mixed(self.behind, wear.text, OF_AN_EDGE),
        };

        self.on.border(map, edge, radius, self.on.thin());
    }

    fn draw_a_numbered_desk(&mut self, who: u64, desk: &DeskTile<M>, cell: Rect, reach: Rect) {
        const HEEDED: f32 = 0.13;
        const ROUND: f32 = 6.0;

        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let touch = self.touch_of(who, reach);
        let (rest, ink) = match (desk.is_shown, desk.asks_to_be_seen) {
            (true, _) => (mixed(self.behind, wear.accent, CHOSEN), wear.accent_ink),
            (false, true) => (mixed(self.behind, wear.warning, HEEDED), wear.warning),
            (false, false) => (self.behind, wear.faint),
        };

        if rest != self.behind {
            self.on.fill(cell, rest, radius);
        }

        let over = mixed(rest, wear.text, HOVER);
        let behind = self.light_a_part((who, 0), cell, (rest, over), radius, touch);

        self.on.middle(
            cell,
            &desk.name,
            Ink::of(ink, behind).small().bold_if(desk.is_shown),
        );
    }

    pub(super) fn draw_a_half(&mut self, half: &Half<M>, segment: Segment, run: Run, fit: &Fit) {
        const ROUND_WHAT_IS_OFFERED: f32 = 2.0;

        let wear = *self.on.wear;
        let who = named(("half", &half.key));
        let (slot, reach) = (run.at(segment), self.reach(segment, run));
        let radius = self.on.of(fit.round);

        let is_offered = self.look.takes_a_card == Some(half.leaf);
        let is_open = self.look.raised == Some(half.leaf) || is_offered;

        self.on.come(Coming {
            is_held: self.is_held_in_place(),
            ..Coming::from(Entrance::Of(who), (0.0, 0.0)).at((slot.x, slot.y - self.lies_from))
        });

        let behind = self.light_a_cell(who, slot, reach, is_open, fit);

        self.call(who, || {
            let hints: Vec<&str> = half
                .parts
                .iter()
                .filter_map(hint_of)
                .map(|(hint, _)| said_and_chord(hint).0)
                .collect();

            Label::named(hints.join(", "))
        });
        self.target(who, reach, Deed::Raise(half.leaf), half.menu.clone());

        let before = std::mem::replace(&mut self.behind, behind);
        let mut start = segment.start + self.on.of(beside_a_half(run.is_upright, fit));
        let mut reached = run.within(reach).start();

        for (place, told) in half.parts.iter().enumerate() {
            let length = length_of(told, run.is_upright, fit, self.on.measure);
            let at = Segment { start, length };
            let carried = match told {
                Told::Carried(carried) => Some(&**carried),
                _ => None,
            };
            let is_in_the_hand = carried.is_some_and(|carried| {
                let who = who_of_what_is_carried(carried);

                self.look.shuffled.is_some_and(|(held, _)| held == who)
            });

            if is_in_the_hand {
                let wider = at.wider(self.on.of(fit.between_signs / 2.0));
                let slot = run.centered(wider, self.on.of(fit.sign + fit.between_signs));

                self.draw_the_slot(slot, fit);
            } else {
                self.draw_what_is_told(told, run.at(at), run, fit);
            }

            start = at.end();

            let next = half.parts.get(place + 1);
            let after = next.map_or(0.0, |next| {
                self.on
                    .of(between_what_is_told(told, next, run.is_upright, fit))
            });

            let until = if next.is_some() {
                (start + after / 2.0).round()
            } else {
                run.within(reach).whole().end()
            };
            let sensed = Segment {
                start: reached,
                length: until - reached,
            };

            if let Some((text, wheeled)) = hint_of(told) {
                self.target(
                    carried.map_or_else(|| named((who, place)), who_of_what_is_carried),
                    run.within(self.view).at(sensed),
                    Deed::Raise(half.leaf),
                    half.menu.clone(),
                );
                self.told(text);

                if let Some(target) = self.targets.last_mut() {
                    target.wheeled = wheeled;

                    if let Some(carried) = carried {
                        target.among = Some(among_the_icons(run, true));
                        target.shuffled = Some(carried.said.clone());
                    }
                }

                reached = sensed.end();
            }

            start += after;
        }

        if is_offered {
            let thin = self.on.of(ROUND_WHAT_IS_OFFERED);

            self.on.border(slot, wear.accent_ink, radius, thin);
        }

        self.behind = before;
        self.on.entered();
        self.ring_in(who, slot, radius);
    }

    pub(super) fn draw_what_is_told(&mut self, told: &Told<M>, slot: Rect, run: Run, fit: &Fit) {
        let wear = *self.on.wear;
        let behind = self.behind;

        match told {
            Told::Carried(carried) => self.draw_what_is_told(&carried.told, slot, run, fit),

            Told::Sign(sign, _) => {
                let ink = match sign.tone {
                    Tone::Plain => mixed(behind, wear.text, QUIETER),
                    tone => self.colour_of(tone),
                };
                let side = self.on.of(fit.sign);
                let icon = if run.is_upright {
                    slot
                } else {
                    Rect {
                        width: side,
                        ..slot
                    }
                };

                self.on
                    .icon_within(icon.centered(side, side), fit.sign, sign.icon, ink, behind);

                if !run.is_upright && !sign.text.is_empty() {
                    let left = icon.right() + self.on.of(BEFORE_A_SHARE);

                    self.on.left(
                        Rect {
                            x: left,
                            width: (slot.right() - left).max(0.0),
                            ..slot
                        },
                        &sign.text,
                        Ink::of(ink, behind),
                    );
                }
            }

            Told::Count { text, is_quiet, .. } => {
                let tall = tall_of_a_count(COUNT, self.on.measure);
                let (text, wide) = count_within(text, COUNT, slot.width, self.on.measure);

                let pill = slot.centered(wide, tall);
                let (ground, ink) = if *is_quiet {
                    (wear.lifted, wear.faint)
                } else {
                    (mixed(behind, wear.accent, CHOSEN), wear.accent_ink)
                };

                self.on.fill(pill, ground, tall / 2.0);
                self.on
                    .middle(pill, &text, Ink::of(ink, ground).small().bold());
            }

            Told::Lines(lines) if stand_in_a_row(lines, run.is_upright, fit, self.on.measure) => {
                let mut left = slot.x;

                for (line, tone) in &lines.all {
                    let is_bold = *tone == Tone::Plain;
                    let wide = steady_width(line, lines.size, is_bold, self.on.measure);
                    let at = Rect {
                        x: left,
                        width: wide,
                        ..slot
                    };
                    let ink = Ink::of(self.colour_of(*tone), behind)
                        .sized(lines.size)
                        .bold_if(is_bold);

                    self.on.right(at, line, ink);
                    left = at.right() + self.on.of(BESIDE_THE_DATE);
                }
            }

            Told::Lines(lines) => {
                let all = lines_within(lines, run.is_upright, fit, self.on.measure);
                let whole: f32 = all
                    .iter()
                    .map(|(.., size)| tall_of_a_line(*size, self.on.measure))
                    .sum();
                let mut top = (slot.y + (slot.height - whole) / 2.0).round();

                for (line, tone, size) in all {
                    let height = tall_of_a_line(size, self.on.measure);
                    let row = Rect {
                        y: top,
                        height,
                        ..slot
                    };
                    let ink = Ink::of(self.colour_of(tone), behind)
                        .sized(size)
                        .bold_if(tone == Tone::Plain);

                    if run.is_upright {
                        self.on.middle(row, &line, ink);
                    } else {
                        self.on.right(row, &line, ink);
                    }

                    top += height;
                }
            }
        }
    }
}

pub(super) fn length_of_a_small<M>(
    small: &Small<M>,
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> f32 {
    let text = &small.sign.text;

    if is_upright || text.is_empty() {
        return measure.of(fit.small);
    }

    if is_of_letters(&small.sign) {
        let wide = measure.width_as(Size::Small, true, text).ceil();

        return (wide + measure.of(fit.between_signs)).max(measure.of(fit.small));
    }

    measure.of(fit.small + AFTER_A_SMALL_TEXT) + steady_width(text, Size::Small, false, measure)
}

pub(super) fn length_of_what_runs<M>(
    running: &Running<M>,
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> f32 {
    let has_a_text = !running.text.is_empty();
    let both = running.curve.is_some() && has_a_text;

    if is_upright {
        let curve = running.curve.as_ref().map_or(0.0, |_| measure.of(CURVE.1));
        let text = if has_a_text {
            tall_of_a_line(Size::Small, measure)
        } else {
            0.0
        };
        let between = if both {
            measure.of(BETWEEN_WHAT_STANDS)
        } else {
            0.0
        };

        return curve + between + text + 2.0 * measure.of(AROUND_WHAT_STANDS);
    }

    let curve = running.curve.as_ref().map_or(0.0, |_| measure.of(CURVE.0));
    let between = if both {
        measure.of(BESIDE_A_CURVE)
    } else {
        0.0
    };
    let text = if has_a_text {
        steady_width(&running.text, Size::Small, false, measure)
    } else {
        0.0
    };

    curve + between + text + 2.0 * measure.of(fit.cell)
}

pub(super) fn length_of_the_music<M>(
    music: &Music<M>,
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> f32 {
    const AFTER_THE_BUTTONS: f32 = 4.0;

    if is_upright {
        return measure.of(fit.tile);
    }

    let title = music
        .title
        .as_ref()
        .map_or(0.0, |title| wide_of_a_title(title, measure));
    let before = if music.title.is_some() {
        BESIDE_A_COVER
    } else {
        0.0
    };
    let buttons = measure.of(BUTTON) * music.buttons.len() as f32;

    measure.of(fit.cell + COVER + before + AROUND_A_BUTTON + AFTER_THE_BUTTONS) + title + buttons
}

fn wide_of_a_title(title: &str, measure: &Measure) -> f32 {
    measure.width_of(title).ceil().min(measure.of(WIDEST_TITLE))
}

pub(super) fn length_of_the_desks<M>(
    desks: &Desktops<M>,
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> f32 {
    let count = desks.all.len();
    let (along, rows) = match (desks.are_maps, is_upright) {
        (true, true) => (fit.map.1, count),
        (true, false) => (fit.map.0, count),
        (false, true) => (
            NUMBERED,
            count.div_ceil(numbered_beside_one_another(fit, measure)),
        ),
        (false, false) => (NUMBERED, count),
    };

    measure.of(along) * rows as f32
        + measure.of(between_the_desks(desks)) * rows.saturating_sub(1) as f32
        + 2.0 * measure.of(BESIDE_THE_MAPS)
}

const fn between_the_desks<M>(desks: &Desktops<M>) -> f32 {
    if desks.are_maps {
        BETWEEN_MAPS
    } else {
        BETWEEN_NUMBERED
    }
}

fn numbered_beside_one_another(fit: &Fit, measure: &Measure) -> usize {
    const MOST: usize = 2;

    let cell = measure.of((fit.tile - BETWEEN_NUMBERED) / 2.0).floor();

    if measure.width_as(Size::Small, true, "00") < cell {
        MOST
    } else {
        1
    }
}

fn desks_in<M>(
    slot: Rect,
    desks: &Desktops<M>,
    run: Run,
    fit: &Fit,
    measure: &Measure,
) -> Vec<Rect> {
    let between = measure.of(between_the_desks(desks));
    let around = measure.of(BESIDE_THE_MAPS);
    let side = measure.of(NUMBERED);
    let (wide, tall) = if desks.are_maps {
        (measure.of(fit.map.0).min(slot.width), measure.of(fit.map.1))
    } else {
        (side, side)
    };

    let columns = if run.is_upright && !desks.are_maps {
        numbered_beside_one_another(fit, measure)
    } else {
        1
    };
    let column = ((slot.width - between * (columns - 1) as f32) / columns as f32).floor();

    (0..desks.all.len())
        .map(|place| {
            if !run.is_upright {
                let left = slot.x + around + (wide + between) * place as f32;

                return Rect::new(left, slot.y, wide, slot.height).centered(wide, tall);
            }

            let (row, at) = (place / columns, place % columns);
            let top = slot.y + around + (tall + between) * row as f32;
            let left = slot.x + (column + between) * at as f32;

            Rect::new(left, top, column, tall).centered(wide.min(column), tall)
        })
        .collect()
}

const fn beside_a_half(is_upright: bool, fit: &Fit) -> f32 {
    if is_upright {
        fit.between_signs / 2.0
    } else {
        fit.cell
    }
}

pub(super) fn length_of_a_half<M>(
    half: &Half<M>,
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> f32 {
    let between: f32 = half
        .parts
        .windows(2)
        .map(|pair| measure.of(between_what_is_told(&pair[0], &pair[1], is_upright, fit)))
        .sum();
    let of_parts: f32 = half
        .parts
        .iter()
        .map(|told| length_of(told, is_upright, fit, measure))
        .sum();

    of_parts + between + 2.0 * measure.of(beside_a_half(is_upright, fit))
}

fn between_what_is_told<M>(before: &Told<M>, after: &Told<M>, is_upright: bool, fit: &Fit) -> f32 {
    const BELOW_THE_TIME: f32 = 6.0;

    let is_a_sign = |told: &Told<M>| match told {
        Told::Sign(..) => true,
        Told::Carried(carried) => matches!(carried.told, Told::Sign(..)),
        Told::Count { .. } | Told::Lines(_) => false,
    };

    if is_a_sign(before) && is_a_sign(after) {
        fit.between_signs
    } else if is_upright {
        BELOW_THE_TIME
    } else {
        BESIDE_THE_TIME
    }
}

pub(super) fn length_of<M>(told: &Told<M>, is_upright: bool, fit: &Fit, measure: &Measure) -> f32 {
    match told {
        Told::Carried(carried) => length_of(&carried.told, is_upright, fit, measure),
        Told::Sign(sign, _) if is_upright || sign.text.is_empty() => measure.of(fit.sign),

        Told::Sign(sign, _) => {
            measure.of(fit.sign)
                + measure.of(BEFORE_A_SHARE)
                + steady_width(&sign.text, Size::Plain, false, measure)
        }

        Told::Count { .. } if is_upright => tall_of_a_count(COUNT, measure),
        Told::Count { text, .. } => wide_of_a_count(text, COUNT, measure),

        Told::Lines(lines) if is_upright => lines_within(lines, is_upright, fit, measure)
            .into_iter()
            .map(|(.., size)| tall_of_a_line(size, measure))
            .sum(),

        Told::Lines(lines) if stand_in_a_row(lines, is_upright, fit, measure) => {
            let between = measure.of(BESIDE_THE_DATE);
            let widths = lines
                .all
                .iter()
                .map(|(line, tone)| steady_width(line, lines.size, *tone == Tone::Plain, measure));

            widths.sum::<f32>() + between * lines.all.len().saturating_sub(1) as f32
        }

        Told::Lines(lines) => lines
            .all
            .iter()
            .map(|(line, tone)| {
                steady_width(
                    line,
                    size_below(lines, *tone),
                    *tone == Tone::Plain,
                    measure,
                )
            })
            .fold(0.0, f32::max),
    }
}

fn hint_of<M>(told: &Told<M>) -> Option<(&str, Option<Turned<M, i32>>)> {
    match told {
        Told::Carried(carried) => hint_of(&carried.told),
        Told::Sign(Sign { wheeled, .. }, hint) => Some((hint, wheeled.clone())),
        Told::Lines(lines) => Some((&lines.told, None)),
        Told::Count { told, .. } => Some((told, None)),
    }
}

fn size_below(lines: &Lines, tone: Tone) -> Size {
    match tone {
        Tone::Plain => lines.size,
        _ => Size::Small,
    }
}

fn stand_in_a_row(lines: &Lines, is_upright: bool, fit: &Fit, measure: &Measure) -> bool {
    let tall: f32 = lines
        .all
        .iter()
        .map(|(_, tone)| tall_of_a_line(size_below(lines, *tone), measure))
        .sum();

    !is_upright && (lines.are_in_a_row || tall > measure.of(fit.tile + 2.0 * AROUND))
}

fn lines_within(
    lines: &Lines,
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> Vec<(String, Tone, Size)> {
    let sized = lines
        .all
        .iter()
        .map(|(line, tone)| (line, *tone, size_below(lines, *tone)));

    if !is_upright {
        return sized
            .map(|(line, tone, size)| (line.clone(), tone, size))
            .collect();
    }

    sized
        .flat_map(|(line, tone, size)| {
            let fits = |line: &str| {
                steady_width(line, size, tone == Tone::Plain, measure) <= measure.of(fit.tile)
            };

            let parted = parted_to_fit(line, fits);
            let is_shown = tone == Tone::Plain || parted.iter().all(|line| fits(line));

            parted
                .into_iter()
                .filter(move |_| is_shown)
                .map(|line| (line, tone, size))
                .collect::<Vec<_>>()
        })
        .collect()
}

pub(super) fn who_of_a_small<M>(small: &Small<M>) -> u64 {
    named(("small", &small.key))
}

pub(super) fn who_of_the_music<M>(music: &Music<M>) -> u64 {
    named(("music", music.leaf))
}

pub(super) fn who_of_what_is_carried<M>(carried: &CarriedSign<M>) -> u64 {
    named(("carried", &carried.key))
}

pub(super) fn carried_in<M>(half: &Half<M>) -> impl Iterator<Item = &CarriedSign<M>> {
    half.parts.iter().filter_map(|told| match told {
        Told::Carried(carried) => Some(&**carried),
        _ => None,
    })
}
