use vde_config::{Gamepad, Page};
use vde_pads::{Access, GamepadInfo, PadState};
use vde_toolkit::{
    Area, Button, Drawn, Element, Ground, Tone, Wide,
    in_a_card::{self, CardRow},
    widgets::Icon,
};

use super::{
    Asked, Depth, GamepadPage,
    draw::{KeptPad, PadLook, draw_pad},
    message, said,
};
use crate::{
    Message,
    sheet::{Row, Sheet},
    words,
};

const LOWER: f32 = 150.0;
const AROUND: f32 = 14.0;
const PREVIEW_TALL: f32 = 224.0;
const NARROW_PREVIEW_TALL: f32 = 160.0;

pub fn fill(sheet: &mut Sheet, page: &GamepadPage, pad_settings: &Gamepad, is_narrow: bool) {
    if page.pads.is_empty() {
        let told = (words::gamepad_none(), words::gamepad_none_about());
        let bluetooth = Element::Button(Button {
            text: words::gamepad_open_bluetooth().to_owned(),
            icon: Some(Icon::Bluetooth),
            is_main: false,
            means: Some(Message::Turn(Page::Bluetooth)),
        });

        sheet.free(
            "",
            in_a_card::hollow(
                "no gamepad connected",
                (Ground::Clear, LOWER),
                in_a_card::sign_of(32.0, Icon::Games, Tone::Faint),
                told,
            ),
        );
        sheet.free("", Element::middle(bluetooth));
        return;
    }

    if page.pads.len() > 1 {
        let rows: Vec<Row> = page
            .pads
            .iter()
            .map(|pad| selector_row(pad, page.is_selected(pad)))
            .collect();

        sheet.card("", None, rows);
    }

    let Some(pad) = page.selected_pad() else {
        return;
    };

    if page.pads.len() == 1 {
        let battery = page.state.battery.or(pad.battery);

        sheet.free(
            "",
            Element::prose(said::pad_subtitle(pad, battery), Tone::Faint),
        );
    }

    let access = page.access_of(pad);

    if !access.is_openable() {
        sheet.free("", access_error_card(access));
    } else {
        if access == Access::ReadOnly {
            sheet.free("", readonly_notice());
        }

        sheet.free(
            "",
            preview_card(pad, &page.state, &page.kept_pad, is_narrow),
        );
    }

    let sticks_row = {
        let title = words::gamepad_sticks_and_triggers();
        let about = said::sticks_summary(pad_settings);

        let row = CardRow {
            least: CardRow::<Message>::TWO_LINES,
            named: Some(format!("{title}, {about}")),
            means: Some(message(Asked::Open(Depth::Sticks))),
            ..CardRow::of(
                "sticks and triggers",
                vec![
                    in_a_card::sign(Icon::Crosshair, Tone::Faint),
                    in_a_card::words(title, &about),
                    in_a_card::small_sign(Icon::Right, Tone::Faint),
                ],
            )
        };

        Row::of(title, &about, row.view())
    };

    let buttons_row = {
        let title = words::gamepad_button_mapping();
        let about = said::buttons_summary(pad_settings, pad);

        let row = CardRow {
            least: CardRow::<Message>::TWO_LINES,
            named: Some(format!("{title}, {about}")),
            means: Some(message(Asked::Open(Depth::Buttons))),
            ..CardRow::of(
                "button mapping",
                vec![
                    in_a_card::sign(Icon::Games, Tone::Faint),
                    in_a_card::words(title, &about),
                    in_a_card::small_sign(Icon::Right, Tone::Faint),
                ],
            )
        };

        Row::of(title, &about, row.view())
    };

    sheet.card(
        words::gamepad_configure(),
        None,
        vec![sticks_row, buttons_row],
    );
}

fn selector_row(pad: &GamepadInfo, is_selected: bool) -> Row {
    let detail = said::row_detail(pad);
    let tone = if is_selected {
        Tone::Accent
    } else {
        Tone::Faint
    };

    let mut parts = vec![
        in_a_card::sign(said::bus_icon(pad.bus), tone),
        if is_selected {
            in_a_card::bold_words(&pad.name, "")
        } else {
            in_a_card::words(&pad.name, "")
        },
        in_a_card::small(&detail, Tone::Faint),
    ];

    if let Some(battery) = pad.battery {
        parts.push(in_a_card::small_sign(
            said::battery_icon(battery),
            if battery.percent <= 20 {
                Tone::Warning
            } else {
                Tone::Success
            },
        ));
        parts.push(in_a_card::small(
            words::gamepad_battery(battery.percent.to_string()),
            Tone::Faint,
        ));
    }

    parts.push(in_a_card::radio(is_selected));

    let row = CardRow {
        least: CardRow::<Message>::ONE_LINE,
        named: Some(format!("{}, {detail}", pad.name)),
        means: (!is_selected).then(|| message(Asked::Select(pad.connection_key.clone()))),
        ..CardRow::of(format!("gamepad {}", pad.connection_key), parts)
    };

    Row::of(&pad.name, &detail, row.view())
}

fn access_error_card(access: Access) -> Element<Message> {
    let (title, about) = said::access_error(access);

    in_a_card::card(
        "gamepad access error",
        vec![Element::around(
            AROUND,
            AROUND,
            Element::apart(
                12,
                vec![
                    in_a_card::sign(Icon::Warning, Tone::Warning),
                    Element::stacked(vec![
                        in_a_card::bold_words(title, ""),
                        Element::gap(4.0),
                        Element::prose(about, Tone::Faint),
                    ]),
                ],
            ),
        )],
    )
}

fn readonly_notice() -> Element<Message> {
    in_a_card::card(
        "gamepad read-only notice",
        vec![Element::around(
            AROUND,
            10.0,
            Element::apart(
                10,
                vec![
                    in_a_card::sign(Icon::Info, Tone::Warning),
                    Element::prose(words::gamepad_access_readonly(), Tone::Warning),
                ],
            ),
        )],
    )
}

fn preview_card(
    pad: &GamepadInfo,
    state: &PadState,
    kept: &KeptPad,
    is_narrow: bool,
) -> Element<Message> {
    let look = PadLook::from_state(pad.kind, pad.face_labels, state, None, false);
    let kept_clone = kept.clone();

    let diagram = Element::Drawn(Drawn {
        wide: None,
        tall: if is_narrow {
            NARROW_PREVIEW_TALL
        } else {
            PREVIEW_TALL
        },
        draw: std::rc::Rc::new(move |rect, on| draw_pad(&look, rect, &kept_clone, on)),
    })
    .spoken(words::gamepad_preview_spoken(&pad.name));

    let divider = Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: std::rc::Rc::new(|rect, on| {
            on.fill(rect, on.wear.line, 0.0);
        }),
    });

    let foot = preview_footer(pad, state, is_narrow);

    in_a_card::card(
        "gamepad preview",
        vec![Element::around(
            AROUND,
            AROUND,
            Element::stacked(vec![
                diagram,
                Element::gap(10.0),
                divider,
                Element::gap(10.0),
                foot,
            ]),
        )],
    )
}

fn preview_footer(pad: &GamepadInfo, state: &PadState, is_narrow: bool) -> Element<Message> {
    let left_xy = said::signed_pair(state.left_stick.calibrated.x, state.left_stick.calibrated.y);
    let right_xy = said::signed_pair(
        state.right_stick.calibrated.x,
        state.right_stick.calibrated.y,
    );

    if !said::is_active(state) {
        let coords = format!("L {left_xy} · R {right_xy}");

        if is_narrow {
            return Element::stacked(vec![
                in_a_card::small(coords, Tone::Faint),
                Element::gap(4.0),
                in_a_card::small(words::gamepad_at_rest(), Tone::Faint),
            ]);
        }

        return Element::apart(
            12,
            vec![
                Area::of("rest coords", in_a_card::small(coords, Tone::Faint)).into(),
                in_a_card::small(words::gamepad_at_rest(), Tone::Faint),
            ],
        );
    }

    let (lt_label, rt_label) = said::trigger_labels(pad.kind);
    let mut chips: Vec<Element<Message>> =
        vec![in_a_card::small(words::gamepad_active(), Tone::Faint)];

    for &button in state.buttons.iter().take(6) {
        chips.push(active_chip(said::button_short(button, pad), true));
    }

    let lt_pct = (state.left_trigger.calibrated * 100.0).round() as u32;
    let rt_pct = (state.right_trigger.calibrated * 100.0).round() as u32;

    if lt_pct > 2 {
        chips.push(active_chip(format!("{lt_label} {lt_pct} %"), false));
    }

    if rt_pct > 2 {
        chips.push(active_chip(format!("{rt_label} {rt_pct} %"), false));
    }

    let coords = format!("L {left_xy} · R {right_xy}");
    let chips_row = Element::apart(6, chips);

    if is_narrow {
        Element::stacked(vec![
            chips_row,
            Element::gap(6.0),
            in_a_card::small(coords, Tone::Faint),
        ])
    } else {
        Element::apart(
            12,
            vec![
                Area::of("active inputs", chips_row).into(),
                in_a_card::small(coords, Tone::Faint),
            ],
        )
    }
}

fn active_chip(text: impl Into<String>, is_strong: bool) -> Element<Message> {
    let text = text.into();

    Area {
        ground: if is_strong {
            Ground::Button
        } else {
            Ground::Opened
        },
        wide: Wide::Snug,
        around: (8.0, 2.0),
        least: 22.0,
        ..Area::of(
            format!("active chip {text}"),
            in_a_card::small(text, if is_strong { Tone::Accent } else { Tone::Plain }),
        )
    }
    .into()
}
