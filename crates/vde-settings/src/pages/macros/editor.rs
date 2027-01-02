use std::{cell::Cell, rc::Rc};

use vde_config::{MAX_STEPS, MAX_WAIT_MS, Macro, MacroRepeat, MacroStep};
use vde_toolkit::{
    Area, Button, Drawn, Element, Ground, Menus, Room, Tone, Typing, Wide,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon, Ink, Number, Rect, Size},
};
use vde_words::common;

use super::{
    ADD_ACTION_LEAF, ADD_CLICK_LEAF, ADD_KEY_LEAF, Asked, CHOOSE_TRIGGER_LEAF, EDIT_STEP_LEAF, Id,
    MacrosPage, NAME_FIELD, PROGRAMS_LEAF, REPEAT_LEAF, message, recording::RecordNotice, said,
    timeline,
};
use crate::{
    Message, SettingsApp,
    sheet::{Row, Sheet, field},
    words,
};

const STOP_WIDE: f32 = 88.0;
const STOP_TALL: f32 = 30.0;
const STOP_RADIUS: f32 = 7.0;
const BANNER_AROUND: f32 = 12.0;

pub fn head(
    page: &MacrosPage,
    id: Id,
    entry: &Macro,
    settings: &vde_config::Settings,
) -> Element<Message> {
    let steps = page.active_steps(entry);
    let name = if page.draft_name.trim().is_empty() {
        said::macro_name(entry)
    } else {
        page.draft_name.trim().to_owned()
    };
    let sub = words::macros_editor_sub(
        said::steps_summary(steps.len()),
        said::duration_text(said::total_duration_ms(steps)),
    );

    let title_block = Element::stacked(vec![
        Element::Text(vde_toolkit::Text {
            text: name.clone(),
            size: Size::Large,
            tone: Tone::Plain,
            is_bold: true,
        })
        .spoken(name),
        in_a_card::small(sub, Tone::Faint),
    ]);

    let record_control = if page.is_recording() {
        stop_button(page.stop_rect.clone())
    } else {
        page.stop_rect.set(None);
        Element::Button(Button {
            text: words::macros_record().to_owned(),
            icon: Some(Icon::BigDot),
            is_main: true,
            means: Some(message(Asked::RequestRecord)),
        })
    };

    let remove_button = Element::icon(
        Icon::Trash,
        (!page.is_recording()).then(|| message(Asked::AskRemove(id))),
    )
    .told(words::macros_remove());

    let back = Element::icon(Icon::Back, Some(message(Asked::Back))).told(words::macros_back());

    let _ = settings;

    Element::with_room(
        Room {
            before: -6.0,
            ..Room::default()
        },
        Element::apart(
            8,
            vec![
                back,
                title_block,
                Element::Spread,
                record_control,
                remove_button,
            ],
        ),
    )
}

fn stop_button(stop_rect: Rc<Cell<Option<Rect>>>) -> Element<Message> {
    let label = words::macros_stop();

    let drawn = Element::Drawn(Drawn {
        wide: Some(STOP_WIDE),
        tall: STOP_TALL,
        draw: Rc::new(move |rect, on| {
            stop_rect.set(Some(rect));

            let wear = *on.wear;
            let fill = wear.danger;
            let ink = wear.on_accent;
            let radius = on.of(STOP_RADIUS);

            on.fill(rect, fill, radius);

            let icon_side = on.of(13.0);
            let gap = on.of(6.0);
            let text_w = on.measure.width_of(label);

            let total_w = icon_side + gap + text_w;
            let start_x = rect.x + ((rect.width - total_w) / 2.0).max(on.of(8.0));
            let icon_rect = Rect::new(
                start_x,
                rect.y + (rect.height - icon_side) / 2.0,
                icon_side,
                icon_side,
            );
            let text_rect = Rect::new(
                icon_rect.right() + gap,
                rect.y,
                (rect.right() - (icon_rect.right() + gap)).max(0.0),
                rect.height,
            );

            let square = icon_rect.inset(on.of(2.0));

            on.fill(square, ink, on.of(2.0));
            on.left(text_rect, label, Ink::of(ink, fill).bold());
        }),
    });

    Element::from(Area {
        wide: Wide::Snug,
        least: STOP_TALL,
        means: Some(message(Asked::StopRecording)),
        ..Area::of("macros stop button", drawn)
    })
    .called(label)
}

pub fn fill(sheet: &mut Sheet, id: Id, macro_index: usize, entry: &Macro, app: &SettingsApp) {
    let page = &app.macros;
    let is_narrow = app.is_narrow();
    let steps = page.active_steps(entry);

    if let Some(banner) = recording_banner(page, &app.settings) {
        sheet.free("", banner);
    }

    let name_row = name_setting_row(page, is_narrow);
    let trigger_row = trigger_setting_row(page, macro_index, entry, app, is_narrow);
    let repeat_row = repeat_setting_row(entry);
    let programs_row = programs_setting_row(entry, app);

    sheet.card(
        "",
        None,
        vec![name_row, trigger_row, repeat_row, programs_row],
    );

    let at_limit = steps.len() >= MAX_STEPS;
    let can_add = !at_limit && !page.is_recording();

    let add_buttons = Element::apart(
        6,
        vec![
            add_step_button(
                "macros add key",
                words::macros_add_key(),
                can_add.then(|| message(Asked::OpenAddKey)),
            )
            .raises(ADD_KEY_LEAF),
            add_step_button(
                "macros add click",
                words::macros_add_click(),
                can_add.then(|| message(Asked::OpenAddClick)),
            )
            .raises(ADD_CLICK_LEAF),
            add_step_button(
                "macros add wait",
                words::macros_add_wait(),
                can_add.then(|| message(Asked::AddWait)),
            ),
            add_step_button(
                "macros add action",
                words::macros_add_action(),
                can_add.then(|| message(Asked::OpenAddAction)),
            )
            .raises(ADD_ACTION_LEAF),
        ],
    );

    let seq_head = if is_narrow {
        Element::stacked(vec![
            Element::label(words::macros_sequence()),
            Element::gap(6.0),
            add_buttons,
        ])
    } else {
        Element::apart(
            8,
            vec![
                Element::label(words::macros_sequence()),
                Element::Spread,
                add_buttons,
            ],
        )
    };

    sheet.free("", seq_head);

    let timeline_bar = timeline::view(
        steps,
        page.selected_step,
        app.settings.windows.are_arranged,
        page.kept_timeline.clone(),
        |index| message(Asked::SelectStep(index)),
    );

    sheet.free("", timeline_bar);

    let unclosed = said::unclosed_keys(steps);

    if !unclosed.is_empty() {
        let names = unclosed
            .into_iter()
            .map(said::key_label)
            .collect::<Vec<_>>()
            .join(", ");

        sheet.free(
            "",
            notice_strip(
                "macros unclosed warning",
                Icon::Warning,
                Tone::Warning,
                words::macros_unclosed_keys(names),
            ),
        );
    }

    if at_limit {
        sheet.free(
            "",
            notice_strip(
                "macros step limit warning",
                Icon::Warning,
                Tone::Warning,
                words::macros_steps_limit(MAX_STEPS),
            ),
        );
    }

    if !steps.is_empty() {
        let timestamps = said::step_timestamps(steps);
        let step_elements: Vec<Element<Message>> = steps
            .iter()
            .enumerate()
            .map(|(index, &step)| {
                StepRow {
                    index,
                    total: steps.len(),
                    step,
                    timestamp_ms: timestamps[index],
                    is_selected: page.selected_step == Some(index),
                    is_recording: page.is_recording(),
                    are_arranged: app.settings.windows.are_arranged,
                    is_narrow,
                }
                .view()
            })
            .collect();

        let card = Area {
            ground: Ground::Card,
            around: (4.0, 4.0),
            ..Area::of("macros steps card", Element::stacked(step_elements))
        };

        sheet.free("", card.into());
    }

    let _ = id;
}

fn recording_banner(
    page: &MacrosPage,
    settings: &vde_config::Settings,
) -> Option<Element<Message>> {
    let mut lines = Vec::new();

    if let Some(session) = &page.recording {
        let text = match said::stop_macros_chords_label(settings) {
            Some(chord) => words::macros_recording_active(chord),
            None => words::macros_recording_active_no_chord().to_owned(),
        };

        lines.push(notice_strip(
            "macros recording active",
            Icon::BigDot,
            Tone::Danger,
            text,
        ));

        if session.had_omitted {
            lines.push(notice_strip(
                "macros recording omitted live",
                Icon::Shield,
                Tone::Warning,
                words::macros_recording_omitted().to_owned(),
            ));
        }
    } else {
        if page.omitted_notice {
            lines.push(notice_strip(
                "macros recording omitted",
                Icon::Shield,
                Tone::Warning,
                words::macros_recording_omitted().to_owned(),
            ));
        }

        if let Some(notice) = &page.record_notice {
            let (tone, text) = match notice {
                RecordNotice::LeftWindow => (
                    Tone::Warning,
                    words::macros_recording_left_window().to_owned(),
                ),
                RecordNotice::Limit => (Tone::Warning, words::macros_recording_limit(MAX_STEPS)),

                RecordNotice::Refused => {
                    (Tone::Danger, words::macros_recording_refused().to_owned())
                }

                RecordNotice::Unavailable(_) => (
                    Tone::Danger,
                    words::macros_recording_unavailable().to_owned(),
                ),
            };

            lines.push(notice_strip(
                "macros recording notice",
                Icon::Warning,
                tone,
                text,
            ));
        }
    }

    if lines.is_empty() {
        None
    } else {
        Some(Element::column(lines))
    }
}

fn notice_strip(key: &str, icon: Icon, tone: Tone, text: String) -> Element<Message> {
    in_a_card::card(
        key,
        vec![Element::around(
            BANNER_AROUND,
            8.0,
            Element::apart(
                10,
                vec![in_a_card::sign(icon, tone), Element::prose(text, tone)],
            ),
        )],
    )
}

fn name_setting_row(page: &MacrosPage, is_narrow: bool) -> Row {
    let title = words::macros_name();
    let input = Element::Typing(Typing {
        is_wide: true,
        entered: Some(message(Asked::CommitName)),
        ..field(
            NAME_FIELD,
            &page.draft_name,
            words::macros_name_placeholder(),
            |text| message(Asked::TypeName(text)),
        )
    });

    let view = if is_narrow {
        CardRow {
            least: CardRow::<Message>::TWO_LINES,
            ..CardRow::of(
                "macros name row",
                vec![Element::stacked(vec![
                    in_a_card::words(title, ""),
                    Element::gap(6.0),
                    input,
                ])],
            )
        }
        .view()
    } else {
        CardRow {
            least: CardRow::<Message>::ONE_LINE,
            ..CardRow::of(
                "macros name row",
                vec![in_a_card::words(title, ""), Element::at_most(280.0, input)],
            )
        }
        .view()
    };

    Row::of(title, "", view)
}

fn trigger_setting_row(
    page: &MacrosPage,
    macro_index: usize,
    entry: &Macro,
    app: &SettingsApp,
    is_narrow: bool,
) -> Row {
    let title = words::macros_put_on();
    let clash = entry.trigger.and_then(|trigger| {
        said::trigger_clash(trigger, macro_index, &app.settings, &app.shortcuts)
    });
    let warning = page
        .trigger_warning
        .clone()
        .or_else(|| clash.map(|clash| clash.message()));

    if page.is_listening_trigger {
        let choose = in_a_card::button(
            "macros trigger choose",
            words::macros_trigger_choose(),
            (Tone::Plain, Some(Icon::Down)),
            Some(message(Asked::OpenChooseTrigger)),
        )
        .raises(CHOOSE_TRIGGER_LEAF);
        let clear = entry.trigger.map(|_| {
            in_a_card::button(
                "macros trigger clear",
                words::macros_trigger_clear(),
                (Tone::Plain, None),
                Some(message(Asked::ClearTrigger)),
            )
        });
        let cancel = in_a_card::button(
            "macros trigger cancel",
            common::cancel(),
            (Tone::Plain, None),
            Some(message(Asked::CancelTriggerListen)),
        );

        let mut actions = vec![choose];

        if let Some(clear) = clear {
            actions.push(clear);
        }

        actions.push(cancel);

        let header = Element::apart(
            8,
            vec![
                in_a_card::bold_words(title, words::macros_trigger_listening()),
                in_a_card::small(words::macros_trigger_press(), Tone::Accent),
            ],
        );

        let mut lines = vec![header, Element::gap(6.0), Element::apart(6, actions)];

        if let Some(warn) = &warning {
            lines.push(Element::gap(6.0));
            lines.push(Element::apart(
                6,
                vec![
                    in_a_card::small_sign(Icon::Warning, Tone::Warning),
                    Element::prose(warn, Tone::Warning),
                ],
            ));
        }

        let opened = in_a_card::opened(
            "macros trigger listening",
            vec![Element::around(12.0, 10.0, Element::stacked(lines))],
        );

        return Row::of(title, words::macros_trigger_press(), opened);
    }

    let chip_text = said::trigger_chip(entry.trigger);
    let chip_tone = if entry.trigger.is_some() {
        Tone::Accent
    } else {
        Tone::Faint
    };

    let trigger_button = in_a_card::button(
        "macros trigger chip",
        &chip_text,
        (chip_tone, None),
        (!page.is_recording()).then(|| message(Asked::StartTriggerListen)),
    );

    let clear_button = entry.trigger.map(|_| {
        Element::icon(
            Icon::Close,
            (!page.is_recording()).then(|| message(Asked::ClearTrigger)),
        )
        .told(words::macros_trigger_clear())
    });

    let mut controls = vec![trigger_button];

    if let Some(clear) = clear_button {
        controls.push(clear);
    }

    let control_row = Element::apart(4, controls);

    let view = if let Some(warn) = warning {
        let top = if is_narrow {
            Element::stacked(vec![
                in_a_card::words(title, ""),
                Element::gap(6.0),
                control_row,
            ])
        } else {
            Element::apart(8, vec![in_a_card::words(title, ""), control_row])
        };

        CardRow {
            least: CardRow::<Message>::TWO_LINES,
            named: Some(format!("{title}, {chip_text}, {warn}")),
            ..CardRow::of(
                "macros trigger row",
                vec![Element::stacked(vec![
                    top,
                    Element::gap(4.0),
                    Element::apart(
                        6,
                        vec![
                            in_a_card::small_sign(Icon::Warning, Tone::Warning),
                            Element::prose(warn, Tone::Warning),
                        ],
                    ),
                ])],
            )
        }
        .view()
    } else {
        CardRow {
            least: CardRow::<Message>::ONE_LINE,
            named: Some(format!("{title}, {chip_text}")),
            ..CardRow::of(
                "macros trigger row",
                vec![in_a_card::words(title, ""), control_row],
            )
        }
        .view()
    };

    Row::of(title, &chip_text, view)
}

fn repeat_setting_row(entry: &Macro) -> Row {
    let title = words::macros_repeat();
    let current = said::repeat_name(entry.repeat);

    let button = value_that_opens(
        "macros repeat choice",
        current,
        message(Asked::OpenRepeat),
        REPEAT_LEAF,
    );

    let row = CardRow {
        least: CardRow::<Message>::ONE_LINE,
        named: Some(format!("{title}, {current}")),
        ..CardRow::of(
            "macros repeat row",
            vec![in_a_card::words(title, ""), button],
        )
    };

    Row::of(title, current, row.view())
}

fn programs_setting_row(entry: &Macro, app: &SettingsApp) -> Row {
    let title = words::macros_active_in();
    let current = said::programs_summary(&entry.programs, app);

    let button = value_that_opens(
        "macros programs choice",
        &current,
        message(Asked::OpenPrograms),
        PROGRAMS_LEAF,
    );

    let row = CardRow {
        least: CardRow::<Message>::ONE_LINE,
        named: Some(format!("{title}, {current}")),
        ..CardRow::of(
            "macros programs row",
            vec![in_a_card::words(title, ""), button],
        )
    };

    Row::of(title, &current, row.view())
}

fn value_that_opens(
    key: &str,
    value: &str,
    means: Message,
    leaf: &'static str,
) -> Element<Message> {
    const AROUND: f32 = 8.0;

    let value = Element::from(Area {
        ground: Ground::Clear,
        wide: Wide::Snug,
        around: (AROUND, 0.0),
        least: 28.0,
        means: Some(means),
        ..Area::of(
            key,
            Element::apart(
                6,
                vec![
                    Element::text(value),
                    in_a_card::sign_of(12.0, Icon::Down, Tone::Faint),
                ],
            ),
        )
    })
    .called(value)
    .raises(leaf);

    Element::with_room(
        Room {
            after: -AROUND,
            ..Room::default()
        },
        value,
    )
}

fn add_step_button(key: &str, text: &str, means: Option<Message>) -> Element<Message> {
    let tone = if means.is_some() {
        Tone::Plain
    } else {
        Tone::Faint
    };

    Element::from(Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (9.0, 0.0),
        least: 26.0,
        means,
        ..Area::of(
            key,
            Element::apart(
                5,
                vec![
                    in_a_card::small_sign(Icon::Plus, tone),
                    in_a_card::small(text, tone),
                ],
            ),
        )
    })
    .called(text)
}

#[derive(Clone, Copy)]
struct StepRow {
    index: usize,
    total: usize,
    step: MacroStep,
    timestamp_ms: u32,
    is_selected: bool,
    is_recording: bool,
    are_arranged: bool,
    is_narrow: bool,
}

impl StepRow {
    fn view(self) -> Element<Message> {
        let Self {
            index,
            total,
            step,
            timestamp_ms,
            is_selected,
            is_recording,
            are_arranged,
            is_narrow,
        } = self;

        let label = said::step_label(step, are_arranged);
        let icon = said::step_icon(step);
        let icon_tone = if is_selected {
            Tone::Accent
        } else {
            Tone::Faint
        };

        let mut parts = vec![
            in_a_card::small_sign(Icon::Grip, Tone::Faint),
            in_a_card::sign(icon, icon_tone),
        ];

        if is_selected {
            parts.push(in_a_card::bold_words(&label, ""));
        } else {
            parts.push(in_a_card::words(&label, ""));
        }

        match step {
            MacroStep::Wait(ms) if is_selected && !is_recording => {
                let spinner = Element::spinner(
                    format!("macro step wait {index}"),
                    words::macros_step_wait(),
                    Number {
                        value: f64::from(ms),
                        least: 1.0,
                        most: f64::from(MAX_WAIT_MS),
                        step: 5.0,
                        unit: "ms",
                        is_whole: true,
                        is_slid: false,
                        is_said_at_the_end: true,
                    },
                    move |value| {
                        let clamped =
                            (value.round() as i64).clamp(1, i64::from(MAX_WAIT_MS)) as u32;

                        message(Asked::ChangeStep(index, MacroStep::Wait(clamped)))
                    },
                );

                parts.push(spinner);
            }

            MacroStep::Wait(ms) => {
                parts.push(in_a_card::small(said::duration_text(ms), Tone::Plain));
            }

            _ => {
                if is_selected && !is_recording {
                    parts.push(
                        in_a_card::button(
                            format!("macro step edit {index}"),
                            words::macros_edit(),
                            (Tone::Plain, Some(Icon::Down)),
                            Some(message(Asked::OpenEditStep(index))),
                        )
                        .raises(EDIT_STEP_LEAF),
                    );
                } else if !is_narrow {
                    parts.push(in_a_card::small(
                        said::duration_text(timestamp_ms),
                        Tone::Faint,
                    ));
                }
            }
        }

        if is_selected && !is_recording {
            parts.push(
                Element::icon(
                    Icon::Up,
                    (index > 0).then(|| message(Asked::MoveStep(index, index.saturating_sub(1)))),
                )
                .told(words::macros_step_move_up()),
            );
            parts.push(
                Element::icon(
                    Icon::Down,
                    (index + 1 < total).then(|| message(Asked::MoveStep(index, index + 1))),
                )
                .told(words::macros_step_move_down()),
            );
        }

        parts.push(in_a_card::taking_away(
            words::macros_step_remove(),
            (!is_recording).then(|| message(Asked::RemoveStep(index))),
        ));

        let mut menu_items = Vec::new();

        if !is_recording {
            if index > 0 {
                menu_items.push(Entry {
                    means: message(Asked::MoveStep(index, index - 1)),
                    icon: Icon::Up,
                    text: words::macros_step_move_up().to_owned(),
                    about: String::new(),
                    chords: Vec::new(),
                    marked: None,
                });
            }

            if index + 1 < total {
                menu_items.push(Entry {
                    means: message(Asked::MoveStep(index, index + 1)),
                    icon: Icon::Down,
                    text: words::macros_step_move_down().to_owned(),
                    about: String::new(),
                    chords: Vec::new(),
                    marked: None,
                });
            }
        }

        let remove_menu = Entry {
            means: message(Asked::RemoveStep(index)),
            icon: Icon::Trash,
            text: words::macros_step_remove().to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        let row_area = Area {
            ground: if is_selected {
                Ground::Opened
            } else {
                Ground::Clear
            },
            least: CardRow::<Message>::ONE_LINE,
            means: Some(message(Asked::SelectStep(index))),
            menu: (!is_recording).then(|| {
                let menu: Menus<Message> = Rc::new(move || {
                    if menu_items.is_empty() {
                        vec![vec![remove_menu.clone()]]
                    } else {
                        vec![menu_items.clone(), vec![remove_menu.clone()]]
                    }
                });

                menu
            }),
            ..Area::of(
                format!("macro step {index}"),
                Element::with_room(
                    Room {
                        before: 10.0,
                        after: 8.0,
                        above: 2.0,
                        below: 2.0,
                    },
                    Element::apart(8, parts),
                ),
            )
        };

        let element = Element::from(row_area)
            .called(format!("{label}, {}", said::duration_text(timestamp_ms)));

        if is_recording {
            element
        } else {
            element.shuffled(format!("macro step drag {index}"), move |shuffle| {
                message(Asked::ShuffleStep(index, shuffle))
            })
        }
    }
}

pub fn repeat_choices() -> [(MacroRepeat, &'static str); 3] {
    [
        (MacroRepeat::Once, words::macros_repeat_once()),
        (MacroRepeat::WhileHeld, words::macros_repeat_while_held()),
        (
            MacroRepeat::UntilPressedAgain,
            words::macros_repeat_until_pressed(),
        ),
    ]
}
