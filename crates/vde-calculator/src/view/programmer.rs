use std::{rc::Rc, sync::Arc};

use vde_toolkit::{
    Area, Drawn, Element, Menus, Room, Tone, Way, Wide,
    widgets::{Entry, Icon, Ink, Rect, Size, Touch, draw_a_touched_switch, mixed},
};

use super::{
    SampleStyle, View, from_left_to_right, hairline, keypad, measure_sample_width, menu_button,
    push_sample, sheet, written,
};
use crate::{
    app::{ACTIVE, Calculator, MISTAKE, Message},
    programmer::{self, Base},
    sheet::Reading,
    words,
};

const IN_A_ROW: u32 = 16;
const IN_A_NIBBLE: u32 = 4;

pub fn paper_body(app: &Calculator) -> View {
    let past = sheet::programmer_list(app);
    let live = live_line(app);
    let bases = bases_section(app);
    let bits = bits_section(app);

    let mut parts = vec![past];

    if !app.book().sums[app.book().cleared..].is_empty() {
        parts.push(hairline());
    }

    parts.push(live);

    if let Reading::Mistake(trouble) = &app.live {
        let said = sheet::words_for(trouble, app.book().line());
        let mistake = Area {
            around: (10.0, 2.0),
            ..Area::of(
                MISTAKE,
                Element::row(vec![Element::Spread, Element::prose(said, Tone::Danger)]),
            )
        };

        parts.push(mistake.into());
    }

    parts.extend([hairline(), bases, hairline(), bits]);
    Element::stacked(parts)
}

pub fn bar(app: &Calculator) -> View {
    let current = app.choices.word.bits;
    let menu: Menus<Message> = Rc::new(move || {
        let entries = programmer::SIZES
            .into_iter()
            .map(|bits| Entry {
                means: Message::Sized(bits),
                icon: if bits == current {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: words::bits_word(bits),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        vec![entries]
    });

    let word_menu = menu_button("word", words::bits_word(current), 26.0, menu);
    let signed_toggle = signed_switch(app.choices.word.is_signed);

    Area {
        least: 36.0,
        around: (0.0, 0.0),
        inner: Element::with_room(
            Room {
                before: 8.0,
                after: 8.0,
                above: 2.0,
                below: 0.0,
            },
            Element::row(vec![word_menu, Element::Spread, signed_toggle]),
        ),
        ..Area::of("word-bar", Element::gap(0.0))
    }
    .into()
}

fn signed_switch(is_on: bool) -> View {
    let toggle = Element::Drawn(Drawn {
        wide: Some(36.0),
        tall: 20.0,
        draw: Rc::new(move |rect, on| {
            draw_a_touched_switch("signed-switch", is_on, rect, Touch::Rest, on);
        }),
    });

    Area {
        wide: Wide::Snug,
        least: 28.0,
        around: (4.0, 0.0),
        means: Some(Message::TogglesSigned),
        told: Some(words::signed().to_owned()),
        ..Area::of(
            "signed",
            Element::apart(
                8,
                vec![Element::toned(words::signed(), Tone::Faint), toggle],
            ),
        )
    }
    .into()
}

fn live_line(app: &Calculator) -> View {
    let line = sheet::right_typed_line(app, true, 22.0);
    let padded = Element::with_room(
        Room {
            before: 10.0,
            after: 10.0,
            above: 10.0,
            below: 8.0,
        },
        line,
    );

    Area::of(ACTIVE, padded).into()
}

fn bases_section(app: &Calculator) -> View {
    let pattern = app.pattern();
    let word = app.choices.word;

    let rows: Vec<View> = Base::ALL
        .into_iter()
        .map(|base| {
            let is_chosen = app.choices.base == base;
            let filled = programmer::filled(pattern, base, word);
            let lines: Vec<String> = match base {
                Base::Hexadecimal if word.bits > 16 => {
                    let trimmed = format!("{pattern:X}");
                    let padded = if trimmed.len().is_multiple_of(4) {
                        trimmed
                    } else {
                        let target = trimmed.len().div_ceil(4) * 4;

                        format!("{pattern:0target$X}")
                    };

                    vec![programmer::parted(&padded, 4)]
                }

                Base::Hexadecimal | Base::Octal => vec![filled],
                Base::Decimal => vec![app.whole_number(&filled)],

                Base::Binary if word.bits == 64 => {
                    let (hi, lo) = filled.split_at(32);

                    vec![programmer::parted(hi, 4), programmer::parted(lo, 4)]
                }

                Base::Binary if word.bits == 32 => {
                    let (hi, lo) = filled.split_at(16);

                    vec![programmer::parted(hi, 4), programmer::parted(lo, 4)]
                }

                Base::Binary => vec![programmer::parted(&filled, 4)],
            };
            let told = words::in_base(base.short(), lines.join(" "));
            let value_size = if base == Base::Binary && word.bits == 64 {
                Size::Code
            } else {
                Size::Fixed
            };
            let value_tone = if is_chosen { Tone::Accent } else { Tone::Plain };
            let label_tone = if is_chosen { Tone::Accent } else { Tone::Faint };

            let digits: Vec<View> = lines
                .iter()
                .map(|line| {
                    Element::row(vec![
                        Element::Spread,
                        written(line.as_str(), value_size, value_tone, false),
                    ])
                })
                .collect();
            let label = Area {
                wide: Wide::Fixed(30.0),
                ..Area::of(
                    format!("base-label:{}", base.short()),
                    written(base.short(), Size::Small, label_tone, true),
                )
            };

            let inner = Element::apart(8, vec![label.into(), Element::stacked(digits)]);
            let least = if lines.len() > 1 { 48.0 } else { 30.0 };

            Area {
                is_chosen,
                around: (10.0, 2.0),
                least,
                means: Some(Message::Shows(base)),
                told: Some(told),
                ..Area::of(format!("base:{}", base.short()), inner)
            }
            .into()
        })
        .collect();

    Element::with_room(
        Room {
            before: 0.0,
            after: 0.0,
            above: 4.0,
            below: 4.0,
        },
        Element::stacked(rows),
    )
}

fn bits_section(app: &Calculator) -> View {
    let pattern = app.pattern();
    let size = app.choices.word.bits;
    let bit_height = if size == 64 { 22.0 } else { 24.0 };
    let family = Arc::clone(&app.interface_font);
    let idx_px = 10.0;

    let row_count = size.div_ceil(IN_A_ROW);
    let mut rows = Vec::new();

    for row_index in (0..row_count).rev() {
        let lowest = row_index * IN_A_ROW;
        let highest = size.min(lowest + IN_A_ROW) - 1;

        let nibbles = (highest - lowest + 1) / IN_A_NIBBLE;

        if !rows.is_empty() {
            rows.push(Element::gap(3.0));
        }

        let mut nibble_views = Vec::new();

        for nibble in (0..nibbles).rev() {
            let n_low = lowest + nibble * IN_A_NIBBLE;
            let n_high = n_low + IN_A_NIBBLE - 1;

            let mut cells = Vec::new();

            for bit in (n_low..=n_high).rev() {
                cells.push(bit_cell(bit, (pattern >> bit) & 1 == 1, bit_height));
            }

            let squares = Element::Several(Way::Joined, from_left_to_right(cells));
            let indices = nibble_indices(n_high, n_low, Arc::clone(&family), idx_px);

            nibble_views.push(Element::stacked(vec![squares, indices]));

            if nibble > 0 {
                nibble_views.push(
                    Area {
                        wide: Wide::Fixed(8.0),
                        ..Area::of("nibble-gap", Element::gap(0.0))
                    }
                    .into(),
                );
            }
        }

        rows.push(Element::Several(
            Way::Joined,
            from_left_to_right(nibble_views),
        ));
    }

    let grid = Element::with_room(
        Room {
            before: 8.0,
            after: 8.0,
            above: 10.0,
            below: 4.0,
        },
        Element::stacked(rows),
    );
    let room_for_bits = max_bits_height(app);

    if size == 64 && room_for_bits < 170.0 {
        Element::no_taller_than(room_for_bits, "bits-scroll", Area::of("bits", grid).into())
    } else {
        Area::of("bits", grid).into()
    }
}

fn max_bits_height(app: &Calculator) -> f32 {
    let taken = 40.0 + 38.0 + 36.0 + 48.0 + 148.0 + keypad::keypad_height(app);

    (app.height - taken * app.text_share).max(60.0)
}

fn bit_cell(bit: u32, is_set: bool, tall: f32) -> View {
    let figure = if is_set { "1" } else { "0" };
    let told = if is_set {
        words::bit_on(bit)
    } else {
        words::bit_off(bit)
    };

    let face = Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let (colour, behind) = if is_set {
                let fill = mixed(wear.ground, wear.accent, 0.2);

                on.fill(rect, fill, on.of(5.0));
                (wear.accent_ink, fill)
            } else {
                (wear.faint, wear.ground)
            };

            on.middle(
                rect,
                figure,
                Ink::of(colour, behind).sized(Size::Fixed).bold_if(is_set),
            );
        }),
    });
    let cell = Area {
        least: tall,
        means: Some(Message::Flips(bit)),
        told: Some(told),
        ..Area::of(format!("bit:{bit}"), face)
    };

    Element::around(1.0, 0.0, cell.into())
}

fn nibble_indices(high: u32, low: u32, family: Arc<str>, pixels: f32) -> View {
    let hi_text = high.to_string();
    let lo_text = low.to_string();

    Element::Drawn(Drawn {
        wide: None,
        tall: 13.0,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let inset = on.of(3.0);
            let inner = Rect {
                x: rect.x + inset,
                y: rect.y + on.of(1.0),
                width: (rect.width - 2.0 * inset).max(0.0),
                height: (rect.height - on.of(1.0)).max(0.0),
            };
            let lo_w = measure_sample_width(on, &lo_text, pixels, false, false);

            push_sample(
                on,
                inner,
                hi_text.clone(),
                SampleStyle {
                    family: Arc::clone(&family),
                    pixels,
                    weight: 400,
                    colour: wear.faint,
                    behind: wear.ground,
                    centred: false,
                },
            );
            push_sample(
                on,
                Rect {
                    x: (inner.right() - lo_w).max(inner.x),
                    width: lo_w,
                    ..inner
                },
                lo_text.clone(),
                SampleStyle {
                    family: Arc::clone(&family),
                    pixels,
                    weight: 400,
                    colour: wear.faint,
                    behind: wear.ground,
                    centred: false,
                },
            );
        }),
    })
}
