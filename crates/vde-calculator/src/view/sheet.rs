use std::{rc::Rc, sync::Arc};

use jiff::{Timestamp, civil::Date};
use vde_core::KeyEvent;
use vde_toolkit::{
    Area, Drawn, Element, Lettered, Menus, Room, Toggle, Tone, Typing, Way, Wide,
    widgets::{Entry, Icon, Ink, Rect, Size, Sketch, TextField, mixed},
};
use vde_words::common;

use super::{SampleStyle, View, hairline, measure_sample_width, push_sample, small, written};
use crate::{
    app::{ACTIVE, Calculator, LIVE_SIZES, MISTAKE, Message, Mode, SEARCH},
    sheet::{Reading, Sum},
    words,
};

const TALL_AS_A_ROW: f32 = 32.0;
const LIVE_TYPED_PX: f32 = 15.0;
const LIVE_UNIT_PX: f32 = 15.0;

pub fn basic(app: &Calculator) -> View {
    let list = past_list(app, "sheet", true);
    let live = live_area(app);

    Element::stacked(vec![list, hairline(), live])
}

pub fn programmer_list(app: &Calculator) -> View {
    past_list(app, "programmer-sheet", false)
}

pub fn history(app: &Calculator) -> View {
    let search_text = app.sought.clone().unwrap_or_default();
    let entered = app.found().last().copied().map(Message::Inserts);

    let typing = Typing {
        key: SEARCH.to_owned(),
        text: search_text.clone(),
        unless_typed: words::search_history().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: true,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Sought),
        entered,
    };

    let search_field = if search_text.is_empty() {
        Element::Typing(typing)
    } else {
        Element::Toggled(
            typing,
            vec![Toggle {
                text: "×".to_owned(),
                is_underlined: false,
                is_on: false,
                told: common::clear().to_owned(),
                means: Message::Sought(String::new()),
            }],
        )
    };
    let top = Element::with_room(
        Room {
            before: 4.0,
            after: 4.0,
            above: 4.0,
            below: 2.0,
        },
        search_field,
    );

    let found_places = app.found();
    let total = app.book().sums.len();
    let found_count = found_places.len();

    let middle = if found_places.is_empty() {
        Element::scrolled(
            "history",
            Element::Hollow(
                Icon::Search,
                words::nothing_found().to_owned(),
                words::nothing_found_about().to_owned(),
            ),
        )
    } else {
        let mut rows = Vec::new();
        let mut headed = None;

        for place in found_places {
            let Some(sum) = app.book().sums.get(place) else {
                continue;
            };

            day_head(app, day_of(app, sum), &mut headed, &mut rows);
            rows.push(sum_row(app, place, sum, true));
        }

        Element::scrolled(
            "history",
            Element::with_room(
                Room {
                    before: 0.0,
                    after: 8.0,
                    above: 0.0,
                    below: 0.0,
                },
                Element::stacked(rows),
            ),
        )
    };

    let count_text = if search_text.is_empty() {
        words::sums_kept(total as u64)
    } else {
        words::found_of_kept(total as u64, found_count)
    };

    let mut foot_items = vec![small(count_text, Tone::Faint), Element::Spread];

    if total > 0 {
        foot_items.push(Element::Sign(vde_toolkit::Sign {
            text: words::clear_history().to_owned(),
            tone: Tone::Danger,
            means: Some(Message::AsksToClearHistory),
            ..vde_toolkit::Sign::of(Icon::Trash)
        }));
    }

    let foot = Area {
        least: 44.0,
        around: (0.0, 0.0),
        inner: Element::with_room(
            Room {
                before: 10.0,
                after: 2.0,
                above: 0.0,
                below: 0.0,
            },
            Element::row(foot_items),
        ),
        ..Area::of("history-foot", Element::gap(0.0))
    };

    Element::stacked(vec![top, middle, hairline(), foot.into()])
}

fn past_list(app: &Calculator, key: &str, with_days: bool) -> View {
    let book = app.book();
    let mut rows = Vec::new();
    let mut headed = None;

    for (place, sum) in book.sums.iter().enumerate().skip(book.cleared) {
        if with_days {
            day_head(app, day_of(app, sum), &mut headed, &mut rows);
        }

        rows.push(sum_row(app, place, sum, false));
    }

    if rows.is_empty() && app.cleared_from.is_some() {
        rows.push(
            Area {
                least: TALL_AS_A_ROW,
                around: (10.0, 0.0),
                ..Area::of(
                    "cleared-banner",
                    Element::row(vec![
                        small(words::sheet_cleared(), Tone::Faint),
                        Element::Spread,
                        Element::link(common::undo(), Message::PutsTheSheetBack),
                    ]),
                )
            }
            .into(),
        );
    }

    let pinned = Element::with_room(
        Room {
            before: 0.0,
            after: 8.0,
            above: 0.0,
            below: 0.0,
        },
        Element::stacked(vec![
            Element::Spread,
            Element::stacked(rows),
            Element::gap(2.0),
        ]),
    );

    Element::scrolled(key, pinned)
}

fn day_of(app: &Calculator, sum: &Sum) -> Date {
    let second = i64::try_from(sum.at).unwrap_or_default();

    Timestamp::from_second(second)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(app.now.time_zone().clone())
        .date()
}

fn day_head(app: &Calculator, day: Date, headed: &mut Option<Date>, rows: &mut Vec<View>) {
    if *headed == Some(day) {
        return;
    }

    *headed = Some(day);

    let today = app.now.date();

    let name = if day == today {
        common::today().to_owned()
    } else if Some(day) == today.yesterday().ok() {
        common::yesterday().to_owned()
    } else if day.year() == today.year() {
        app.dates.day(day)
    } else {
        app.dates.date_in_full(day)
    };

    rows.push(Element::with_room(
        Room {
            before: 10.0,
            after: 10.0,
            above: 8.0,
            below: 4.0,
        },
        Element::label(name),
    ));
}

fn sum_row(app: &Calculator, place: usize, sum: &Sum, is_history: bool) -> View {
    let is_mono = app.mode == Mode::Programmer && !is_history;
    let is_pointed = app.pointed == Some(place);
    let is_edited = !is_history && app.book().edited() == Some(place);
    let shown = app.shown_answer(sum);
    let needle = is_history
        .then(|| app.sought.as_deref().unwrap_or_default().trim())
        .filter(|needle| !needle.is_empty());

    let expression = match needle {
        Some(needle) => highlighted_text(
            sum.typed.clone(),
            needle.to_owned(),
            false,
            false,
            is_pointed,
        ),

        None => written(
            sum.typed.as_str(),
            if is_mono { Size::Fixed } else { Size::Plain },
            if is_edited { Tone::Accent } else { Tone::Plain },
            false,
        ),
    };

    let mut items = vec![expression, Element::Spread];

    if is_pointed && let Some(answer) = &sum.answer {
        let copy_icon = Element::Drawn(Drawn {
            wide: None,
            tall: 15.0,
            draw: Rc::new(|rect, on| {
                on.icon_within(rect, 15.0, Icon::Copy, on.wear.faint, on.wear.ground);
            }),
        });
        let copy = Area {
            wide: Wide::Fixed(26.0),
            least: 24.0,
            means: Some(Message::Nothing),
            told: Some(words::copy_this_answer().to_owned()),
            ..Area::of(format!("copy:{place}"), copy_icon)
        };

        items.push(Element::Copies(
            app.copy_of(answer, sum.written),
            Box::new(copy.into()),
        ));
    }

    if let Some(shown_text) = &shown {
        let ans = match needle {
            Some(needle) => highlighted_text(
                shown_text.clone(),
                needle.to_owned(),
                true,
                true,
                is_pointed,
            ),

            None => Area {
                wide: Wide::Snug,
                ..Area::of(
                    format!("ans:{place}"),
                    written(
                        shown_text.as_str(),
                        if is_mono { Size::Fixed } else { Size::Plain },
                        if is_edited { Tone::Accent } else { Tone::Plain },
                        true,
                    ),
                )
            }
            .into(),
        };

        items.push(ans);
    }

    let row = Area {
        around: (0.0, 0.0),
        least: TALL_AS_A_ROW,
        is_chosen: is_edited,
        means: Some(Message::Edits(place)),
        menu: Some(menu_of_a_line(place, shown.is_some())),
        told: Some(words::change_sum(&sum.typed)),
        inner: Element::with_room(
            Room {
                before: 10.0,
                after: 2.0,
                above: 0.0,
                below: 0.0,
            },
            Element::Several(Way::Fitted, items),
        ),
        ..Area::of(format!("sum:{place}"), Element::gap(0.0))
    };

    Element::gliding(
        format!("line:{place}"),
        Element::LookedAt(
            Rc::new(move |pointed| Message::PointedAt(place, pointed)),
            Box::new(row.into()),
        ),
    )
}

fn highlighted_text(
    text: String,
    needle: String,
    is_bold: bool,
    is_right: bool,
    is_lit: bool,
) -> View {
    let fixed_width = is_right;

    Element::Drawn(Drawn {
        wide: if fixed_width {
            Some((text.chars().count() as f32 * 8.2 + 4.0).max(20.0))
        } else {
            None
        },
        tall: 20.0,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let behind = if is_lit {
                mixed(wear.ground, wear.text, 0.07)
            } else {
                wear.ground
            };
            let letters = on.measure.plain;
            let y = letters.top_within(rect.y, rect.height);
            let spans = find_matches(&text, &needle);

            let total_width: f32 = spans
                .iter()
                .map(|(part, hit)| on.measure.width_as(Size::Plain, is_bold || *hit, part))
                .sum();
            let mut x = if is_right {
                (rect.right() - total_width).max(rect.x)
            } else {
                rect.x
            };

            for (part, hit) in &spans {
                let ink = Ink::of(if *hit { wear.accent_ink } else { wear.text }, behind)
                    .bold_if(is_bold || *hit);
                let width = on.measure.width_as(Size::Plain, ink.is_bold, part);

                if x + width > rect.right() && !is_right {
                    let room = (rect.right() - x).max(0.0);

                    on.left(
                        Rect {
                            x,
                            width: room,
                            ..rect
                        },
                        part,
                        ink,
                    );
                    break;
                }

                on.write(x, y, part, ink);
                x += width;
            }
        }),
    })
}

fn find_matches<'a>(text: &'a str, needle: &str) -> Vec<(&'a str, bool)> {
    let lower_text = text.to_lowercase();
    let lower_needle = needle.to_lowercase();

    if lower_needle.is_empty() || lower_text.len() != text.len() {
        return vec![(text, false)];
    }

    let mut parts = Vec::new();
    let mut from = 0;

    while let Some(offset) = lower_text[from..].find(&lower_needle) {
        let start = from + offset;
        let end = start + lower_needle.len();

        if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            return vec![(text, false)];
        }

        if start > from {
            parts.push((&text[from..start], false));
        }

        parts.push((&text[start..end], true));
        from = end;
    }

    if from < text.len() {
        parts.push((&text[from..], false));
    }

    if parts.is_empty() {
        parts.push((text, false));
    }

    parts
}

pub fn menu_of_a_line(place: usize, is_answered: bool) -> Menus<Message> {
    let entry = |icon, text: &str, chords: Vec<String>, means| Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords,
        marked: None,
    };

    let mut first = Vec::new();

    if is_answered {
        first.extend([
            entry(
                Icon::Copy,
                words::copy_answer(),
                vec!["Ctrl+C".to_owned()],
                Message::Copies(place),
            ),
            entry(
                Icon::Restore,
                words::copy_with_calculation(),
                Vec::new(),
                Message::CopiesWithCalculation(place),
            ),
            entry(
                Icon::Bend,
                words::insert_answer_here(),
                Vec::new(),
                Message::Inserts(place),
            ),
        ]);
    }

    first.push(entry(
        Icon::Pencil,
        words::change(),
        Vec::new(),
        Message::Edits(place),
    ));

    let groups = vec![
        first,
        vec![entry(
            Icon::Trash,
            words::remove(),
            Vec::new(),
            Message::Removes(place),
        )],
    ];

    Rc::new(move || groups.clone())
}

fn live_area(app: &Calculator) -> View {
    let typed = right_typed_line(app, false, 24.0);
    let result = live_result(app);

    let inner = Element::stacked(vec![typed, result]);
    let room = Element::with_room(
        Room {
            before: 10.0,
            after: 10.0,
            above: 8.0,
            below: 6.0,
        },
        inner,
    );

    Area {
        ..Area::of(ACTIVE, room)
    }
    .into()
}

pub fn right_typed_line(app: &Calculator, is_mono: bool, tall: f32) -> View {
    let field = app.line_field.clone();
    let composing = app.composing.clone();
    let placeholder = if is_mono {
        String::new()
    } else {
        words::type_a_sum().to_owned()
    };
    let family = if is_mono {
        Arc::clone(&app.fixed_font)
    } else {
        Arc::clone(&app.interface_font)
    };
    let pixels = LIVE_TYPED_PX;

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: (tall * app.text_share).round(),
        draw: Rc::new(move |rect, on| {
            draw_right_field(
                on,
                rect,
                &field,
                &composing,
                &placeholder,
                Arc::clone(&family),
                pixels,
                400,
                is_mono,
                on.wear.text,
                on.wear.faint,
                on.wear.ground,
                true,
            );
        }),
    });

    Element::Lettered(
        Lettered {
            key: app.line_lettered_key(),
            field: app.line_field.clone(),
            caret: Rc::new(|rect| Rect {
                x: rect.right() - 2.0,
                width: 2.0,
                ..rect
            }),
            typed: Rc::new(|field: &mut TextField, event: &KeyEvent| field.typed(event)),
            written: Rc::new(Message::LineWritten),
            entered: Message::Entered,
        },
        Box::new(drawn.stroked(Message::LineStroked)),
    )
}

fn live_result(app: &Calculator) -> View {
    let tall = 36.0 * app.text_share;

    match &app.live {
        Reading::Mistake(trouble) => {
            let said = words_for(trouble, app.book().line());
            let drawn = Element::Drawn(Drawn {
                wide: None,
                tall,
                draw: Rc::new(move |rect, on| {
                    let wear = *on.wear;
                    let icon_side = on.of(16.0);
                    let gap = on.of(8.0);
                    let text_width = on.measure.width_of(&said);

                    let total = icon_side + gap + text_width;
                    let left = (rect.right() - total).max(rect.x);

                    on.icon_within(
                        Rect {
                            x: left,
                            width: icon_side,
                            ..rect
                        },
                        16.0,
                        Icon::Trouble,
                        wear.danger,
                        wear.ground,
                    );
                    on.left(
                        Rect {
                            x: left + icon_side + gap,
                            width: (rect.right() - left - icon_side - gap).max(0.0),
                            ..rect
                        },
                        &said,
                        Ink::of(wear.danger, wear.ground),
                    );
                }),
            });

            Area {
                ..Area::of(MISTAKE, drawn)
            }
            .into()
        }

        Reading::Answer(_) => {
            let (number, unit) = app.live_answer_parts().unwrap_or_default();
            let unit_px = LIVE_UNIT_PX;
            let family = Arc::clone(&app.interface_font);

            Element::Drawn(Drawn {
                wide: None,
                tall,
                draw: Rc::new(move |rect, on| {
                    let wear = *on.wear;
                    let unit_gap = on.of(8.0);
                    let unit_width = unit.map_or(0.0, |u| {
                        unit_gap + measure_sample_width(on, u, unit_px, false, false)
                    });
                    let room = (rect.width - unit_width).max(16.0);
                    let font_px = LIVE_SIZES
                        .into_iter()
                        .find(|&step| measure_sample_width(on, &number, step, true, false) <= room)
                        .unwrap_or(*LIVE_SIZES.last().unwrap());
                    let num_width = measure_sample_width(on, &number, font_px, true, false);

                    let total = num_width + unit_width;
                    let start = (rect.right() - total).max(rect.x);

                    push_sample(
                        on,
                        Rect {
                            x: start,
                            width: num_width.min(rect.width),
                            ..rect
                        },
                        number.clone(),
                        SampleStyle {
                            family: Arc::clone(&family),
                            pixels: font_px,
                            weight: 600,
                            colour: wear.text,
                            behind: wear.ground,
                            centred: false,
                        },
                    );

                    if let Some(u) = unit {
                        let u_rect = Rect {
                            x: start + num_width + unit_gap,
                            y: rect.y + on.of(3.0),
                            width: (rect.right() - (start + num_width + unit_gap)).max(0.0),
                            height: rect.height - on.of(3.0),
                        };

                        push_sample(
                            on,
                            u_rect,
                            u,
                            SampleStyle {
                                family: Arc::clone(&family),
                                pixels: unit_px,
                                weight: 400,
                                colour: wear.faint,
                                behind: wear.ground,
                                centred: false,
                            },
                        );
                    }
                }),
            })
        }

        Reading::Unfinished => Element::gap(tall),

        Reading::Nothing => {
            let font_px = 28.0;
            let family = Arc::clone(&app.interface_font);

            Element::Drawn(Drawn {
                wide: None,
                tall,
                draw: Rc::new(move |rect, on| {
                    let wear = *on.wear;
                    let width = measure_sample_width(on, "0", font_px, false, false);

                    push_sample(
                        on,
                        Rect {
                            x: (rect.right() - width).max(rect.x),
                            width,
                            ..rect
                        },
                        "0",
                        SampleStyle {
                            family: Arc::clone(&family),
                            pixels: font_px,
                            weight: 400,
                            colour: wear.faint,
                            behind: wear.ground,
                            centred: false,
                        },
                    );
                }),
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_right_field(
    on: &mut Sketch<'_>,
    rect: Rect,
    field: &TextField,
    composing: &str,
    placeholder: &str,
    family: Arc<str>,
    pixels: f32,
    weight: u16,
    is_mono: bool,
    text_colour: vde_core::Rgb,
    faint_colour: vde_core::Rgb,
    behind: vde_core::Rgb,
    show_caret: bool,
) {
    let wear = *on.wear;
    let is_bold = weight >= 600;
    let caret_width = on.of(2.0).max(1.0);
    let caret_height = on.of(pixels * 1.15).min(rect.height - 2.0).max(10.0);

    let (before_raw, after_raw) = field.text.split_at(field.cursor());
    let combined;
    let shown: &str = if composing.is_empty() {
        &field.text
    } else {
        combined = format!("{before_raw}{composing}{after_raw}");
        &combined
    };

    if shown.is_empty() {
        if !placeholder.is_empty() {
            let width = measure_sample_width(on, placeholder, pixels, false, is_mono);
            let x = (rect.right() - caret_width - width).max(rect.x);

            push_sample(
                on,
                Rect {
                    x,
                    width: width.min(rect.width - caret_width),
                    ..rect
                },
                placeholder.to_owned(),
                SampleStyle {
                    family,
                    pixels,
                    weight: 400,
                    colour: faint_colour,
                    behind,
                    centred: false,
                },
            );
        }

        if show_caret {
            let caret = Rect::new(
                (rect.right() - caret_width).round(),
                (rect.y + (rect.height - caret_height) / 2.0).round(),
                caret_width,
                caret_height,
            );

            on.typed_at = Some(caret);
            on.fill(caret, wear.accent_ink, 0.0);
        }

        return;
    }

    let total_width = measure_sample_width(on, shown, pixels, is_bold, is_mono);
    let before_width = measure_sample_width(on, before_raw, pixels, is_bold, is_mono)
        + if composing.is_empty() {
            0.0
        } else {
            measure_sample_width(on, composing, pixels, is_bold, is_mono)
        };
    let room = (rect.width - caret_width).max(1.0);

    let text_x = if total_width <= room {
        rect.right() - caret_width - total_width
    } else {
        let cursor_end = rect.right() - caret_width;
        let ideal = cursor_end - before_width;

        ideal
            .min(rect.x)
            .max(rect.right() - caret_width - total_width)
    };

    if let Some(selected) = field.selected()
        && composing.is_empty()
    {
        let start_w =
            measure_sample_width(on, &field.text[..selected.start], pixels, is_bold, is_mono);
        let end_w = measure_sample_width(on, &field.text[..selected.end], pixels, is_bold, is_mono);

        let sel = Rect::new(
            (text_x + start_w).max(rect.x).round(),
            (rect.y + (rect.height - caret_height) / 2.0).round(),
            (end_w - start_w).max(0.0).round(),
            caret_height,
        );

        on.fill(sel, mixed(behind, wear.accent, 0.35), on.of(3.0));
    }

    push_sample(
        on,
        Rect {
            x: text_x,
            width: total_width,
            ..rect
        },
        shown.to_owned(),
        SampleStyle {
            family,
            pixels,
            weight,
            colour: text_colour,
            behind,
            centred: false,
        },
    );

    if show_caret {
        let caret_x = (text_x + before_width)
            .clamp(rect.x, rect.right() - caret_width)
            .round();
        let caret = Rect::new(
            caret_x,
            (rect.y + (rect.height - caret_height) / 2.0).round(),
            caret_width,
            caret_height,
        );

        on.typed_at = Some(caret);
        on.fill(caret, wear.accent_ink, 0.0);
    }
}

pub fn words_for(trouble: &vde_sums::Trouble, typed: &str) -> String {
    use vde_sums::Trouble;

    let word = typed.get(trouble.at()).unwrap_or_default().trim();

    match trouble {
        Trouble::Empty { .. } | Trouble::MissingNumber { .. } => words::missing_number().to_owned(),
        Trouble::TooLong { .. } => words::too_long().to_owned(),
        Trouble::TooDeep { .. } => words::too_deep().to_owned(),
        Trouble::UnknownSign { sign, .. } => words::unknown_sign(sign),
        Trouble::UnknownWord { .. } => words::unknown_word(word),
        Trouble::Digits { .. } => words::no_number(word),
        Trouble::Unexpected { .. } => words::unexpected(word),
        Trouble::MissingUnit { .. } => words::missing_unit().to_owned(),
        Trouble::Arguments { wanted, .. } => words::takes_numbers(*wanted as u64),
        Trouble::DividedByZero { .. } => words::divided_by_zero().to_owned(),
        Trouble::OutOfRange { .. } => words::out_of_range().to_owned(),
        Trouble::TooMuchWork { .. } => words::too_much_work().to_owned(),
        Trouble::Undefined { .. } => words::undefined().to_owned(),
        Trouble::NotWhole { .. } => words::not_whole().to_owned(),
        Trouble::NotAShare { .. } => words::not_a_share().to_owned(),
        Trouble::MixedKinds { .. } => words::mixed_kinds().to_owned(),
        Trouble::NoSuchKind { .. } => words::no_such_kind().to_owned(),
        Trouble::NotPlain { .. } => words::not_plain().to_owned(),
        Trouble::TooWide { bits, .. } => words::too_wide(bits),
    }
}
