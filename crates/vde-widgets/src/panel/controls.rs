use vde_core::Rgb;

use super::{
    Doing, Hit,
    fields::{Card, Control, Field, Number, Pick, sample_points},
    page::Item,
};
use crate::{
    Along, Glider, Icon, Ink, Measure, Moving, Rect, Size, Sketch, TextField, Tint, Wear,
    draw_chords, draw_field, mixed, named, words,
};

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub ground: Rgb,
    pub inset: Rgb,
    pub radius: f32,
    pub is_slid: bool,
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

pub fn track_of(rect: Rect, measure: &Measure) -> Rect {
    let told = measure.width_of(&sample_points()) + measure.of(18.0);
    let tall = measure.of(4.0);

    Rect::new(
        rect.x,
        rect.y + ((rect.height - tall) / 2.0).round(),
        (rect.width - told).max(1.0),
        tall,
    )
}

fn thumb_of(key: &str) -> Glider {
    Glider::Of(named(("thumb", key)))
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
    let wear = *on.wear;
    let (behind, colour) = if is_pointed {
        (mixed(ground, wear.text, 0.14), wear.text)
    } else {
        (ground, wear.faint)
    };

    on.glow(("undo", key), rect, behind, on.of(6.0), is_pointed);
    on.icon_within(rect, 13.0, icon, colour, behind);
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
        Control::Switch { is_on, .. } => draw_switch(&field.key, *is_on, rect, on),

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
            let track = track_of(rect, on.measure);
            let left = track.right() + on.of(12.0);
            let value = Rect {
                x: left,
                width: rect.right() - left,
                ..rect
            };

            let typed = number_typed(field, doing);

            draw_slider(&field.key, number, rect, typed.is_none(), style, on);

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
        rect.inset(-away),
        on.wear.accent_ink,
        radius + away,
        on.of(2.0).max(1.0),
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
        let width = on.measure.width_of(press) + on.of(18.0);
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
        on.right(
            padded(rect, on.of(4.0)),
            words::no_chords(),
            Ink::of(wear.faint, ground).small(),
        );
        return;
    }

    draw_chords(
        chords,
        padded(rect, on.of(4.0)),
        wear.lifted,
        on.of(4.0),
        on,
    );
}

pub fn draw_switch(key: &str, is_on: bool, rect: Rect, on: &mut Sketch<'_>) {
    let wear = *on.wear;
    let gap = on.of(3.0);
    let side = rect.height - 2.0 * gap;

    let knob = if is_on { wear.on_accent } else { wear.ground };
    let left = if is_on {
        rect.right() - gap - side
    } else {
        rect.x + gap
    };
    let round = rect.height / 2.0;

    on.fill(rect, wear.off, round);
    on.glow(("track", key), rect, wear.accent, round, is_on);
    on.gliding(
        thumb_of(key),
        Along::Across,
        Rect::new(left, rect.y + gap, side, side),
        knob,
        side / 2.0,
    );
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
    let wear = *on.wear;
    let track = ChoiceBar::below(rect, style, on);
    let thumb = thumb_of(key);

    for (place, (name, part)) in names.iter().zip(parts).enumerate() {
        let ink = if pointed == Some(place) {
            wear.text
        } else {
            wear.faint
        };

        on.middle(*part, name, Ink::of(ink, track.colour).small());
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
    let wear = *on.wear;
    let track = track_of(rect, on.measure);
    let share = number.share();

    let done = (track.width * share).round();

    let round = track.height / 2.0;
    let side = on.of(16.0);
    let knob = Rect::new(
        (track.x + done - side / 2.0).round(),
        track.y + ((track.height - side) / 2.0).round(),
        side,
        side,
    );

    on.fill(track, wear.off, round);

    let filled = Rect {
        width: done,
        ..track
    };
    let inner = knob.inset(on.of(3.0));

    for (part, rect, colour, radius) in [
        ("filled", filled, wear.accent, round),
        ("knob", knob, wear.accent, side / 2.0),
        ("inner", inner, style.ground, inner.width / 2.0),
    ] {
        on.moving(Moving::Gliding {
            who: Glider::Of(named((part, key))),
            along: Along::Across,
            rect,
            tint: Tint::solid(colour),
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
