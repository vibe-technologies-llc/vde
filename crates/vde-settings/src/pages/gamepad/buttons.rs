use std::rc::Rc;

use vde_config::{Gamepad, GamepadButton};
use vde_pads::{GamepadInfo, keycode_for_button};
use vde_toolkit::{
    Area, Drawn, Element, Ground, Tone, Wide,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};
use vde_words::common;

use super::{
    Asked, GamepadPage,
    draw::{PadLook, draw_pad},
    message, said,
    sticks::edit_gamepad,
};
use crate::{
    Message,
    sheet::{Change, Row, Sheet},
    words,
};

const AROUND: f32 = 14.0;
const MINI_WIDE: f32 = 278.0;
const MINI_TALL: f32 = 132.0;

pub fn fill(
    sheet: &mut Sheet,
    page: &GamepadPage,
    pad: &GamepadInfo,
    pad_settings: &Gamepad,
    is_narrow: bool,
) {
    sheet.free("", mini_preview_card(page, pad, is_narrow));

    let buttons = buttons_for(pad, pad_settings);
    let rows: Vec<Row> = buttons
        .iter()
        .map(|&button| button_row(page, pad, pad_settings, button, &buttons, is_narrow))
        .collect();

    sheet.card("", None, rows);
    sheet.free(
        "",
        Element::prose(words::gamepad_reach_buttons(), Tone::Faint),
    );
}

pub fn buttons_for(pad: &GamepadInfo, settings: &Gamepad) -> Vec<GamepadButton> {
    const BASE: [GamepadButton; 17] = [
        GamepadButton::South,
        GamepadButton::East,
        GamepadButton::West,
        GamepadButton::North,
        GamepadButton::LeftBumper,
        GamepadButton::RightBumper,
        GamepadButton::LeftTrigger,
        GamepadButton::RightTrigger,
        GamepadButton::LeftStick,
        GamepadButton::RightStick,
        GamepadButton::DpadUp,
        GamepadButton::DpadDown,
        GamepadButton::DpadLeft,
        GamepadButton::DpadRight,
        GamepadButton::Back,
        GamepadButton::Start,
        GamepadButton::Guide,
    ];
    const EXTRA: [GamepadButton; 6] = [
        GamepadButton::Share,
        GamepadButton::Touchpad,
        GamepadButton::Paddle1,
        GamepadButton::Paddle2,
        GamepadButton::Paddle3,
        GamepadButton::Paddle4,
    ];

    let mut list = BASE.to_vec();

    for button in EXTRA {
        let supported = keycode_for_button(button, pad.convention)
            .is_some_and(|code| pad.supported_keys.has(code.0));
        let mapped = settings.buttons.contains_key(&button)
            || settings.buttons.values().any(|&target| target == button);

        if supported || mapped {
            list.push(button);
        }
    }

    list
}

fn mini_preview_card(page: &GamepadPage, pad: &GamepadInfo, is_narrow: bool) -> Element<Message> {
    let look = PadLook::from_state(
        pad.kind,
        pad.face_labels,
        &page.state,
        page.listening_button,
        true,
    );
    let kept = page.kept_mini.clone();

    let diagram = Element::Drawn(Drawn {
        wide: Some(MINI_WIDE),
        tall: MINI_TALL,
        draw: Rc::new(move |rect, on| draw_pad(&look, rect, &kept, on)),
    })
    .spoken(words::gamepad_preview_spoken(&pad.name));

    let (title, about) = match page.listening_button {
        Some(button) => (
            words::gamepad_mapping_selected_title(said::button_name(button, pad)),
            words::gamepad_mapping_selected_about(),
        ),
        None => (
            words::gamepad_mapping_choose_title().to_owned(),
            words::gamepad_mapping_choose_about(),
        ),
    };

    let text = Element::stacked(vec![
        in_a_card::bold_words(title, ""),
        Element::gap(4.0),
        Element::prose(about, Tone::Faint),
    ]);

    let body = if is_narrow {
        Element::stacked(vec![Element::middle(diagram), Element::gap(10.0), text])
    } else {
        Element::apart(16, vec![diagram, Area::of("mapping prompt", text).into()])
    };

    in_a_card::card(
        "button mapping preview",
        vec![Element::around(AROUND, AROUND, body)],
    )
}

fn button_row(
    page: &GamepadPage,
    pad: &GamepadInfo,
    pad_settings: &Gamepad,
    button: GamepadButton,
    all_buttons: &[GamepadButton],
    is_narrow: bool,
) -> Row {
    let name = said::button_name(button, pad);
    let short = said::button_short(button, pad);
    let is_listening = page.listening_button == Some(button);
    let mapped = pad_settings.buttons.get(&button).copied();
    let pad_id = pad.id.as_str().to_owned();

    if is_listening {
        let choose_menu = {
            let pad = pad.clone();
            let all = all_buttons.to_vec();
            let pad_id = pad_id.clone();

            Rc::new(move || {
                let entries = all
                    .iter()
                    .map(|&target| {
                        let is_current = mapped.unwrap_or(button) == target;
                        let pad_id = pad_id.clone();

                        Entry {
                            means: message(Asked::AssignButton {
                                pad_id,
                                from: button,
                                to: target,
                            }),
                            icon: if is_current { Icon::Check } else { Icon::Blank },
                            text: said::button_name(target, &pad).to_owned(),
                            about: String::new(),
                            chords: Vec::new(),
                            marked: None,
                        }
                    })
                    .collect();

                vec![entries]
            })
        };

        let choose_btn = Element::from(Area {
            ground: Ground::Button,
            wide: Wide::Snug,
            around: (10.0, 0.0),
            least: 28.0,
            menu: Some(choose_menu),
            ..Area::of(
                format!("choose target {}", button.key()),
                Element::apart(
                    6,
                    vec![
                        Element::toned(words::gamepad_mapping_choose(), Tone::Plain),
                        in_a_card::small_sign(Icon::Down, Tone::Faint),
                    ],
                ),
            )
        })
        .called(words::gamepad_mapping_choose());

        let cancel_btn = in_a_card::button(
            format!("cancel listen {}", button.key()),
            common::cancel(),
            (Tone::Plain, None),
            Some(message(Asked::CancelListen)),
        );

        let press_pill = Area {
            ground: Ground::Opened,
            wide: Wide::Snug,
            around: (10.0, 4.0),
            least: 26.0,
            ..Area::of(
                format!("listening {}", button.key()),
                in_a_card::small(words::gamepad_mapping_press_button(), Tone::Accent),
            )
        };

        let foot = if is_narrow {
            Element::stacked(vec![
                Element::prose(words::gamepad_mapping_waiting(), Tone::Faint),
                Element::gap(8.0),
                Element::apart(8, vec![choose_btn, cancel_btn]),
            ])
        } else {
            Element::apart(
                8,
                vec![
                    Area::of(
                        format!("waiting hint {}", button.key()),
                        Element::prose(words::gamepad_mapping_waiting(), Tone::Faint),
                    )
                    .into(),
                    choose_btn,
                    cancel_btn,
                ],
            )
        };

        let opened = in_a_card::opened(
            format!("mapping row {}", button.key()),
            vec![Element::around(
                12.0,
                10.0,
                Element::stacked(vec![
                    Element::apart(8, vec![in_a_card::bold_words(name, ""), press_pill.into()]),
                    Element::gap(8.0),
                    foot,
                ]),
            )],
        );

        return Row::of(name, words::gamepad_mapping_waiting(), opened);
    }

    let mut parts: Vec<Element<Message>> = vec![in_a_card::words(name, "")];
    let about: String;

    if let Some(target) = mapped {
        let target_name = said::button_name(target, pad);
        let reset_id = pad_id.clone();

        about = target_name.to_owned();
        parts.push(
            Element::icon(
                Icon::TurnBack,
                Some(Message::Change(Change::by(move |settings| {
                    edit_gamepad(settings, &reset_id, |pad| {
                        pad.buttons.remove(&button);
                    });
                }))),
            )
            .told(words::gamepad_mapping_reset_one(name)),
        );
        parts.push(
            Area {
                ground: Ground::Opened,
                wide: Wide::Snug,
                around: (10.0, 3.0),
                least: 24.0,
                ..Area::of(
                    format!("mapped chip {}", button.key()),
                    in_a_card::small(target_name, Tone::Accent),
                )
            }
            .into(),
        );
    } else {
        about = words::gamepad_mapping_default(short);
        parts.push(in_a_card::small(&about, Tone::Faint));
    }

    let row = CardRow {
        least: CardRow::<Message>::ONE_LINE,
        named: Some(format!("{name}, {about}")),
        means: Some(message(Asked::StartListen(button))),
        ..CardRow::of(format!("button row {}", button.key()), parts)
    };

    Row::of(name, &about, row.view())
}
