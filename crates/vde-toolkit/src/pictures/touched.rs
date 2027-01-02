use std::rc::Rc;

use vde_config::TileSize;
use vde_core::Rgb;
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Entry, Icon, Number};

use super::{Camera, LOOKS};
use crate::{
    element::{Area, Choice, Drops, Element, Ground, Menus, Setting, Stepper, Tick, Ticked, Tone},
    quick::{Lead, Quick, Row, RowEnd, Slider, Switch, Title},
};

const SIZE: (u32, u32) = (420, 720);

fn number() -> Number {
    Number {
        value: 0.4,
        least: 0.0,
        most: 1.0,
        step: 0.01,
        unit: "%",
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: false,
    }
}

fn setting(name: &str, control: Setting<()>) -> Element<()> {
    Element::setting(name, "", control, None)
}

fn settings() -> Element<()> {
    let names = ["Small", "Usual", "Large"];
    let menu: Menus<()> = Rc::new(Vec::new);

    Element::around(
        12.0,
        12.0,
        Element::column(vec![
            Element::card(Element::column(vec![
                setting(
                    "A switch that is off",
                    Setting::Switch {
                        is_on: false,
                        turned: (),
                    },
                ),
                setting(
                    "A switch that is on",
                    Setting::Switch {
                        is_on: true,
                        turned: (),
                    },
                ),
                Element::setting(
                    "A switch that waits",
                    "Turning on…",
                    Setting::Turning {
                        is_on: true,
                        turned: (),
                    },
                    None,
                ),
                setting(
                    "A slider",
                    Setting::Slider {
                        of: String::new(),
                        number: number(),
                        slid: Rc::new(|_| ()),
                    },
                ),
                setting(
                    "A choice",
                    Setting::Choice {
                        options: names.map(|name| (name.to_owned(), ())).to_vec(),
                        chosen: Some(1),
                    },
                ),
                setting(
                    "Signs",
                    Setting::Icons {
                        options: vec![(Icon::Sun, ()), (Icon::Moon, ()), (Icon::Look, ())],
                        chosen: Some(1),
                    },
                ),
                setting(
                    "Colours",
                    Setting::Colours {
                        options: vec![
                            (Rgb::new(0xc4, 0xa7, 0xe7), ()),
                            (Rgb::new(0x8f, 0xc9, 0x8b), ()),
                            (Rgb::new(0xe5, 0x73, 0x7f), ()),
                        ],
                        chosen: Some(0),
                        more: Vec::new(),
                    },
                ),
                setting(
                    "A time",
                    Setting::Stepped(Stepper {
                        name: "A time".to_owned(),
                        text: "20:00".to_owned(),
                        leaf: "time",
                        wheeled: Rc::new(|_| ()),
                    }),
                ),
                setting(
                    "A drop-down",
                    Setting::Drops {
                        text: "Inter".to_owned(),
                        drops: Drops::Menu(Rc::clone(&menu)),
                    },
                ),
                Element::setting(
                    "A way back",
                    "",
                    Setting::Press {
                        text: "Change…".to_owned(),
                        means: Some(()),
                    },
                    Some(()),
                ),
            ])),
            Element::Tick(Tick {
                ticked: Ticked::Yes,
                text: "A box to tick".to_owned(),
                means: Some(()),
            }),
            Element::Segmented(
                names
                    .map(|name| Choice {
                        text: name.to_owned(),
                        tone: Tone::Plain,
                        means: (),
                    })
                    .to_vec(),
                Some(0),
            ),
            Element::row(vec![
                Element::icon(Icon::Trash, Some(())),
                Element::button("A button", ()),
                Element::main_button("The main one", ()),
            ]),
        ]),
    )
}

fn tile(icon: Icon, name: &str, about: &str, is_on: bool) -> Switch<()> {
    Switch {
        icon,
        name: name.to_owned(),
        about: about.to_owned(),
        is_on,
        is_working: false,
        failed: None,
        means: Some(()),
        deeper: Some(()),
        size: TileSize::Medium,
        menu: None,
    }
}

fn leaf() -> Element<()> {
    let tiles = vec![
        Quick::Switch(Switch {
            is_working: true,
            ..tile(Icon::Strong, "Wi-Fi", "Turning on…", true)
        })
        .into(),
        Quick::Switch(Switch {
            failed: Some("Bluetooth is not responding. Try again.".to_owned()),
            ..tile(Icon::NoBluetooth, "Bluetooth", "Not turned on", false)
        })
        .into(),
        Quick::Switch(tile(Icon::Airplane, "Airplane mode", "Off", false)).into(),
        Quick::Switch(tile(Icon::Moon, "Night light", "On", true)).into(),
    ];

    Element::around(
        10.0,
        10.0,
        Element::column(vec![
            Quick::Pairs(tiles).into(),
            Quick::Slider(Slider {
                key: "volume".to_owned(),
                lead: Lead::Press {
                    icon: Icon::Speaker,
                    means: Some(()),
                    told: "Mute".to_owned(),
                },
                number: number(),
                said: "40 %".to_owned(),
                is_muted: false,
                slid: Rc::new(|_| ()),
                end: Some((Icon::Right, (), "Sound".to_owned())),
                keeps_room: true,
            })
            .into(),
            Quick::Title(Title {
                name: "Wi-Fi".to_owned(),
                back: Some(()),
                turned: Some((true, ())),
                working: Some("Turning on…".to_owned()),
            })
            .into(),
            Quick::Row(Row {
                about: "Connecting…".to_owned(),
                end: RowEnd::Turning(true, ()),
                is_chosen: true,
                ..Row::of(Icon::Shield, "Work")
            })
            .into(),
            Quick::Row(Row {
                end: RowEnd::Switch(false, ()),
                ..Row::of(Icon::Unshielded, "Home")
            })
            .into(),
        ]),
    )
}

fn processes() -> Element<()> {
    let menu: Menus<()> = Rc::new(|| {
        vec![vec![Entry {
            means: (),
            icon: Icon::Trash,
            text: "End process".to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        }]]
    });
    let rows = (1..=8)
        .map(|place| {
            Area {
                ground: Ground::Clear,
                means: Some(()),
                menu: Some(Rc::clone(&menu)),
                least: 34.0,
                around: (12.0, 4.0),
                ..Area::of(
                    format!("process {place}"),
                    Element::row(vec![
                        Element::text(format!("process-{place}")),
                        Element::Spread,
                        Element::toned("1.2 %", Tone::Faint),
                    ]),
                )
            }
            .into()
        })
        .collect();

    Element::around(12.0, 12.0, Element::close(rows))
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_is_pointed_at_and_held_is_drawn_in_every_look() {
    const PLACES: [(&str, (f32, f32)); 12] = [
        ("off", (370.0, 99.0)),
        ("on", (370.0, 143.0)),
        ("waits", (370.0, 195.0)),
        ("slider", (200.0, 247.0)),
        ("choice", (352.0, 291.0)),
        ("signs", (359.0, 335.0)),
        ("colours", (332.0, 379.0)),
        ("time", (365.0, 423.0)),
        ("drops", (300.0, 467.0)),
        ("before", (272.0, 511.0)),
        ("tick", (100.0, 568.0)),
        ("button", (112.0, 644.0)),
    ];

    let camera = Camera::new();

    for look in [LOOKS[0], LOOKS[1]] {
        let mut window = camera.window(look, SIZE, settings);

        camera.takes("touched", look, &mut window);

        for (name, at) in PLACES {
            let mut window = camera.window(look, SIZE, settings);

            Camera::points(&mut window, at);
            camera.takes(&format!("touched-pointed-{name}"), look, &mut window);
            Camera::holds(&mut window, at);
            camera.takes(&format!("touched-held-{name}"), look, &mut window);
        }

        let mut window = camera.window(look, SIZE, settings);

        Camera::points(&mut window, PLACES[1].1);
        camera.takes_as_glass("touched-pointed", look, &mut window);

        let mut window = camera.window(look, (372, 420), leaf);

        camera.takes("waiting", look, &mut window);
        Camera::holds(&mut window, (200.0, 190.0));
        camera.takes("waiting-slid", look, &mut window);
        camera.takes_as_glass("waiting-slid", look, &mut window);

        let mut window = camera.window(look, (420, 360), processes);

        Camera::points(&mut window, (160.0, 130.0));
        window.points(Pointed::Pressed {
            button: PointerButton::Right,
            at: 0,
        });
        window.points(Pointed::Released {
            button: PointerButton::Right,
        });
        camera.takes("marked", look, &mut window);
    }
}
