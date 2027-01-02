use vde_core::Rgb;
use vde_theme::{Piece, contrast};

use super::{
    Doing, Hit,
    fields::{Card, Control, Field, Number, Pick, sample_points},
    page::Item,
};
use crate::{
    Along, Glider, Icon, Ink, Measure, Moving, Rect, Size, Sketch, TextField, Tint, Wear,
    draw_field, draw_keys, mixed, named, words,
};

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub ground: Rgb,
    pub inset: Rgb,
    pub radius: f32,
    pub is_slid: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Touch {
    #[default]
    Rest,
    Pointed,
    Held,
}

impl Touch {
    pub const fn of(is_pointed: bool) -> Self {
        if is_pointed {
            Self::Pointed
        } else {
            Self::Rest
        }
    }

    const fn is_near(self) -> bool {
        !matches!(self, Self::Rest)
    }

    const fn is_held(self) -> bool {
        matches!(self, Self::Held)
    }
}

impl Style {
    pub fn of(wear: &Wear, measure: &Measure) -> Self {
        Self {
            ground: wear.ground,
            inset: wear.raised,
            radius: measure.of(7.0),
            is_slid: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChoiceBar {
    pub colour: Rgb,
    pub tint: Rgb,
    pub radius: f32,
    rect: Rect,
    inset: f32,
}

impl ChoiceBar {
    pub fn below(rect: Rect, style: &Style, on: &mut Sketch<'_>) -> Self {
        const TALLEST: f32 = 26.0;
        const AROUND_THE_MARK: f32 = 2.0;
        const SEEN_BY: f32 = 0.45;
        const TINTED_BY: f32 = 0.2;

        let tall = rect.height.min(on.of(TALLEST)).round();
        let rect = Rect {
            y: rect.y + ((rect.height - tall) / 2.0).round(),
            height: tall,
            ..rect
        };

        let colour = mixed(style.ground, style.inset, SEEN_BY);
        let inset = on.of(AROUND_THE_MARK);

        on.fill(rect, colour, style.radius);

        Self {
            tint: mixed(colour, on.wear.accent, TINTED_BY),
            radius: (style.radius - inset).max(0.0),
            colour,
            rect,
            inset,
        }
    }

    pub fn lit(
        &self,
        (key, place): (&str, usize),
        part: Rect,
        touch: Touch,
        on: &mut Sketch<'_>,
    ) -> Rgb {
        const POINTED: f32 = 0.09;
        const HELD: f32 = 0.18;

        let at = self.marked(part);
        let over = mixed(self.colour, on.wear.text, POINTED);
        let pushed = mixed(self.colour, on.wear.text, HELD);

        on.glow(("part", key, place), at, over, self.radius, touch.is_near());
        on.glow(
            ("held part", key, place),
            at,
            pushed,
            self.radius,
            touch.is_held(),
        );

        match touch {
            Touch::Rest => self.colour,
            Touch::Pointed => over,
            Touch::Held => pushed,
        }
    }

    pub fn marked(&self, part: Rect) -> Rect {
        Rect {
            x: part.x + self.inset,
            y: self.rect.y + self.inset,
            width: (part.width - 2.0 * self.inset).max(0.0),
            height: (self.rect.height - 2.0 * self.inset).max(0.0),
        }
    }
}

pub fn options_in(count: usize, rect: Rect) -> Vec<Rect> {
    let each = rect.width / count as f32;

    (0..count)
        .map(|place| {
            let left = (rect.x + each * place as f32).round();
            let right = (rect.x + each * (place + 1) as f32).round();

            Rect {
                x: left,
                width: right - left,
                ..rect
            }
        })
        .collect()
}

pub fn steps(rect: Rect) -> (Rect, Rect) {
    let side = rect.height;

    (
        Rect::new(rect.x, rect.y, side, side),
        Rect::new(rect.right() - side, rect.y, side, side),
    )
}

pub fn track_of(rect: Rect, number: &Number, measure: &Measure) -> Rect {
    let widest = [number.value, number.least, number.most]
        .map(|value| measure.width_of(&number.at(value).shown()))
        .into_iter()
        .fold(measure.width_of(&sample_points()), f32::max);
    let told = widest + measure.of(18.0);
    let tall = measure.of(4.0);

    Rect::new(
        rect.x,
        rect.y + ((rect.height - tall) / 2.0).round(),
        (rect.width - told).max(1.0),
        tall,
    )
}

pub fn track_at_rest(ground: Rgb, wear: &Wear) -> Rgb {
    const SEEN: f32 = 0.1;
    const CLEARLY_APART: f32 = 3.0;

    if contrast(wear.off, wear.raised) >= CLEARLY_APART {
        wear.off
    } else {
        mixed(ground, wear.text, SEEN)
    }
}

fn thumb_of(key: &str) -> Glider {
    Glider::Of(named(("thumb", key)))
}

fn light_around(key: &str, rect: Rect, colour: Rgb, touch: Touch, on: &mut Sketch<'_>) {
    const POINTED: f32 = 0.24;
    const HELD: f32 = 0.2;

    let lights = [
        ("around", POINTED, touch.is_near()),
        ("held around", HELD, touch.is_held()),
    ];

    for (part, seen_by, is_on) in lights {
        on.moving(Moving::Glow {
            who: named((part, key)),
            rect,
            tint: Tint::solid(colour).faded(seen_by),
            radius: rect.height / 2.0,
            is_on,
        });
    }
}

fn light_over(
    key: &str,
    (rect, radius): (Rect, f32),
    (ground, ink): (Rgb, Rgb),
    touch: Touch,
    on: &mut Sketch<'_>,
) {
    const POINTED: f32 = 0.14;
    const HELD: f32 = 0.12;
    const LIGHT_IS_SEEN_BY: f32 = 0.4;

    let brightness =
        |colour: Rgb| u16::from(colour.red) + u16::from(colour.green) + u16::from(colour.blue);
    let share = if brightness(ink) > brightness(ground) {
        LIGHT_IS_SEEN_BY
    } else {
        1.0
    };
    let lights = [
        ("lit", POINTED * share, touch.is_near()),
        ("held", HELD * share, touch.is_held()),
    ];

    for (part, seen_by, is_on) in lights {
        on.moving(Moving::Glow {
            who: named((part, key)),
            rect,
            tint: Tint::solid(ink).faded(seen_by),
            radius,
            is_on,
        });
    }
}

pub fn draw_undo(key: &str, rect: Rect, ground: Rgb, is_pointed: bool, on: &mut Sketch<'_>) {
    draw_a_sign_before((key, Icon::Undo), rect, ground, is_pointed, on);
}

pub fn draw_a_sign_before(
    (key, icon): (&str, Icon),
    rect: Rect,
    ground: Rgb,
    is_pointed: bool,
    on: &mut Sketch<'_>,
) {
    draw_a_touched_sign_before((key, icon), rect, ground, Touch::of(is_pointed), on);
}

pub fn draw_a_touched_sign_before(
    (key, icon): (&str, Icon),
    rect: Rect,
    ground: Rgb,
    touch: Touch,
    on: &mut Sketch<'_>,
) {
    const POINTED: f32 = 0.14;
    const HELD: f32 = 0.24;
    const SIDE: f32 = 13.0;
    const DIPS_BY: f32 = 2.0;

    let wear = *on.wear;
    let over = mixed(ground, wear.text, POINTED);
    let pushed = mixed(ground, wear.text, HELD);

    let (behind, colour) = match touch {
        Touch::Rest => (ground, wear.faint),
        Touch::Pointed => (over, wear.text),
        Touch::Held => (pushed, wear.text),
    };
    let side = if touch.is_held() {
        SIDE - DIPS_BY
    } else {
        SIDE
    };

    on.glow(("undo", key), rect, over, on.of(6.0), touch.is_near());
    on.glow(
        ("held undo", key),
        rect,
        pushed,
        on.of(6.0),
        touch.is_held(),
    );
    on.icon_within(rect, side, icon, colour, behind);
}

pub fn draw_control(
    field: &Field,
    item: &Item,
    doing: Option<&Doing>,
    hover: Option<Hit>,
    style: &Style,
    on: &mut Sketch<'_>,
) {
    let rect = item.control;

    match &field.control {
        Control::Switch { is_on, .. } => {
            draw_a_touched_switch(&field.key, *is_on, rect, Touch::of(hover.is_some()), on);
        }

        Control::Choice(..) | Control::Kinds(..) | Control::Ticks(_) => draw_choice(
            &field.key,
            (&field.control.names(), field.control.chosen()),
            rect,
            match hover {
                Some(Hit::Option(_, option)) => Some(option),
                _ => None,
            },
            style,
            on,
        ),

        Control::Button(name) => {
            let is_pointed = matches!(hover, Some(Hit::Control(_)));
            let behind = if is_pointed {
                on.wear.lifted
            } else {
                style.inset
            };

            on.fill(rect, style.inset, style.radius);
            on.glow(
                ("button", &field.key),
                rect,
                behind,
                style.radius,
                is_pointed,
            );
            on.middle(rect, name, Ink::of(on.wear.text, behind));
        }

        Control::Number(number) if number.is_slid => {
            let track = track_of(rect, number, on.measure);
            let left = track.right() + on.of(12.0);
            let value = Rect {
                x: left,
                width: rect.right() - left,
                ..rect
            };

            let typed = number_typed(field, doing);

            let touch = if style.is_slid {
                Touch::Held
            } else {
                Touch::of(hover.is_some())
            };

            draw_a_touched_slider(
                (&field.key, number),
                rect,
                typed.is_none(),
                style,
                (on.wear.accent, touch),
                on,
            );

            if let Some(typed) = typed {
                draw_a_number_typed(typed, value, style, on);
            }
        }

        Control::Number(_) => {
            let (less, more) = steps(rect);

            on.fill(rect, style.inset, style.radius);

            for (part, icon, is_pointed) in [
                (less, Icon::Minus, matches!(hover, Some(Hit::Less(_)))),
                (more, Icon::Plus, matches!(hover, Some(Hit::More(_)))),
            ] {
                let (behind, colour) = if is_pointed {
                    (on.wear.lifted, on.wear.text)
                } else {
                    (style.inset, on.wear.faint)
                };

                on.glow((icon, &field.key), part, behind, style.radius, is_pointed);
                on.icon_within(part, 12.0, icon, colour, behind);
            }

            let value = Rect {
                x: less.right(),
                width: more.x - less.right(),
                ..rect
            };

            if let Some(typed) = number_typed(field, doing) {
                draw_a_number_typed(typed, value, style, on);
                return;
            }

            let is_pointed = matches!(hover, Some(Hit::Value(_)));
            let behind = if is_pointed {
                on.wear.lifted
            } else {
                style.inset
            };

            on.glow(("value", &field.key), value, behind, on.of(4.0), is_pointed);
            on.middle(value, &field.control.shown(), Ink::of(on.wear.text, behind));
        }

        Control::Pick(Pick { chosen, .. }) => {
            let inner = padded(rect, on.of(10.0));
            let icon = on.of(12.0);
            let wear = *on.wear;

            on.fill(rect, style.inset, style.radius);
            on.left(
                Rect {
                    width: (inner.width - icon - on.of(6.0)).max(0.0),
                    ..inner
                },
                chosen,
                Ink::of(wear.text, style.inset),
            );
            on.icon_within(
                Rect {
                    x: inner.right() - icon,
                    width: icon,
                    ..rect
                },
                12.0,
                Icon::Down,
                wear.faint,
                style.inset,
            );
        }

        Control::Text(text, unless_said) => {
            let inner = padded(rect, on.of(10.0));
            let wear = *on.wear;

            on.fill(rect, style.inset, style.radius);

            match doing {
                Some(Doing::Text { key, field: typed }) if *key == field.key => {
                    draw_field(typed, inner, unless_said, true, style.inset, on);
                }

                _ if text.is_empty() => {
                    on.left(inner, unless_said, Ink::of(wear.faint, style.inset));
                }

                _ => {
                    let fitted = on.measure.fitted_at_both_ends(text, inner.width, false);

                    on.left(inner, &fitted, Ink::of(wear.text, style.inset));
                }
            }
        }

        Control::Chords(chords) => {
            let is_waiting = matches!(doing, Some(Doing::Chord { key }) if *key == field.key);
            let chords: Vec<String> = chords.iter().map(ToString::to_string).collect();

            on.glow(
                ("bound", &field.key),
                rect,
                style.inset,
                style.radius,
                hover.is_some() && !is_waiting,
            );
            draw_bound(&chords, is_waiting, rect, hover.is_some(), style, on);
        }

        Control::Cards(_) => {}
    }
}

pub fn draw_ring(rect: Rect, radius: f32, on: &mut Sketch<'_>) {
    let away = on.of(3.0);

    on.border(
        on.ring_rect(rect),
        on.wear.accent_ink,
        radius + away,
        on.ring_width(),
    );
}

fn number_typed<'a>(field: &Field, doing: Option<&'a Doing>) -> Option<(&'a TextField, bool)> {
    match doing {
        Some(Doing::Number {
            key,
            typed,
            is_all_taken,
        }) if *key == field.key => Some((typed, *is_all_taken)),
        _ => None,
    }
}

fn draw_a_number_typed(
    (typed, is_all_taken): (&TextField, bool),
    within: Rect,
    style: &Style,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let caret = on.of(3.0);
    let width = (on.measure.width_of(&typed.text) + caret).min(within.width);

    let written = Rect {
        x: (within.x + (within.width - width) / 2.0).round(),
        width,
        ..within
    };
    let behind = if is_all_taken {
        wear.lifted
    } else {
        style.inset
    };

    on.fill(within, style.inset, style.radius);
    on.border(within, wear.accent_ink, style.radius, on.thin());

    if is_all_taken && !typed.text.is_empty() {
        on.fill(
            written
                .inset(-on.of(2.0))
                .shared_with(&within.inset(on.of(4.0))),
            behind,
            on.of(3.0),
        );
    }

    draw_field(typed, written, "", true, behind, on);
}

fn padded(rect: Rect, aside: f32) -> Rect {
    Rect {
        x: rect.x + aside,
        width: (rect.width - 2.0 * aside).max(0.0),
        ..rect
    }
}

pub fn wide_while_waiting(measure: &Measure) -> f32 {
    measure.width_of(words::press_the_keys()) + measure.of(18.0)
}

pub fn draw_bound(
    chords: &[String],
    is_waiting: bool,
    rect: Rect,
    is_pointed: bool,
    style: &Style,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;

    if is_waiting {
        let press = words::press_the_keys();
        let width = wide_while_waiting(on.measure);
        let asked = Rect {
            x: rect.right() - width,
            width,
            ..rect
        };

        on.fill(asked, wear.accent, style.radius);
        on.middle(asked, press, Ink::of(wear.on_accent, wear.accent));
        return;
    }

    let ground = if is_pointed {
        style.inset
    } else {
        style.ground
    };

    if chords.is_empty() {
        let room = padded(rect, on.of(4.0));
        let ink = Ink::of(wear.faint, ground).small();

        on.right(room, words::no_chords(), ink);
        on.tell_if_cut(room, words::no_chords(), ink);
        return;
    }

    draw_keys(
        chords,
        padded(rect, on.of(4.0)),
        wear.lifted,
        on.of(5.0),
        on,
    );
}

pub fn draw_switch(key: &str, is_on: bool, rect: Rect, on: &mut Sketch<'_>) {
    draw_a_touched_switch(key, is_on, rect, Touch::Rest, on);
}

pub fn draw_a_touched_switch(
    key: &str,
    is_on: bool,
    rect: Rect,
    touch: Touch,
    on: &mut Sketch<'_>,
) {
    let ground = on.wear.raised;

    draw_a_switch_on(ground, (key, is_on), rect, touch, on);
}

pub fn draw_a_switch_on(
    ground: Rgb,
    (key, is_on): (&str, bool),
    rect: Rect,
    touch: Touch,
    on: &mut Sketch<'_>,
) {
    const AROUND: f32 = 3.0;
    const STRETCHES_BY: f32 = 3.0;

    let wear = *on.wear;
    let gap = on.of(3.0);
    let side = rect.height - 2.0 * gap;
    let long = if touch.is_held() {
        side + on.of(STRETCHES_BY)
    } else {
        side
    };

    let off = track_at_rest(ground, &wear);
    let knob = match is_on {
        true => wear.on_accent,
        false if off == wear.off => wear.ground,
        false => wear.faint,
    };
    let left = if is_on {
        rect.right() - gap - long
    } else {
        rect.x + gap
    };
    let round = rect.height / 2.0;
    let (ground, ink) = if is_on {
        (wear.accent, wear.on_accent)
    } else {
        (off, wear.text)
    };

    light_around(key, rect.inset(-on.of(AROUND)), ground, touch, on);
    on.sunk(rect, off, round);
    on.moving(Moving::Glow {
        who: named(("track", key)),
        rect,
        tint: on.tint_as(Piece::LitTrack, wear.accent),
        radius: round,
        is_on,
    });
    light_over(key, (rect, round), (ground, ink), touch, on);

    let piece = if is_on { Piece::KnobOn } else { Piece::KnobOff };

    on.moving(Moving::Gliding {
        who: thumb_of(key),
        along: Along::Across,
        rect: Rect::new(left, rect.y + gap, long, side),
        tint: on.tint_as(piece, knob),
        radius: side / 2.0,
        is_held: false,
    });
}

pub fn draw_choice(
    key: &str,
    (names, chosen): (&[&str], Option<usize>),
    rect: Rect,
    pointed: Option<usize>,
    style: &Style,
    on: &mut Sketch<'_>,
) {
    let parts = options_in(names.len(), rect);

    draw_choice_in(key, (names, chosen), (rect, &parts), pointed, style, on);
}

pub fn draw_choice_in(
    key: &str,
    (names, chosen): (&[&str], Option<usize>),
    (rect, parts): (Rect, &[Rect]),
    pointed: Option<usize>,
    style: &Style,
    on: &mut Sketch<'_>,
) {
    let touched = pointed.map(|place| (place, Touch::Pointed));

    draw_a_touched_choice(key, (names, chosen), (rect, parts), touched, style, on);
}

pub fn draw_a_touched_choice(
    key: &str,
    (names, chosen): (&[&str], Option<usize>),
    (rect, parts): (Rect, &[Rect]),
    touched: Option<(usize, Touch)>,
    style: &Style,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let track = ChoiceBar::below(rect, style, on);
    let thumb = thumb_of(key);

    for (place, (name, part)) in names.iter().zip(parts).enumerate() {
        let touch = touched
            .filter(|(at, _)| *at == place && chosen != Some(place))
            .map_or(Touch::Rest, |(_, touch)| touch);
        let behind = track.lit((key, place), *part, touch, on);
        let ink = if touch.is_near() {
            wear.text
        } else {
            wear.faint
        };

        on.middle(*part, name, Ink::of(ink, behind).small());
    }

    let Some(chosen) = chosen else {
        return;
    };

    on.gliding(
        thumb,
        Along::Across,
        track.marked(parts[chosen]),
        track.tint,
        track.radius,
    );
    on.on_what_glides(thumb, |on| {
        for (name, part) in names.iter().zip(parts) {
            on.middle(*part, name, Ink::of(wear.accent_ink, track.tint).small());
        }
    });
}

pub fn draw_slider(
    key: &str,
    number: &Number,
    rect: Rect,
    has_its_value: bool,
    style: &Style,
    on: &mut Sketch<'_>,
) {
    let touch = if style.is_slid {
        Touch::Held
    } else {
        Touch::Rest
    };

    let light = (on.wear.accent, touch);

    draw_a_touched_slider((key, number), rect, has_its_value, style, light, on);
}

pub fn light_around_a_knob(key: &str, knob: Rect, colour: Rgb, touch: Touch, on: &mut Sketch<'_>) {
    const AROUND: f32 = 5.0;

    light_around(key, knob.inset(-on.of(AROUND)), colour, touch, on);
}

pub fn draw_a_touched_slider(
    (key, number): (&str, &Number),
    rect: Rect,
    has_its_value: bool,
    style: &Style,
    (colour, touch): (Rgb, Touch),
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let track = track_of(rect, number, on.measure);
    let share = number.share();

    let done = (track.width * share).round();

    let round = track.height / 2.0;
    let side = on.of(12.0);
    let knob = Rect::new(
        (track.x + done - side / 2.0).round(),
        track.y + ((track.height - side) / 2.0).round(),
        side,
        side,
    );

    on.rail(track, track_at_rest(style.ground, &wear));
    light_around_a_knob(key, knob, colour, touch, on);

    let filled = Rect {
        width: done,
        ..track
    };
    let inner = knob.inset(on.of(2.5));

    let parts = [
        ("filled", filled, Tint::solid(colour), round),
        ("knob", knob, on.tint_as(Piece::KnobOn, colour), side / 2.0),
        ("inner", inner, Tint::solid(style.ground), inner.width / 2.0),
    ];
    let has_an_eye = !wear.is_satin;

    for (part, rect, tint, radius) in parts.into_iter().take(2 + usize::from(has_an_eye)) {
        on.moving(Moving::Gliding {
            who: Glider::Of(named((part, key))),
            along: Along::Across,
            rect,
            tint,
            radius,
            is_held: style.is_slid,
        });
    }

    if has_its_value {
        on.right(
            rect,
            &Control::Number(*number).shown(),
            Ink::of(wear.text, style.ground),
        );
    }
}

pub fn draw_a_card(
    card: &Card,
    can_be_copied: bool,
    rect: Rect,
    (is_focused, is_pointed): (bool, bool),
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let ground = card.ground;
    let ink = Ink::of(card.ink, ground);

    let radius = on.of(9.0);
    let inner = padded(rect, on.of(12.0));
    let line = on.measure.code.height;
    let letter = on.measure.code.width;
    let foot = on.measure.small.height;

    let spare = rect.height - 2.0 * line - foot;
    let top = (rect.y + spare * 0.36).round();
    let below = rect.bottom() - foot - (spare * 0.3).round();

    on.fill(rect, ground, radius);

    for word in &card.words {
        let left = inner.x + letter * word.column as f32;

        on.left(
            Rect::new(
                left,
                top + line * word.row as f32,
                (inner.right() - left).max(0.0),
                line,
            ),
            &word.text,
            Ink::of(word.colour, ground)
                .sized(Size::Code)
                .bold_if(word.is_bold),
        );
    }

    let told_width = card.when.map_or(0.0, |when| {
        on.right(
            Rect::new(inner.x, below, inner.width, foot),
            when,
            ink.small(),
        ) + on.of(8.0)
    });

    on.left(
        Rect::new(inner.x, below, inner.width - told_width, foot),
        &card.name,
        ink.small(),
    );

    let (edge, thick) = if card.when.is_some() {
        (wear.accent, on.of(2.0).max(1.0))
    } else {
        let strength = if is_pointed { 0.5 } else { 0.16 };

        (mixed(ground, card.ink, strength), on.thin())
    };

    on.border(rect, edge, radius, thick);

    if is_pointed && can_be_copied {
        on.icon_within(
            copy_in(rect, on.measure),
            13.0,
            Icon::Copy,
            card.ink,
            ground,
        );
    }

    if is_focused {
        draw_ring(rect, radius, on);
    }
}

pub fn copy_in(card: Rect, measure: &Measure) -> Rect {
    let side = measure.of(26.0);
    let aside = measure.of(5.0);

    Rect::new(card.right() - side - aside, card.y + aside, side, side)
}
