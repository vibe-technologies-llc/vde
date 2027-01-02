use vde_aloud::{Node, Role};
use vde_core::Rgb;
use vde_widgets::{Glider, Icon, Ink, Measure, Moving, Rect, Size, Tint, Touch, mixed, named};

use super::{
    Among, Deed, Pen, RADIUS, areas::who_of_an_area, ground_of_a_card, line_height, lines_of_prose,
    tall, wide,
};
use crate::{
    element::{Element, Fold, Folded, Text},
    heard::Label,
};

const BESIDE: f32 = 16.0;
const BEFORE_THE_END: f32 = 10.0;
const HEAD: f32 = 52.0;
const AROUND_THE_WORDS: f32 = 6.0;
const SIGN: f32 = 20.0;
const BETWEEN: f32 = 12.0;
const SWITCH: (f32, f32) = (42.0, 24.0);
const CARET: f32 = 14.0;
const APART: f32 = 8.0;
const BAND: f32 = 26.0;
const PART: f32 = 42.0;
const WHOLE: f32 = 48.0;
const AROUND_A_PART: f32 = 4.0;
const END: f32 = 28.0;

struct Sides {
    control: f32,
    end: f32,
    is_beside: bool,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_folding(&mut self, all: &[Fold<M>], rect: Rect, who: u64) {
        if all.is_empty() {
            return;
        }

        let measure = self.on.measure;
        let apart = self.on.of(APART);
        let card = ground_of_a_card(self.on.wear);
        let behind = std::mem::replace(&mut self.behind, card);
        let lies_from = std::mem::replace(&mut self.lies_from, rect.y);
        let group = named((who, "folds"));
        let mut top = rect.y;
        let mut held = None;

        for section in all.chunk_by(|one, next| one.shows.is_none() && next.shows.is_none()) {
            let tall_of_each: Vec<f32> = section
                .iter()
                .map(|fold| tall_of_a_fold(fold, rect.width, measure))
                .collect();
            let bounds = Rect {
                y: top,
                height: tall_of_each.iter().sum(),
                ..rect
            };
            let is_closed = section[0].shows.is_none();

            if is_closed {
                self.draw_the_card_of_closed_folds(&section[0].key, bounds, who);
            }

            for (place, (fold, height)) in section.iter().zip(tall_of_each).enumerate() {
                let at = Rect {
                    y: top,
                    height,
                    ..rect
                };
                let row = self.alone(named((who, "fold", &fold.key)));
                let pointer = self
                    .look
                    .shuffled
                    .filter(|(held, _)| *held == who_of_an_area(&fold.key))
                    .map(|(_, at)| at);

                self.glides(row, at);

                match pointer {
                    Some(pointer) => held = Some((fold, pointer)),

                    None => {
                        self.draw_the_ground_of_a_fold(fold, at, row);

                        if place > 0 {
                            self.rule_off(at);
                        }

                        self.draw_a_fold(fold, at, (who, group));
                    }
                }

                self.on.entered();
                top += height;
            }

            top += apart;
        }

        if let Some((fold, (x, y))) = held {
            let height = head_of_a_fold(fold, rect.width, measure);
            let at = Rect {
                x: x.clamp(
                    self.view.x,
                    (self.view.right() - rect.width).max(self.view.x),
                ),
                y: y.clamp(self.view.y, (self.view.bottom() - height).max(self.view.y)),
                width: rect.width,
                height,
            };
            let radius = self.on.of(RADIUS + 4.0);

            self.on.card(at, card, radius);
            self.draw_the_head_of_a_fold(fold, at, (who, group));
        }

        self.lies_from = lies_from;
        self.behind = behind;
    }

    fn draw_the_card_of_closed_folds(&mut self, first: &str, bounds: Rect, who: u64) {
        let card = self.alone(named((who, "card", first)));
        let ground = ground_of_a_card(self.on.wear);

        self.glides(card, bounds);
        self.on.moving(Moving::Growing {
            who: Glider::Of(card),
            rect: bounds,
            tint: Tint::solid(ground),
            line: Tint::solid(self.on.wear.line),
            radius: self.on.of(RADIUS + 4.0),
            thin: self.on.thin(),
        });
        self.on.entered();
    }

    fn draw_the_ground_of_a_fold(&mut self, fold: &Fold<M>, at: Rect, row: u64) {
        const TOWARDS_THE_ACCENT: f32 = 0.45;

        let wear = *self.on.wear;
        let is_open = fold.shows.is_some();
        let shows = if is_open { 1.0 } else { 0.0 };
        let line = mixed(wear.line, wear.accent, TOWARDS_THE_ACCENT);

        self.on.moving(Moving::Growing {
            who: Glider::Of(named((row, "ground"))),
            rect: at,
            tint: Tint::solid(ground_of_a_card(&wear)).faded(shows),
            line: Tint::solid(line).faded(shows),
            radius: self.on.of(RADIUS + 4.0),
            thin: self.on.thin(),
        });
    }

    pub(super) fn rule_off(&mut self, at: Rect) {
        let thin = self.on.thin();
        let line = self.on.wear.line;

        self.on.fill(Rect { height: thin, ..at }, line, 0.0);
    }

    fn draw_a_fold(&mut self, fold: &Fold<M>, at: Rect, (who, group): (u64, u64)) {
        let measure = self.on.measure;
        let head = Rect {
            height: head_of_a_fold(fold, at.width, measure),
            ..at
        };
        let Some(parts) = &fold.shows else {
            self.open_a_list_of_one(head, who, &fold.key);
            self.draw_the_head_of_a_fold(fold, head, (who, group));
            self.close_a_list_of_one();
            return;
        };

        self.target(
            who_of_an_area(&format!("{} card", fold.key)),
            at,
            Deed::Nothing,
            None,
        );
        self.open_a_list_of_one(head, who, &fold.key);
        self.draw_the_head_of_a_fold(fold, head, (who, group));
        self.close_a_list_of_one();

        let mut top = head.bottom();
        let mut is_after_a_band = false;

        for (place, part) in parts.iter().enumerate() {
            let own = match part {
                Folded::Row { name, .. } => named((who, &fold.key, "row", name)),
                Folded::Band(text) => named((who, &fold.key, "band", text)),
                Folded::Whole(_) => named((who, &fold.key, "whole", place)),
            };
            let own = self.alone(own);
            let below = Rect {
                y: top,
                height: tall_of_a_part(part, at.width, measure),
                ..at
            };

            self.glides(own, below);

            if !is_after_a_band {
                self.rule_off(below);
            }

            self.draw_below_a_fold(part, below, own);
            self.on.entered();

            is_after_a_band = matches!(part, Folded::Band(_));
            top = below.bottom();
        }
    }

    fn open_a_list_of_one(&mut self, head: Rect, who: u64, key: &str) {
        if self.hearing.is_some() {
            self.open_group(head.shared_with(&self.view), || {
                Node::of(named((who, "list", key)), Role::List)
            });
        }
    }

    fn close_a_list_of_one(&mut self) {
        if self.hearing.is_some() {
            self.close_group();
        }
    }

    fn draw_the_head_of_a_fold(&mut self, fold: &Fold<M>, rect: Rect, (who, group): (u64, u64)) {
        const DIMMED: f32 = 0.4;
        const HALF: f32 = 0.5;
        const POINTED: f32 = 0.05;
        const HELD: f32 = 0.13;
        const GRIP: f32 = 14.0;
        const INSIDE: f32 = 5.0;
        const AFTER_THE_NAME: f32 = 8.0;

        let wear = *self.on.wear;
        let measure = self.on.measure;
        let thin = self.on.thin();
        let pressed = who_of_an_area(&fold.key);
        let switched = named((who, "switch", &fold.key));
        let is_carried = self.look.shuffled.is_some();

        let touch = if is_carried {
            Touch::Rest
        } else {
            self.touch_of(pressed, rect)
        };
        let is_pointed = touch != Touch::Rest;
        let is_held = touch == Touch::Held;

        let rest = self.behind;
        let over = mixed(rest, wear.text, POINTED);
        let held = mixed(rest, wear.text, HELD);

        let behind = match (is_held, is_pointed) {
            (true, _) => held,
            (false, true) => over,
            (false, false) => rest,
        };
        let inside = rect.inset(thin);
        let rounded = self.on.of(RADIUS + 3.0);

        self.on
            .glow(("fold", pressed), inside, over, rounded, is_pointed);
        self.on
            .glow(("held fold", pressed), inside, held, rounded, is_held);
        self.outline_if_marked(pressed, inside, rounded);

        if is_pointed {
            let side = self.on.of(GRIP);
            let at = Rect {
                x: rect.x + thin,
                width: side,
                ..rect
            };

            self.on
                .icon_within(at, GRIP, Icon::Grip, wear.faint, behind);
        }

        let beside = self.on.of(BESIDE);
        let between = self.on.of(BETWEEN);
        let sign = Rect {
            x: rect.x + beside,
            width: self.on.of(SIGN),
            ..rect
        };
        let caret = Rect {
            x: rect.right() - beside - self.on.of(CARET),
            width: self.on.of(CARET),
            ..rect
        };

        let switch = Rect::new(
            caret.x - between - self.on.of(SWITCH.0),
            (rect.y + (rect.height - self.on.of(SWITCH.1)) / 2.0).round(),
            self.on.of(SWITCH.0),
            self.on.of(SWITCH.1),
        );
        let text = Rect {
            x: sign.right() + between,
            width: (switch.x - between - sign.right() - between).max(0.0),
            ..rect
        };

        match &fold.picture {
            Some(picture) => {
                let strength = if fold.is_on { 1.0 } else { DIMMED };

                self.draw_faded(sign, sign.width, picture, strength);
            }

            None => {
                let ink = if fold.is_on {
                    wear.text
                } else {
                    mixed(wear.faint, behind, HALF)
                };

                self.on.icon_within(sign, SIGN, fold.icon, ink, behind);
            }
        }

        let dimmed = |colour: Rgb| {
            if fold.is_on {
                colour
            } else {
                mixed(colour, behind, HALF)
            }
        };
        let name_height = line_height(Size::Plain, measure);
        let line = line_height(Size::Small, measure);
        let lines = lines_below_a_name(fold, text.width, measure);

        let words = name_height + line * lines.len() as f32;
        let named_at = Rect {
            y: (rect.y + (rect.height - words) / 2.0).round(),
            height: name_height,
            ..text
        };
        let taken = self
            .on
            .left(named_at, &fold.name, Ink::of(dimmed(wear.text), behind));
        let after = taken + self.on.of(AFTER_THE_NAME);

        if !fold.aside.is_empty() && after < text.width {
            self.on.left(
                Rect {
                    x: named_at.x + after,
                    width: text.width - after,
                    ..named_at
                },
                &fold.aside,
                Ink::of(dimmed(wear.faint), behind).small(),
            );
        }

        for (place, said) in lines.iter().enumerate() {
            let at = Rect {
                y: named_at.bottom() + line * place as f32,
                height: line,
                ..text
            };
            let faint = Ink::of(dimmed(wear.faint), behind).small();

            match said
                .strip_prefix(fold.warning.as_str())
                .filter(|_| place == 0 && !fold.warning.is_empty())
            {
                Some(rest) => {
                    let warned = Ink::of(dimmed(wear.warning), behind).small();
                    let taken = self.on.left(at, &fold.warning, warned);

                    self.on.left(
                        Rect {
                            x: at.x + taken,
                            width: (at.width - taken).max(0.0),
                            ..at
                        },
                        rest,
                        faint,
                    );
                }

                None => {
                    self.on.left(at, said, faint);
                }
            }
        }

        let around_the_switch = Rect {
            y: rect.y,
            height: rect.height,
            ..switch
        };

        self.draw_the_switch(switched, fold.is_on, switch, around_the_switch);

        let points = if fold.shows.is_some() {
            Icon::Up
        } else {
            Icon::Down
        };

        self.on
            .icon_within(caret, CARET, points, wear.faint, behind);

        self.note_the_area(pressed, &fold.key, rect);
        self.target(
            pressed,
            rect,
            Deed::Say(fold.means.clone()),
            fold.menu.clone(),
        );

        if let Some(target) = self.targets.last_mut() {
            target.shuffled = Some(fold.carried.clone());
            target.among = Some(Among {
                group,
                is_upright: true,
                is_in_a_grid: false,
                is_brought: false,
                stands_among: None,
                leaves: None,
            });
        }

        self.call(pressed, || {
            Label::of(
                Role::ListItem,
                [fold.name.as_str(), &fold.aside].join(" ").trim(),
            )
            .about([fold.warning.as_str(), &fold.about].join(" ").trim())
            .unfolded(fold.shows.is_some())
        });

        self.target(
            switched,
            around_the_switch,
            Deed::Say(fold.turned.clone()),
            None,
        );

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }

        self.call(switched, || {
            Label::of(Role::Switch, fold.switch.as_str()).turned(fold.is_on)
        });

        let ringed = self.on.of(INSIDE);

        self.ring(pressed, rect.inset(ringed));
    }

    fn draw_below_a_fold(&mut self, part: &Folded<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let measure = self.on.measure;
        let beside = self.on.of(BESIDE);
        let within = (rect.width - 2.0 * beside).max(1.0);

        match part {
            Folded::Band(text) => {
                const ABOVE_THE_FOOT: f32 = 2.0;

                let height = line_height(Size::Small, measure);
                let at = Rect::new(
                    rect.x + beside,
                    rect.bottom() - height - self.on.of(ABOVE_THE_FOOT),
                    within,
                    height,
                );
                let ink = Ink::of(wear.faint, self.behind).small().bold_if(true);

                self.on.left(at, text, ink);
            }

            Folded::Whole(element) => {
                let height = tall(element, within, measure);
                let at = Rect::new(
                    rect.x + beside,
                    (rect.y + (rect.height - height) / 2.0).round(),
                    within,
                    height,
                );

                self.draw(element, at, named((who, "whole")));
            }

            Folded::Row { name, control, end } => {
                let sides = sides_of_a_row(name, control, end.as_deref(), rect.width, measure);
                let between = self.on.of(BETWEEN);
                let ends_at = rect.right() - self.on.of(BEFORE_THE_END);
                let first = if sides.is_beside {
                    rect.height
                } else {
                    self.on.of(PART)
                };
                let line = Rect {
                    height: first,
                    ..rect
                };
                let ink = Ink::of(wear.text, self.behind);

                let before_the_end = if end.is_some() {
                    ends_at - sides.end - between
                } else {
                    rect.right() - beside
                };
                let named_within = if sides.is_beside {
                    before_the_end - sides.control - between - rect.x - beside
                } else {
                    before_the_end - rect.x - beside
                };

                self.on.left(
                    Rect {
                        x: rect.x + beside,
                        width: named_within.max(0.0),
                        ..line
                    },
                    name,
                    ink,
                );

                let at = if sides.is_beside {
                    let height = tall(control, sides.control, measure).min(rect.height);

                    Rect::new(
                        (before_the_end - sides.control).round(),
                        (rect.y + (rect.height - height) / 2.0).round(),
                        sides.control,
                        height,
                    )
                } else {
                    let height = tall(control, within, measure);

                    Rect::new(rect.x + beside, line.bottom(), sides.control, height)
                };

                self.draw(control, at, named((who, "control")));

                if let Some(end) = end {
                    let height = tall(end, sides.end, measure).min(line.height);
                    let at = Rect::new(
                        (ends_at - sides.end).round(),
                        (line.y + (line.height - height) / 2.0).round(),
                        sides.end,
                        height,
                    );

                    self.draw(end, at, named((who, "end")));
                }
            }
        }
    }
}

pub fn tall_of_the_folding<M>(all: &[Fold<M>], width: f32, measure: &Measure) -> f32 {
    let sections = all
        .chunk_by(|one, next| one.shows.is_none() && next.shows.is_none())
        .count();
    let folds: f32 = all
        .iter()
        .map(|fold| tall_of_a_fold(fold, width, measure))
        .sum();

    folds + measure.of(APART) * sections.saturating_sub(1) as f32
}

fn tall_of_a_fold<M>(fold: &Fold<M>, width: f32, measure: &Measure) -> f32 {
    let below: f32 = fold
        .shows
        .iter()
        .flatten()
        .map(|part| tall_of_a_part(part, width, measure))
        .sum();

    head_of_a_fold(fold, width, measure) + below
}

fn head_of_a_fold<M>(fold: &Fold<M>, width: f32, measure: &Measure) -> f32 {
    let taken = measure.of(2.0 * BESIDE + SIGN + 3.0 * BETWEEN + SWITCH.0 + CARET);
    let lines = lines_below_a_name(fold, (width - taken).max(1.0), measure).len();
    let words =
        line_height(Size::Plain, measure) + line_height(Size::Small, measure) * lines as f32;

    (words + 2.0 * measure.of(AROUND_THE_WORDS))
        .max(measure.of(HEAD))
        .round()
}

fn lines_below_a_name<M>(fold: &Fold<M>, width: f32, measure: &Measure) -> Vec<String> {
    const MOST: usize = 2;
    const NARROWER_THAN: f32 = 400.0;

    let said = if fold.warning.is_empty() || fold.about.is_empty() {
        format!("{}{}", fold.warning, fold.about)
    } else {
        format!("{} · {}", fold.warning, fold.about)
    };

    if width >= measure.of(NARROWER_THAN) {
        return vec![said];
    }

    let small = Text {
        text: said,
        size: Size::Small,
        ..Text::default()
    };
    let lines = lines_of_prose(&small, width, measure);

    if lines.len() <= MOST {
        return lines.to_vec();
    }

    let (whole, rest) = lines.split_at(MOST - 1);

    whole.iter().cloned().chain([rest.join(" ")]).collect()
}

fn sides_of_a_row<M>(
    name: &str,
    control: &Element<M>,
    end: Option<&Element<M>>,
    width: f32,
    measure: &Measure,
) -> Sides {
    let within = (width - 2.0 * measure.of(BESIDE)).max(1.0);
    let end = end.map_or(0.0, |end| wide(end, measure).min(measure.of(END)));
    let wanted = wide(control, measure);
    let room = width - measure.of(BESIDE + BEFORE_THE_END) - end - measure.of(BETWEEN);
    let beside = measure.width_of(name).ceil() + measure.of(BETWEEN) + wanted;

    let is_beside = wanted < f32::MAX && beside <= room;

    Sides {
        control: if is_beside {
            wanted
        } else {
            wanted.min(within)
        },
        end,
        is_beside,
    }
}

fn tall_of_a_part<M>(part: &Folded<M>, width: f32, measure: &Measure) -> f32 {
    let within = (width - 2.0 * measure.of(BESIDE)).max(1.0);

    match part {
        Folded::Band(_) => measure.of(BAND),

        Folded::Whole(element) => (tall(element, within, measure)
            + 2.0 * measure.of(AROUND_A_PART))
        .max(measure.of(WHOLE))
        .round(),

        Folded::Row { name, control, end } => {
            let sides = sides_of_a_row(name, control, end.as_deref(), width, measure);
            let taken = if sides.is_beside {
                tall(control, sides.control, measure) + 2.0 * measure.of(AROUND_A_PART)
            } else {
                measure.of(PART) + tall(control, within, measure) + measure.of(AROUND_A_PART)
            };

            taken.max(measure.of(PART)).round()
        }
    }
}
