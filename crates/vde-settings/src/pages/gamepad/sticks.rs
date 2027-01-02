use std::rc::Rc;

use vde_config::{Gamepad, StickSettings, TriggerSettings};
use vde_pads::{GamepadInfo, Gap, PadState, StickState, TriggerState, reach_of};
use vde_toolkit::{
    Area, Button, Choice, Drawn, Element, Ground, Setting, Tone,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon, Number},
};
use vde_words::common;

use super::{
    Asked, CalibrationPhase, GamepadPage, StickTab,
    draw::{KeptStick, StickPlotLook, draw_stick_plot, draw_trigger_gauge},
    message, said,
};
use crate::{
    Message,
    sheet::{Change, Row, Sheet},
    words,
};

const AROUND: f32 = 14.0;
const PLOT_SIDE: f32 = 196.0;

pub fn fill(
    sheet: &mut Sheet,
    page: &GamepadPage,
    pad: &GamepadInfo,
    pad_settings: &Gamepad,
    is_narrow: bool,
) {
    let tabs = Element::Segmented(
        vec![
            Choice {
                text: words::gamepad_tab_left_stick().to_owned(),
                tone: Tone::Plain,
                means: message(Asked::StickTab(StickTab::Left)),
            },
            Choice {
                text: words::gamepad_tab_right_stick().to_owned(),
                tone: Tone::Plain,
                means: message(Asked::StickTab(StickTab::Right)),
            },
            Choice {
                text: words::gamepad_tab_triggers().to_owned(),
                tone: Tone::Plain,
                means: message(Asked::StickTab(StickTab::Triggers)),
            },
        ],
        Some(page.stick_tab.index()),
    );

    sheet.free("", tabs);

    if let Some(cal) = &page.calibration {
        sheet.free("", calibration_card(cal));
    }

    match page.stick_tab {
        StickTab::Left => fill_stick(sheet, page, pad, pad_settings, true, is_narrow),
        StickTab::Right => fill_stick(sheet, page, pad, pad_settings, false, is_narrow),
        StickTab::Triggers => fill_triggers(sheet, page, pad, pad_settings),
    }

    let reach = reach_of(pad_settings, pad);
    let note = if reach.gaps.contains(&Gap::CurveAndRadialShape) {
        words::gamepad_reach_sticks_curve()
    } else {
        words::gamepad_reach_sticks()
    };

    sheet.free("", Element::prose(note, Tone::Faint));
}

fn calibration_card(cal: &super::Calibration) -> Element<Message> {
    let (title, about, actions) = match cal.phase {
        CalibrationPhase::Center => (
            words::gamepad_calibrate_center_title(),
            words::gamepad_calibrate_center_about(),
            vec![
                in_a_card::button(
                    "cancel calibration",
                    common::cancel(),
                    (Tone::Plain, None),
                    Some(message(Asked::CancelCalibration)),
                ),
                Element::Button(Button {
                    text: words::gamepad_calibrate_next().to_owned(),
                    icon: None,
                    is_main: true,
                    means: Some(message(Asked::AdvanceCalibration)),
                }),
            ],
        ),

        CalibrationPhase::Range => {
            let ready = cal.has_any_range();
            let status = if ready {
                words::gamepad_calibrate_ready()
            } else {
                words::gamepad_calibrate_waiting()
            };

            (
                words::gamepad_calibrate_range_title(),
                status,
                vec![
                    in_a_card::button(
                        "cancel calibration",
                        common::cancel(),
                        (Tone::Plain, None),
                        Some(message(Asked::CancelCalibration)),
                    ),
                    Element::Button(Button {
                        text: words::gamepad_calibrate_save().to_owned(),
                        icon: None,
                        is_main: true,
                        means: ready.then(|| message(Asked::SaveCalibration)),
                    }),
                ],
            )
        }
    };

    let extra = matches!(cal.phase, CalibrationPhase::Range)
        .then(|| Element::prose(words::gamepad_calibrate_range_about(), Tone::Faint));

    let mut lines = vec![in_a_card::bold_words(title, ""), Element::gap(4.0)];

    if let Some(extra) = extra {
        lines.push(extra);
        lines.push(Element::gap(4.0));
    }

    lines.push(Element::prose(about, Tone::Accent));
    lines.push(Element::gap(10.0));
    lines.push(Element::apart(8, actions));

    in_a_card::card(
        "calibrate range",
        vec![Element::around(AROUND, AROUND, Element::stacked(lines))],
    )
}

fn fill_stick(
    sheet: &mut Sheet,
    page: &GamepadPage,
    pad: &GamepadInfo,
    pad_settings: &Gamepad,
    is_left: bool,
    is_narrow: bool,
) {
    let stick_state = if is_left {
        page.state.left_stick
    } else {
        page.state.right_stick
    };
    let stick_settings = if is_left {
        &pad_settings.left_stick
    } else {
        &pad_settings.right_stick
    };
    let trail = if is_left {
        &page.left_trail
    } else {
        &page.right_trail
    };

    if pad.access.is_openable() {
        sheet.free(
            "",
            live_stick_card(
                stick_state,
                stick_settings,
                trail,
                &page.kept_stick,
                is_narrow,
            ),
        );
    }

    let id = pad.id.as_str().to_owned();
    let clean = stick_settings.sanitized();

    let dead_zone_row = {
        let id = id.clone();
        let undo = (clean.inner_dead_zone > 0.0).then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_stick(settings, &id, is_left, |stick| stick.inner_dead_zone = 0.0);
            }))
        });

        setting_row(
            if is_left { "left-stick" } else { "right-stick" },
            words::gamepad_dead_zone(),
            words::gamepad_dead_zone_about(),
            Setting::Slider {
                of: if is_left { "left stick" } else { "right stick" }.to_owned(),
                number: Number {
                    value: clean.inner_dead_zone,
                    least: 0.0,
                    most: StickSettings::MAX_INNER_DEAD_ZONE,
                    step: 0.01,
                    unit: "%",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(move |value| {
                    let id = id.clone();
                    let next = ((value * 100.0).round() / 100.0)
                        .clamp(0.0, StickSettings::MAX_INNER_DEAD_ZONE);

                    Message::Change(Change::by(move |settings| {
                        edit_stick(settings, &id, is_left, |stick| {
                            stick.inner_dead_zone = next;

                            if stick.inner_dead_zone + stick.outer_dead_zone
                                > StickSettings::MAX_COMBINED_DEAD_ZONE
                            {
                                stick.outer_dead_zone = (StickSettings::MAX_COMBINED_DEAD_ZONE
                                    - stick.inner_dead_zone)
                                    .max(0.0);
                            }
                        });
                    }))
                }),
            },
            undo,
        )
    };

    let outer_range_row = {
        let id = id.clone();
        let undo = (clean.outer_dead_zone > 0.0).then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_stick(settings, &id, is_left, |stick| stick.outer_dead_zone = 0.0);
            }))
        });

        setting_row(
            if is_left { "left-stick" } else { "right-stick" },
            words::gamepad_outer_range(),
            words::gamepad_outer_range_about(),
            Setting::Slider {
                of: if is_left { "left stick" } else { "right stick" }.to_owned(),
                number: Number {
                    value: 1.0 - clean.outer_dead_zone,
                    least: 1.0 - StickSettings::MAX_OUTER_DEAD_ZONE,
                    most: 1.0,
                    step: 0.01,
                    unit: "%",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(move |value| {
                    let id = id.clone();
                    let next_outer = ((1.0 - value) * 100.0).round() / 100.0;
                    let next_outer = next_outer.clamp(0.0, StickSettings::MAX_OUTER_DEAD_ZONE);

                    Message::Change(Change::by(move |settings| {
                        edit_stick(settings, &id, is_left, |stick| {
                            let max_outer = (StickSettings::MAX_COMBINED_DEAD_ZONE
                                - stick.inner_dead_zone)
                                .clamp(0.0, StickSettings::MAX_OUTER_DEAD_ZONE);

                            stick.outer_dead_zone = next_outer.min(max_outer);
                        });
                    }))
                }),
            },
            undo,
        )
    };

    let curve_row = {
        let id = id.clone();
        let current = clean.curve;
        let text = said::curve_label(current);
        let undo = ((current - 1.0).abs() > 0.01).then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_stick(settings, &id, is_left, |stick| stick.curve = 1.0);
            }))
        });
        let menu = Rc::new(move || {
            let entries = said::curve_options()
                .into_iter()
                .map(|(label, value)| {
                    let id = id.clone();

                    Entry {
                        means: Message::Change(Change::by(move |settings| {
                            edit_stick(settings, &id, is_left, |stick| stick.curve = value);
                        })),
                        icon: if (value - current).abs() < 0.05 {
                            Icon::Check
                        } else {
                            Icon::Blank
                        },
                        text: label,
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    }
                })
                .collect();

            vec![entries]
        });

        setting_row(
            if is_left { "left-stick" } else { "right-stick" },
            words::gamepad_response_curve(),
            words::gamepad_response_curve_about(),
            Setting::Drops {
                text,
                drops: vde_toolkit::Drops::Menu(menu),
            },
            undo,
        )
    };

    let invert_x_row = {
        let id = id.clone();
        let is_on = clean.invert_x;
        let undo = is_on.then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_stick(settings, &id, is_left, |stick| stick.invert_x = false);
            }))
        });

        setting_row(
            if is_left { "left-stick" } else { "right-stick" },
            words::gamepad_invert_x(),
            words::gamepad_invert_x_about(),
            Setting::Switch {
                is_on,
                turned: Message::Change(Change::by(move |settings| {
                    edit_stick(settings, &id, is_left, |stick| stick.invert_x = !is_on);
                })),
            },
            undo,
        )
    };

    let invert_y_row = {
        let id = id.clone();
        let is_on = clean.invert_y;
        let undo = is_on.then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_stick(settings, &id, is_left, |stick| stick.invert_y = false);
            }))
        });

        setting_row(
            if is_left { "left-stick" } else { "right-stick" },
            words::gamepad_invert_y(),
            words::gamepad_invert_y_about(),
            Setting::Switch {
                is_on,
                turned: Message::Change(Change::by(move |settings| {
                    edit_stick(settings, &id, is_left, |stick| stick.invert_y = !is_on);
                })),
            },
            undo,
        )
    };

    let mut rows = vec![
        dead_zone_row,
        outer_range_row,
        curve_row,
        invert_x_row,
        invert_y_row,
    ];

    if clean.range_x.is_some() || clean.range_y.is_some() {
        let id = id.clone();
        let reset = CardRow {
            least: CardRow::<Message>::ONE_LINE,
            named: Some(words::gamepad_reset_calibration().to_owned()),
            means: Some(Message::Change(Change::by(move |settings| {
                edit_stick(settings, &id, is_left, |stick| {
                    stick.range_x = None;
                    stick.range_y = None;
                });
            }))),
            ..CardRow::of(
                "reset stick calibration",
                vec![
                    in_a_card::sign(Icon::TurnBack, Tone::Faint),
                    in_a_card::words(words::gamepad_reset_calibration(), ""),
                ],
            )
        };

        rows.push(Row::of(
            words::gamepad_reset_calibration(),
            "",
            reset.view(),
        ));
    }

    sheet.card("", None, rows);

    let swap_sticks_row = {
        let is_on = pad_settings.swap_sticks;
        let undo = is_on.then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_gamepad(settings, &id, |pad| pad.swap_sticks = false);
            }))
        });

        setting_row(
            "both-sticks",
            words::gamepad_swap_sticks(),
            words::gamepad_swap_sticks_about(),
            Setting::Switch {
                is_on,
                turned: Message::Change(Change::by(move |settings| {
                    edit_gamepad(settings, &id, |pad| pad.swap_sticks = !is_on);
                })),
            },
            undo,
        )
    };

    sheet.card(words::gamepad_both_sticks(), None, vec![swap_sticks_row]);
}

fn live_stick_card(
    stick: StickState,
    settings: &StickSettings,
    trail: &[vde_pads::StickPoint],
    kept: &KeptStick,
    is_narrow: bool,
) -> Element<Message> {
    let clean = settings.sanitized();
    let look = StickPlotLook {
        raw: stick.raw,
        calibrated: stick.calibrated,
        inner_dead_zone: clean.inner_dead_zone as f32,
        outer_dead_zone: clean.outer_dead_zone as f32,
        trail: trail.to_vec(),
    };
    let kept_clone = kept.clone();
    let raw_text = said::signed_pair(stick.raw.x, stick.raw.y);
    let out_text = said::signed_pair(stick.calibrated.x, stick.calibrated.y);

    let plot = Element::Drawn(Drawn {
        wide: Some(PLOT_SIDE),
        tall: PLOT_SIDE,
        draw: Rc::new(move |rect, on| draw_stick_plot(&look, rect, &kept_clone, on)),
    })
    .spoken(words::gamepad_stick_plot_spoken(&out_text, &raw_text));

    let radius = stick.calibrated.x.hypot(stick.calibrated.y);
    let angle = if radius > 0.01 {
        let upwards = -stick.calibrated.y;
        let degrees = upwards.atan2(stick.calibrated.x).to_degrees();

        format!("{}°", degrees.rem_euclid(360.0).round() as u32 % 360)
    } else {
        "0°".to_owned()
    };
    let dz_text = format!("{} %", (clean.inner_dead_zone * 100.0).round() as u32);
    let outer_text = format!(
        "{} %",
        ((1.0 - clean.outer_dead_zone) * 100.0).round() as u32
    );

    let clear_btn = in_a_card::button(
        "clear path",
        words::gamepad_clear_path(),
        (Tone::Faint, None),
        (!trail.is_empty()).then(|| message(Asked::ClearPath)),
    );

    let header = Element::apart(
        8,
        vec![
            Area::of(
                "live position heading",
                in_a_card::bold_words(words::gamepad_live_position(), ""),
            )
            .into(),
            clear_btn,
        ],
    );

    let stats = Element::stacked(vec![
        header,
        Element::gap(8.0),
        Element::apart(
            8,
            vec![
                stat_tile(words::gamepad_stat_raw(), &raw_text),
                stat_tile(words::gamepad_stat_output(), &out_text),
            ],
        ),
        Element::gap(8.0),
        Element::apart(
            8,
            vec![
                stat_tile(words::gamepad_stat_radius(), &format!("{radius:.2}")),
                stat_tile(words::gamepad_stat_angle(), &angle),
            ],
        ),
        Element::gap(8.0),
        Element::apart(
            8,
            vec![
                stat_tile(words::gamepad_stat_dead_zone(), &dz_text),
                stat_tile(words::gamepad_stat_outer_range(), &outer_text),
            ],
        ),
        Element::gap(8.0),
        Element::prose(words::gamepad_stick_plot_hint(), Tone::Faint),
    ]);

    let body = if is_narrow {
        Element::stacked(vec![Element::middle(plot), Element::gap(12.0), stats])
    } else {
        Element::apart(16, vec![plot, Area::of("stick stats", stats).into()])
    };

    in_a_card::card(
        "live stick position",
        vec![Element::around(AROUND, AROUND, body)],
    )
}

fn stat_tile(label: &str, value: &str) -> Element<Message> {
    Area {
        ground: Ground::Well,
        around: (10.0, 8.0),
        ..Area::of(
            format!("stat {label}"),
            Element::stacked(vec![
                in_a_card::small(label, Tone::Faint),
                Element::gap(2.0),
                in_a_card::bold_words(value, ""),
            ]),
        )
    }
    .into()
}

fn fill_triggers(sheet: &mut Sheet, page: &GamepadPage, pad: &GamepadInfo, pad_settings: &Gamepad) {
    if pad.access.is_openable() {
        sheet.free("", live_triggers_card(pad, &page.state, pad_settings));
    }

    let id = pad.id.as_str().to_owned();

    sheet.card(
        words::gamepad_left_trigger(),
        None,
        trigger_rows(&id, true, &pad_settings.left_trigger),
    );
    sheet.card(
        words::gamepad_right_trigger(),
        None,
        trigger_rows(&id, false, &pad_settings.right_trigger),
    );

    let swap_row = {
        let is_on = pad_settings.swap_triggers;
        let undo = is_on.then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_gamepad(settings, &id, |pad| pad.swap_triggers = false);
            }))
        });

        setting_row(
            "both-triggers",
            words::gamepad_swap_triggers(),
            words::gamepad_swap_triggers_about(),
            Setting::Switch {
                is_on,
                turned: Message::Change(Change::by(move |settings| {
                    edit_gamepad(settings, &id, |pad| pad.swap_triggers = !is_on);
                })),
            },
            undo,
        )
    };

    sheet.card(words::gamepad_both_triggers(), None, vec![swap_row]);
}

fn live_triggers_card(pad: &GamepadInfo, state: &PadState, settings: &Gamepad) -> Element<Message> {
    let (lt_name, rt_name) = said::trigger_labels(pad.kind);

    in_a_card::card(
        "live triggers",
        vec![Element::around(
            AROUND,
            AROUND,
            Element::stacked(vec![
                trigger_meter(lt_name, state.left_trigger, &settings.left_trigger),
                Element::gap(12.0),
                trigger_meter(rt_name, state.right_trigger, &settings.right_trigger),
            ]),
        )],
    )
}

fn trigger_meter(
    name: &str,
    trigger: TriggerState,
    settings: &TriggerSettings,
) -> Element<Message> {
    let clean = settings.sanitized();
    let raw_pct = (trigger.raw * 100.0).round() as u32;
    let out_pct = (trigger.calibrated * 100.0).round() as u32;
    let inner = clean.inner_dead_zone as f32;
    let outer = clean.outer_dead_zone as f32;
    let raw = trigger.raw;
    let cal = trigger.calibrated;

    let gauge = Element::Drawn(Drawn {
        wide: None,
        tall: 22.0,
        draw: Rc::new(move |rect, on| draw_trigger_gauge(raw, cal, inner, outer, rect, on)),
    })
    .spoken(words::gamepad_trigger_live_spoken(
        name,
        out_pct.to_string(),
        raw_pct.to_string(),
    ));

    Element::stacked(vec![
        Element::apart(
            8,
            vec![
                Area::of(format!("trigger {name}"), in_a_card::bold_words(name, "")).into(),
                in_a_card::small(
                    words::gamepad_trigger_raw_output(out_pct.to_string(), raw_pct.to_string()),
                    Tone::Faint,
                ),
            ],
        ),
        Element::gap(6.0),
        gauge,
    ])
}

fn trigger_rows(id: &str, is_left: bool, settings: &TriggerSettings) -> Vec<Row> {
    let clean = settings.sanitized();
    let id = id.to_owned();

    let start_row = {
        let id = id.clone();
        let undo = (clean.inner_dead_zone > 0.0).then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_trigger(settings, &id, is_left, |trigger| {
                    trigger.inner_dead_zone = 0.0;
                });
            }))
        });

        setting_row(
            if is_left {
                "left-trigger"
            } else {
                "right-trigger"
            },
            words::gamepad_trigger_start(),
            words::gamepad_trigger_start_about(),
            Setting::Slider {
                of: if is_left {
                    "left trigger"
                } else {
                    "right trigger"
                }
                .to_owned(),
                number: Number {
                    value: clean.inner_dead_zone,
                    least: 0.0,
                    most: StickSettings::MAX_INNER_DEAD_ZONE,
                    step: 0.01,
                    unit: "%",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(move |value| {
                    let id = id.clone();
                    let next = ((value * 100.0).round() / 100.0)
                        .clamp(0.0, StickSettings::MAX_INNER_DEAD_ZONE);

                    Message::Change(Change::by(move |settings| {
                        edit_trigger(settings, &id, is_left, |trigger| {
                            trigger.inner_dead_zone = next;

                            if trigger.inner_dead_zone + trigger.outer_dead_zone
                                > StickSettings::MAX_COMBINED_DEAD_ZONE
                            {
                                trigger.outer_dead_zone = (StickSettings::MAX_COMBINED_DEAD_ZONE
                                    - trigger.inner_dead_zone)
                                    .max(0.0);
                            }
                        });
                    }))
                }),
            },
            undo,
        )
    };

    let end_row = {
        let id = id.clone();
        let undo = (clean.outer_dead_zone > 0.0).then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_trigger(settings, &id, is_left, |trigger| {
                    trigger.outer_dead_zone = 0.0;
                });
            }))
        });

        setting_row(
            if is_left {
                "left-trigger"
            } else {
                "right-trigger"
            },
            words::gamepad_trigger_end(),
            words::gamepad_trigger_end_about(),
            Setting::Slider {
                of: if is_left {
                    "left trigger"
                } else {
                    "right trigger"
                }
                .to_owned(),
                number: Number {
                    value: 1.0 - clean.outer_dead_zone,
                    least: 1.0 - StickSettings::MAX_OUTER_DEAD_ZONE,
                    most: 1.0,
                    step: 0.01,
                    unit: "%",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(move |value| {
                    let id = id.clone();
                    let next_outer = ((1.0 - value) * 100.0).round() / 100.0;
                    let next_outer = next_outer.clamp(0.0, StickSettings::MAX_OUTER_DEAD_ZONE);

                    Message::Change(Change::by(move |settings| {
                        edit_trigger(settings, &id, is_left, |trigger| {
                            let max_outer = (StickSettings::MAX_COMBINED_DEAD_ZONE
                                - trigger.inner_dead_zone)
                                .clamp(0.0, StickSettings::MAX_OUTER_DEAD_ZONE);

                            trigger.outer_dead_zone = next_outer.min(max_outer);
                        });
                    }))
                }),
            },
            undo,
        )
    };

    let curve_row = {
        let id = id.clone();
        let current = clean.curve;
        let text = said::curve_label(current);
        let undo = ((current - 1.0).abs() > 0.01).then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_trigger(settings, &id, is_left, |trigger| trigger.curve = 1.0);
            }))
        });
        let menu = Rc::new(move || {
            let entries = said::curve_options()
                .into_iter()
                .map(|(label, value)| {
                    let id = id.clone();

                    Entry {
                        means: Message::Change(Change::by(move |settings| {
                            edit_trigger(settings, &id, is_left, |trigger| trigger.curve = value);
                        })),
                        icon: if (value - current).abs() < 0.05 {
                            Icon::Check
                        } else {
                            Icon::Blank
                        },
                        text: label,
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    }
                })
                .collect();

            vec![entries]
        });

        setting_row(
            if is_left { "left-stick" } else { "right-stick" },
            words::gamepad_response_curve(),
            words::gamepad_response_curve_about(),
            Setting::Drops {
                text,
                drops: vde_toolkit::Drops::Menu(menu),
            },
            undo,
        )
    };

    let invert_row = {
        let id = id.clone();
        let is_on = clean.invert;
        let undo = is_on.then(|| {
            let id = id.clone();

            Message::Change(Change::by(move |settings| {
                edit_trigger(settings, &id, is_left, |trigger| trigger.invert = false);
            }))
        });

        setting_row(
            if is_left {
                "left-trigger"
            } else {
                "right-trigger"
            },
            words::gamepad_trigger_invert(),
            words::gamepad_trigger_invert_about(),
            Setting::Switch {
                is_on,
                turned: Message::Change(Change::by(move |settings| {
                    edit_trigger(settings, &id, is_left, |trigger| trigger.invert = !is_on);
                })),
            },
            undo,
        )
    };

    let mut rows = vec![start_row, end_row, curve_row, invert_row];

    if clean.range.is_some() {
        let reset = CardRow {
            least: CardRow::<Message>::ONE_LINE,
            named: Some(words::gamepad_reset_calibration().to_owned()),
            means: Some(Message::Change(Change::by(move |settings| {
                edit_trigger(settings, &id, is_left, |trigger| trigger.range = None);
            }))),
            ..CardRow::of(
                format!("reset trigger calibration {is_left}"),
                vec![
                    in_a_card::sign(Icon::TurnBack, Tone::Faint),
                    in_a_card::words(words::gamepad_reset_calibration(), ""),
                ],
            )
        };

        rows.push(Row::of(
            words::gamepad_reset_calibration(),
            "",
            reset.view(),
        ));
    }

    rows
}

fn setting_row(
    scope: &str,
    name: &str,
    about: &str,
    control: Setting<Message>,
    undo: Option<Message>,
) -> Row {
    let element = Area {
        least: CardRow::<Message>::TWO_LINES,
        ..Area::of(
            format!("row of {scope} {name}"),
            in_a_card::setting(Element::setting(name, about, control, undo)),
        )
    }
    .into();

    Row::of(name, about, element)
}

pub fn edit_gamepad(
    settings: &mut vde_config::Settings,
    id: &str,
    edit: impl FnOnce(&mut Gamepad),
) {
    let entry = settings.gamepads.entry(id.to_owned()).or_default();

    edit(entry);

    if entry.is_usual() {
        settings.gamepads.remove(id);
    }
}

fn edit_stick(
    settings: &mut vde_config::Settings,
    id: &str,
    is_left: bool,
    edit: impl FnOnce(&mut StickSettings),
) {
    edit_gamepad(settings, id, |pad| {
        if is_left {
            edit(&mut pad.left_stick);
        } else {
            edit(&mut pad.right_stick);
        }
    });
}

fn edit_trigger(
    settings: &mut vde_config::Settings,
    id: &str,
    is_left: bool,
    edit: impl FnOnce(&mut TriggerSettings),
) {
    edit_gamepad(settings, id, |pad| {
        if is_left {
            edit(&mut pad.left_trigger);
        } else {
            edit(&mut pad.right_trigger);
        }
    });
}
