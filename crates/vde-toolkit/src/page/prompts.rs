use vde_core::Rgb;
use vde_widgets::{
    Along, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Size, Sketch, Tint, Touch,
    mixed, named, options_in,
};
use vde_words::common;

use super::{AROUND, Deed, OVER_THE_MAIN_ONE, Pen, WORKING, stretches, tall, ticks};
use crate::{
    element::Element,
    heard::Label,
    prompt::{Answer, AnswerKind, Answered, Part, Prompt},
};

pub const BAR: f32 = 34.0;
pub const ROUND: f32 = 12.0;

pub const ANSWER: f32 = 30.0;
const BESIDE_AN_ANSWER: f32 = 13.0;
const BETWEEN_ANSWERS: f32 = 8.0;
const AROUND_THE_ANSWERS: f32 = 10.0;
const BEFORE_THE_TICK: f32 = 12.0;
const ROUND_AN_ANSWER: f32 = 7.0;
const FROM_THE_EDGE: f32 = 12.0;
const PARTS: f32 = 30.0;
const SIGN_OF_A_PART: f32 = 15.0;
const AFTER_THE_SIGN_OF_A_PART: f32 = 7.0;
const BEFORE_A_COUNT: f32 = 9.0;

struct Foot {
    height: f32,
    answer: f32,
    widths: Vec<f32>,
    is_in_two_rows: bool,
}

impl Foot {
    fn of<M>(answered: &Answered<M>, width: f32, measure: &Measure) -> Self {
        let answer = measure.of(ANSWER).max(measure.plain.height + 4.0).round();
        let around = measure.of(AROUND_THE_ANSWERS);
        let between = measure.of(BETWEEN_ANSWERS);
        let wanted: Vec<f32> = answered
            .answers
            .iter()
            .map(|answer| wide_of_an_answer(answer, measure))
            .collect();

        let gaps = between * wanted.len().saturating_sub(1) as f32;
        let most = (width - 2.0 * around - gaps).max(1.0);
        let whole: f32 = wanted.iter().sum();

        let shrunk = (most / whole.max(1.0)).min(1.0);
        let tick = answered.tick.as_ref().map_or(0.0, |tick| {
            measure.of(BEFORE_THE_TICK) + ticks::wide_of_a_tick(tick, measure)
        });
        let is_in_two_rows = tick > 0.0 && tick + whole + gaps + 2.0 * around > width;
        let rows = if is_in_two_rows { 2.0 } else { 1.0 };

        Self {
            height: (rows * (answer + around) + around + measure.of(1.0).max(1.0)).round(),
            answer,
            widths: wanted
                .into_iter()
                .map(|wide| (wide * shrunk).floor())
                .collect(),
            is_in_two_rows,
        }
    }
}

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn draw_the_prompt(&mut self, prompt: &Prompt<M>, rect: Rect, who: u64) {
        const SHADE: f32 = 22.0;

        let wear = *self.on.wear;
        let (round, thin) = (self.on.of(ROUND), self.on.thin());
        let card = place_of_a_prompt(prompt, rect, self.on.measure);
        let bar = Rect {
            height: self.on.of(BAR).round().min(card.height),
            ..card
        };

        let content = Rect {
            y: bar.bottom(),
            height: card.height - bar.height,
            ..card
        };
        let grows = Glider::Of(named((who, "card of a prompt")));
        let closer = named((who, "close the prompt"));

        self.on.come(Coming {
            is_there: true,
            ..Coming::from(Entrance::Of(named((who, "prompt"))), (0.0, 0.0))
        });
        self.on.moving(Moving::Card {
            who: grows,
            along: Along::Down,
            rect: card,
            tint: Tint::solid(wear.ground),
            edge: wear.line,
            radius: round,
            width: thin,
            reach: self.on.of(SHADE),
        });
        self.on.moving(Moving::ClipTo(grows));

        let pointed = self.look.pointed;
        let button = draw_the_bar(
            bar,
            (prompt.icon, &prompt.title),
            (closer, |button: Rect| {
                pointed.is_some_and(|(x, y)| button.holds(x, y))
            }),
            self.on,
        );
        let behind = std::mem::replace(&mut self.behind, wear.ground);

        self.draw(&prompt.view, content, named((who, "view")));
        self.behind = behind;

        self.on.moving(Moving::Ring {
            who: Glider::Of(named((who, "edge of a prompt"))),
            rect: card,
            tint: Tint::solid(wear.line),
            radius: round,
            width: thin,
        });
        self.ring(closer, button);
        self.call(closer, || Label::named(common::close()));
        self.target(closer, button, Deed::Say(prompt.closes.clone()), None);
        self.on.entered();
    }

    pub(super) fn draw_the_answered(&mut self, answered: &Answered<M>, rect: Rect, who: u64) {
        const KEY: &str = "what is asked";

        let around = self.on.of(AROUND);
        let foot = Foot::of(answered, rect.width, self.on.measure);
        let lies_at = |edge: f32| (edge - foot.height).max(rect.y);

        let below = Rect {
            y: lies_at(self.look.lower_edge.unwrap_or(rect.bottom())),
            height: foot.height,
            ..rect
        };
        let body = Rect {
            height: (lies_at(rect.bottom()) - rect.y).max(1.0),
            ..rect
        }
        .inset(around);

        let is_too_tall = !stretches(&answered.body)
            && tall(&answered.body, body.width, self.on.measure) > body.height + 1.0;

        if is_too_tall {
            self.free_beside = around;
            self.draw_scrolled(KEY, &answered.body, body, who);
        } else {
            self.draw(&answered.body, body, named((who, "body")));
        }

        self.draw_the_foot_of_answers(answered, &foot, below, rect.y, who);
    }

    fn draw_the_foot_of_answers(
        &mut self,
        answered: &Answered<M>,
        foot: &Foot,
        rect: Rect,
        from: f32,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let (round, thin) = (self.on.of(ROUND), self.on.thin());
        let around = self.on.of(AROUND_THE_ANSWERS);
        let between = self.on.of(BETWEEN_ANSWERS);

        self.on.come(Coming {
            is_there: true,
            is_held: self.look.lower_edge.is_some(),
            ..Coming::from(Entrance::Of(named((who, "foot"))), (0.0, 0.0)).at((0.0, rect.y - from))
        });

        let outer = self.on.clip_within(rect);
        let behind = std::mem::replace(&mut self.behind, wear.bar);

        self.on.fill(
            Rect {
                y: rect.y - round,
                height: rect.height + round,
                ..rect
            },
            wear.bar,
            round,
        );
        self.on.fill(
            Rect {
                height: thin,
                ..rect
            },
            wear.raised,
            0.0,
        );

        let row = Rect {
            y: rect.bottom() - around - foot.answer,
            height: foot.answer,
            ..rect
        };

        if let Some(tick) = &answered.tick {
            let above = if foot.is_in_two_rows {
                foot.answer + around
            } else {
                0.0
            };
            let left = row.x + self.on.of(BEFORE_THE_TICK);
            let wide = ticks::wide_of_a_tick(tick, self.on.measure);
            let height = ticks::tall_of_a_tick(tick, self.on.measure);

            let at = Rect {
                x: left,
                width: wide.min(row.right() - around - left),
                ..row
            };

            self.draw_a_tick(
                tick,
                at.centered(at.width, height).moved(0.0, -above),
                named((who, "tick")),
            );
        }

        let gaps = between * foot.widths.len().saturating_sub(1) as f32;
        let mut left = (row.right() - around - foot.widths.iter().sum::<f32>() - gaps).round();

        for (place, (answer, width)) in answered.answers.iter().zip(&foot.widths).enumerate() {
            let at = Rect {
                x: left,
                width: *width,
                ..row
            };

            self.draw_an_answer(answer, at, who_answers(place));
            left += width + between;
        }

        self.behind = behind;
        self.on.clip_to(outer);
        self.on.entered();
    }

    pub(super) fn draw_an_answer(&mut self, answer: &Answer<M>, rect: Rect, who: u64) {
        const CANNOT: f32 = 0.55;
        const DANGER: (f32, f32) = (0.15, 0.26);

        let wear = *self.on.wear;
        let radius = self.on.of(ROUND_AN_ANSWER);
        let can_be_pressed = answer.means.is_some() && !answer.is_busy;

        let (rest, over, ink) = match answer.kind {
            AnswerKind::Quiet => (wear.lifted, mixed(wear.lifted, wear.text, 0.07), wear.text),

            AnswerKind::Main => (
                wear.accent,
                mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
                wear.on_accent,
            ),

            AnswerKind::Deletes => (
                mixed(wear.ground, wear.danger, DANGER.0),
                mixed(wear.ground, wear.danger, DANGER.1),
                wear.danger,
            ),
        };
        let cannot = !can_be_pressed && !answer.is_busy;

        let rest = if cannot {
            mixed(rest, self.behind, CANNOT)
        } else {
            rest
        };

        self.on.fill(rect, rest, radius);

        let behind = self.light(who, rect, (rest, over), radius, can_be_pressed);

        if answer.is_busy {
            let side = self.on.of(WORKING);

            self.on.moving(Moving::Orbit {
                rect: rect.centered(side, side),
                tint: Tint::solid(ink),
            });
        } else {
            let ink = Ink::of(ink, behind).bold_if(answer.kind != AnswerKind::Quiet);

            self.on.middle(rect, &answer.text, ink);
        }

        if answer.kind == AnswerKind::Main && can_be_pressed {
            self.main = Some(who);
        }

        self.ring(who, rect);
        self.call(who, || Label::named(answer.text.clone()));

        let deed = if answer.is_busy {
            Deed::Nothing
        } else {
            self.deed_of(answer.means.as_ref(), None)
        };

        self.target(who, rect, deed, None);
    }

    pub(super) fn draw_the_parts(
        &mut self,
        parts: &[Part<M>],
        chosen: Option<usize>,
        rect: Rect,
        who: u64,
    ) {
        const AROUND_THE_PARTS: f32 = 2.0;
        const ROUND_THE_PARTS: f32 = 8.0;
        const ROUND_A_PART: f32 = 6.0;
        const CHOSEN: f32 = 0.2;

        let wear = *self.on.wear;
        let track = wear.raised;
        let tint = mixed(wear.ground, wear.accent, CHOSEN);
        let radius = self.on.of(ROUND_A_PART);
        let within = rect.inset(self.on.of(AROUND_THE_PARTS));
        let places = options_in(parts.len(), within);

        self.on.fill(rect, track, self.on.of(ROUND_THE_PARTS));

        for (place, (part, &at)) in parts.iter().zip(&places).enumerate() {
            let touch = if chosen == Some(place) {
                Touch::Rest
            } else {
                self.touch_of_a_part(who, at)
            };
            let behind = self.light_a_part((who, place), at, (track, wear.lifted), radius, touch);

            draw_a_part(part, at, (wear.faint, behind), false, self.on);
        }

        if let Some(chosen) = chosen.filter(|chosen| *chosen < places.len()) {
            let marked = Glider::Of(who);

            self.on
                .gliding(marked, Along::Across, places[chosen], tint, radius);
            self.on.on_what_glides(marked, |on| {
                for (part, at) in parts.iter().zip(&places) {
                    draw_a_part(part, *at, (wear.accent_ink, tint), true, on);
                }
            });
        }

        self.call(who, || {
            Label::default().of_choices(parts.iter().map(|part| part.text.as_str()))
        });
        self.target(
            who,
            rect,
            Deed::Choose {
                means: parts.iter().map(|part| part.means.clone()).collect(),
                chosen,
                parts: places,
            },
            None,
        );
        self.ring(who, rect);
    }
}

pub fn who_answers(place: usize) -> u64 {
    named(("answer", place))
}

pub fn draw_the_bar(
    bar: Rect,
    (icon, title): (Icon, &str),
    (closer, is_pointed): (u64, impl FnOnce(Rect) -> bool),
    on: &mut Sketch<'_>,
) -> Rect {
    const SIGN: f32 = 15.0;
    const CLOSING_SIGN: f32 = 14.0;
    const AFTER_THE_SIGN: f32 = 8.0;

    let wear = *on.wear;
    let round = on.of(ROUND);
    let button = button_of_a_bar(bar, on);
    let sign = Rect {
        x: bar.x + on.of(FROM_THE_EDGE),
        width: on.of(SIGN),
        ..bar
    };
    let left = sign.right() + on.of(AFTER_THE_SIGN);

    let outer = on.clip_within(bar);

    on.fill(
        Rect {
            height: bar.height + round,
            ..bar
        },
        wear.bar,
        round,
    );
    on.clip_to(outer);

    on.icon_within(sign, SIGN, icon, wear.faint, wear.bar);
    on.left(
        Rect {
            x: left,
            width: (button.x - left).max(0.0),
            ..bar
        },
        title,
        Ink::of(wear.faint, wear.bar).bold(),
    );

    let is_pointed = is_pointed(button);
    let (behind, ink) = if is_pointed {
        (wear.lifted, wear.text)
    } else {
        (wear.bar, wear.faint)
    };

    on.glow(closer, button, wear.lifted, on.of(7.0), is_pointed);
    on.icon_within(button, CLOSING_SIGN, Icon::Close, ink, behind);
    button
}

pub fn tall_of_the_answered<M>(answered: &Answered<M>, width: f32, measure: &Measure) -> f32 {
    let around = measure.of(AROUND);
    let within = (width - 2.0 * around).max(1.0);

    tall(&answered.body, within, measure).ceil()
        + 2.0 * around
        + Foot::of(answered, width, measure).height
}

pub fn wide_of_an_answer<M>(answer: &Answer<M>, measure: &Measure) -> f32 {
    let is_bold = answer.kind != AnswerKind::Quiet;
    let words = measure.width_as(Size::Plain, is_bold, &answer.text);

    (words + 2.0 * measure.of(BESIDE_AN_ANSWER)).ceil()
}

pub fn tall_around_the_body<M>(answered: &Answered<M>, width: f32, measure: &Measure) -> f32 {
    2.0 * measure.of(AROUND) + Foot::of(answered, width, measure).height
}

pub fn tall_of_the_parts(measure: &Measure) -> f32 {
    measure.of(PARTS).max(measure.plain.height + 6.0)
}

pub fn keeps_within_its_view<M>(root: &Element<M>) -> bool {
    matches!(root, Element::Prompt(_) | Element::Answered(_))
}

fn button_of_a_bar(bar: Rect, on: &Sketch<'_>) -> Rect {
    const SIDE: f32 = 28.0;

    let side = on.of(SIDE).min(bar.height);
    let beside = (bar.height - side) / 2.0;

    Rect::new(
        (bar.right() - beside - side).round(),
        (bar.y + beside).round(),
        side,
        side,
    )
}

fn place_of_a_prompt<M>(prompt: &Prompt<M>, rect: Rect, measure: &Measure) -> Rect {
    let room = rect.inset(measure.of(FROM_THE_EDGE));
    let wide = measure.of(prompt.wide).min(room.width).round();
    let wanted = measure.of(BAR).round() + tall(&prompt.view, wide, measure);

    let height = wanted.min(room.height).round();
    let about = (rect.height - measure.of(prompt.usual_height)) / 2.0;

    Rect::new(
        (rect.x + (rect.width - wide) / 2.0).round(),
        (rect.y + about)
            .min(room.bottom() - height)
            .max(room.y)
            .round(),
        wide,
        height,
    )
}

fn draw_a_part<M>(
    part: &Part<M>,
    rect: Rect,
    (ink, behind): (Rgb, Rgb),
    is_bold: bool,
    on: &mut Sketch<'_>,
) {
    let sign = on.of(SIGN_OF_A_PART);
    let before = part
        .icon
        .map_or(0.0, |_| sign + on.of(AFTER_THE_SIGN_OF_A_PART));
    let words = on.measure.width_as(Size::Plain, true, &part.text).ceil();
    let count = part.count.map(|count| count.to_string());
    let after = count.as_ref().map_or(0.0, |count| {
        on.of(BEFORE_A_COUNT) + on.measure.width_in(Size::Small, count).ceil()
    });

    let whole = (before + words + after).min(rect.width);
    let left = (rect.x + (rect.width - whole) / 2.0).round();
    let ink_of_words = Ink::of(ink, behind).bold_if(is_bold);

    if let Some(icon) = part.icon {
        on.icon_within(
            Rect {
                x: left,
                width: sign,
                ..rect
            },
            SIGN_OF_A_PART,
            icon,
            ink,
            behind,
        );
    }

    on.left(
        Rect {
            x: left + before,
            width: (whole - before - after).max(0.0),
            ..rect
        },
        &part.text,
        ink_of_words,
    );

    if let Some(count) = count {
        on.right(
            Rect {
                x: left,
                width: whole,
                ..rect
            },
            &count,
            Ink::of(ink, behind).small(),
        );
    }
}
