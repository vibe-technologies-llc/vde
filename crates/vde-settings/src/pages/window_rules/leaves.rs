use std::rc::Rc;

use vde_config::OpensAs;
use vde_core::Picture;
use vde_programs::Entry as Program;
use vde_toolkit::{
    Area, Drawn, Element, Leaf, Pen, Text, Tone, Typing, Wide,
    widgets::{Icon, Rect, Size, Sketch},
};

use super::{
    ACROSS, Asked, CHOOSING, DOWN, HEIGHT, Id, MORE, NAMING, OPENING, Running, Thing, WIDTH, says,
    things::Group,
    view::{asked, changed, name_of, program_of},
};
use crate::{Message, SettingsApp, sheet::field, words};

const SOUGHT: &str = "sought in the leaf";
const SEARCH: f32 = 28.0;
const UNDER_THE_SEARCH: f32 = 6.0;
const HEADING: f32 = 26.0;

struct Choosable {
    tall: f32,
    means: Option<Message>,
    view: Element<Message>,
}

pub fn opens_above(leaf: &str) -> bool {
    leaf == MORE
}

pub fn leaf(app: &SettingsApp, name: &str) -> Option<Leaf<Message>> {
    match name {
        CHOOSING => Some(chooser(app, None)),
        NAMING => Some(chooser(app, Some(app.window_rules.open()?))),
        MORE => Some(more(app, app.window_rules.open()?)),
        OPENING => Some(shapes(app, app.window_rules.open()?)),
        WIDTH => Some(typed(app, WIDTH, words::rules_width())),
        HEIGHT => Some(typed(app, HEIGHT, words::rules_height())),
        ACROSS => Some(typed(app, ACROSS, words::rules_across())),
        DOWN => Some(typed(app, DOWN, words::rules_down())),
        _ => None,
    }
}

pub fn sign_of(icon: Icon) -> Pen {
    Rc::new(move |rect, on| {
        let wear = *on.wear;

        on.icon_within(rect, rect.width / on.of(1.0), icon, wear.faint, wear.lifted);
    })
}

pub fn picture_of(shape: OpensAs) -> Pen {
    Rc::new(move |rect, on| draw_shape(shape, rect, on))
}

fn draw_shape(shape: OpensAs, rect: Rect, on: &mut Sketch<'_>) {
    const TALL: f32 = 0.75;
    const INSIDE: f32 = 2.0;
    const BAR: f32 = 2.0;

    let wear = *on.wear;
    let thin = on.thin();
    let height = (rect.width * TALL).round();
    let screen = Rect::new(
        rect.x,
        (rect.y + (rect.height - height) / 2.0).round(),
        rect.width,
        height,
    );
    let within = screen.inset(on.of(INSIDE));
    let (half, middle) = ((within.width / 2.0).round(), (within.height / 2.0).round());
    let part = |x: f32, y: f32, width: f32, height: f32| {
        Rect::new(within.x + x, within.y + y, width, height)
    };

    let (right, below) = (within.width - half, within.height - middle);

    on.border(screen, wear.faint, on.of(2.0), thin);

    let filled = match shape {
        OpensAs::Normal => Some(within.inset(on.of(INSIDE))),
        OpensAs::Maximized => Some(within),
        OpensAs::FullScreen => Some(screen),
        OpensAs::Minimized => Some(part(
            0.0,
            within.height - on.of(BAR),
            within.width,
            on.of(BAR),
        )),
        OpensAs::LeftHalf => Some(part(0.0, 0.0, half, within.height)),
        OpensAs::RightHalf => Some(part(half, 0.0, right, within.height)),
        OpensAs::TopLeft => Some(part(0.0, 0.0, half, middle)),
        OpensAs::TopRight => Some(part(half, 0.0, right, middle)),
        OpensAs::BottomLeft => Some(part(0.0, middle, half, below)),
        OpensAs::BottomRight => Some(part(half, middle, right, below)),
    };

    if let Some(filled) = filled {
        on.fill(filled, wear.faint, thin);
    }
}

fn typed(app: &SettingsApp, leaf: &'static str, hint: &'static str) -> Leaf<Message> {
    const WIDE: f32 = 140.0;

    let typing = Typing {
        takes_the_keys: true,
        entered: Some(asked(Asked::Entered)),
        ..field(leaf, &app.window_rules.typed, hint, move |text| {
            asked(Asked::Type(leaf, text))
        })
    };

    Leaf {
        view: Element::Typing(typing),
        wide: WIDE,
        tallest: WIDE,
    }
}

fn search(app: &SettingsApp, hint: &'static str, entered: Option<Message>) -> Element<Message> {
    let typing = Typing {
        icon: Some(Icon::Search),
        takes_the_keys: true,
        entered,
        ..field(
            SOUGHT,
            &app.sought_in_the_leaf,
            hint,
            Message::SeekInTheLeaf,
        )
    };

    Element::around(0.0, UNDER_THE_SEARCH / 2.0, Element::Typing(typing))
}

fn words_of(app: &SettingsApp) -> Vec<String> {
    app.sought_in_the_leaf
        .split_whitespace()
        .map(str::to_lowercase)
        .collect()
}

fn is_found(said: &[&str], sought: &[String]) -> bool {
    let said = said.join(" ").to_lowercase();

    sought.iter().all(|word| said.contains(word))
}

fn chooser(app: &SettingsApp, renamed: Option<Id>) -> Leaf<Message> {
    const WIDE: f32 = 340.0;
    const ABOVE_AND_BELOW: f32 = 146.0;
    const LEAST_ROOM: f32 = 200.0;
    const AROUND: f32 = 10.0;

    let sought = words_of(app);
    let chosen = |program: String, running: Option<Box<Running>>| match renamed {
        Some(id) => asked(Asked::Rename(id, program)),
        None => asked(Asked::New(program, running)),
    };
    let mut rows = Vec::new();

    let can_pick = renamed.is_none() && !app.window_rules.is_unsighted;

    if can_pick && is_found(&[words::rules_pick(), words::rules_pick_about()], &sought) {
        rows.push(pick_row());
    }

    let open: Vec<Choosable> = app
        .window_rules
        .running
        .iter()
        .filter_map(|running| {
            let name = name_of(app, &running.program);

            is_found(&[&name, &running.title, &running.program], &sought).then(|| {
                let face = face_of(app, program_of(app, &running.program));
                let means = chosen(running.program.clone(), Some(Box::new(running.clone())));

                two_lines(
                    format!("window rule open {}", running.identifier),
                    face,
                    name,
                    &running.title,
                    means,
                )
            })
        })
        .collect();

    if !open.is_empty() {
        rows.push(heading(words::rules_open_now()));
        rows.extend(open);
    }

    let installed: Vec<Choosable> = app
        .shortcuts
        .programs
        .iter()
        .filter(|entry| is_found(&[&entry.name, &entry.id], &sought))
        .map(|entry| {
            let program = app
                .window_rules
                .running
                .iter()
                .find(|running| {
                    program_of(app, &running.program).is_some_and(|found| found.id == entry.id)
                })
                .map(|running| running.program.clone())
                .or_else(|| entry.window.clone())
                .unwrap_or_else(|| entry.id.clone());

            one_line(
                format!("window rule installed {}", entry.id),
                face_of(app, Some(entry)),
                entry.name.clone(),
                chosen(program, None),
            )
        })
        .collect();

    if !installed.is_empty() {
        rows.push(heading(words::rules_all_programs()));
        rows.extend(installed);
    }

    let entered = rows
        .iter()
        .find_map(|row| row.means.clone())
        .filter(|_| !sought.is_empty());
    let room = (app.window_rules.room.1 - ABOVE_AND_BELOW).max(LEAST_ROOM);
    let search_and_around = SEARCH + UNDER_THE_SEARCH + AROUND;
    let mut taken = 0.0;

    for row in &rows {
        if taken + row.tall > room - search_and_around {
            break;
        }

        taken += row.tall;
    }

    let list = Element::Several(
        vde_toolkit::Way::Flush,
        rows.into_iter().map(|row| row.view).collect(),
    );

    Leaf {
        view: Element::Several(
            vde_toolkit::Way::Flush,
            vec![
                search(app, words::rules_which(), entered),
                Element::scrolled("window rule programs", list),
            ],
        ),
        wide: WIDE,
        tallest: search_and_around + taken,
    }
}

fn face_of(app: &SettingsApp, program: Option<&Program>) -> Option<Picture> {
    program.and_then(|program| app.faces.of(Some(program)))
}

fn lead(face: Option<Picture>) -> Element<Message> {
    const SIDE: f32 = 20.0;

    let draw: Pen = match face {
        Some(face) => Rc::new(move |rect, on| on.picture(rect, &face)),

        None => Rc::new(|rect, on| {
            let wear = *on.wear;

            on.icon_within(rect, SIDE, Icon::Window, wear.faint, wear.raised);
        }),
    };

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw,
    })
}

fn row(key: String, tall: f32, means: Message, inner: Element<Message>) -> Choosable {
    const BESIDE: f32 = 8.0;

    Choosable {
        tall,
        view: Element::from(Area {
            least: tall,
            around: (BESIDE, 0.0),
            means: Some(means.clone()),
            ..Area::of(key, inner)
        }),
        means: Some(means),
    }
}

fn heading(text: &str) -> Choosable {
    const BESIDE: f32 = 8.0;

    let text = Element::Text(Text {
        text: text.to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: true,
    });

    Choosable {
        tall: HEADING,
        means: None,
        view: Element::from(Area {
            least: HEADING,
            around: (BESIDE, 0.0),
            ..Area::of("window rule heading", text)
        }),
    }
}

fn two_lines(
    key: String,
    face: Option<Picture>,
    name: String,
    about: &str,
    means: Message,
) -> Choosable {
    const TALL: f32 = 44.0;

    let about = Element::Text(Text {
        text: about.to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });
    let words = Element::Several(vde_toolkit::Way::Flush, vec![Element::text(name), about]);

    row(key, TALL, means, Element::row(vec![lead(face), words]))
}

fn one_line(key: String, face: Option<Picture>, name: String, means: Message) -> Choosable {
    const TALL: f32 = 30.0;

    row(
        key,
        TALL,
        means,
        Element::row(vec![lead(face), Element::text(name)]),
    )
}

fn pick_row() -> Choosable {
    const TALL: f32 = 44.0;
    const SIDE: f32 = 20.0;
    const SIGN: f32 = 18.0;

    let sign = Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(|rect, on| {
            let wear = *on.wear;

            on.icon_within(rect, SIGN, Icon::Crosshair, wear.accent_ink, wear.raised);
        }),
    });
    let about = Element::Text(Text {
        text: words::rules_pick_about().to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });
    let words = Element::Several(
        vde_toolkit::Way::Flush,
        vec![Element::text(words::rules_pick()), about],
    );

    row(
        "window rule pick".to_owned(),
        TALL,
        asked(Asked::Pick),
        Element::row(vec![sign, words]),
    )
}

fn setting_row(app: &SettingsApp, id: Id, thing: Thing) -> Element<Message> {
    const TALL: f32 = 28.0;
    const BESIDE: f32 = 8.0;
    const SIGN: f32 = 14.0;

    let is_set = app
        .window_rules
        .open()
        .filter(|open| *open == id)
        .and_then(|_| app.ruled_of(id))
        .is_some_and(|ruled| thing.is_set(ruled));
    let tone = if is_set { Tone::Accent } else { Tone::Plain };
    let sign = |icon: Icon| {
        Element::Drawn(Drawn {
            wide: Some(SIGN),
            tall: SIGN,
            draw: Rc::new(move |rect, on| {
                let wear = *on.wear;
                let ink = if is_set { wear.accent_ink } else { wear.faint };

                on.icon_within(rect, SIGN, icon, ink, wear.raised);
            }),
        })
    };
    let means = if is_set {
        asked(Asked::Show(thing))
    } else {
        asked(Asked::Add(id, thing))
    };

    let mut parts = vec![
        sign(thing.icon()),
        Element::toned(thing.name(), tone),
        Element::Spread,
    ];

    if is_set {
        parts.push(sign(Icon::Check));
    }

    let row = Element::from(Area {
        least: TALL,
        around: (BESIDE, 0.0),
        means: Some(means),
        ..Area::of(format!("window rule find {thing:?}"), Element::row(parts))
    });

    Element::LookedAt(Rc::new(move |_| asked(Asked::Point(thing))), Box::new(row))
}

fn more(app: &SettingsApp, id: Id) -> Leaf<Message> {
    const WIDE: f32 = 470.0;
    const NARROW: f32 = 270.0;
    const TALLEST: f32 = 560.0;
    const NARROWER_THAN: f32 = 760.0;
    const BELOW_THE_WINDOW: f32 = 120.0;
    const FOOT: f32 = 40.0;

    let sought = words_of(app);
    let has_screens = !app.screens.here.is_empty();
    let is_offered = |thing: &Thing| *thing != Thing::Screen || has_screens;
    let rows = |group: Group| -> Vec<Element<Message>> {
        Thing::of(group)
            .iter()
            .copied()
            .filter(is_offered)
            .map(|thing| setting_row(app, id, thing))
            .collect()
    };
    let column = |groups: &[(Group, &str)]| {
        let mut parts = Vec::new();

        for (group, name) in groups {
            parts.push(heading(name).view);
            parts.extend(rows(*group));
        }

        Element::Several(vde_toolkit::Way::Flush, parts)
    };
    let opens = (Group::Opens, words::rules_group_opens());
    let games = (Group::Games, words::rules_group_games());
    let always = (Group::Always, words::rules_group_always());
    let is_narrow = app.window_rules.room.0 > 0.0 && app.window_rules.room.0 < NARROWER_THAN;

    let found: Vec<Thing> = Thing::ALL
        .into_iter()
        .filter(is_offered)
        .filter(|thing| thing.is_found_by(&sought))
        .collect();
    let entered = found.first().filter(|_| !sought.is_empty()).map(|thing| {
        let is_set = app.ruled_of(id).is_some_and(|ruled| thing.is_set(ruled));

        if is_set {
            asked(Asked::Show(*thing))
        } else {
            asked(Asked::Add(id, *thing))
        }
    });

    let body = if !sought.is_empty() {
        if found.is_empty() {
            Element::prose(words::rules_find_none(), Tone::Faint)
        } else {
            Element::Several(
                vde_toolkit::Way::Flush,
                found
                    .into_iter()
                    .map(|thing| setting_row(app, id, thing))
                    .collect(),
            )
        }
    } else if is_narrow {
        column(&[opens, always, games])
    } else {
        Element::beside(vec![column(&[opens, games]), column(&[always])])
    };
    let about = app
        .window_rules
        .pointed
        .map_or("", |thing| thing.about())
        .to_owned();
    let foot = Element::from(Area {
        least: FOOT,
        around: (8.0, 0.0),
        ..Area::of(
            "window rule about",
            Element::Prose(Text {
                text: about,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        )
    });
    let tallest = if app.window_rules.room.1 > 0.0 {
        (app.window_rules.room.1 - BELOW_THE_WINDOW).min(TALLEST)
    } else {
        TALLEST
    };
    let body = if is_narrow || !sought.is_empty() {
        Element::scrolled("window rule settings", body)
    } else {
        body
    };

    Leaf {
        view: Element::Several(
            vde_toolkit::Way::Flush,
            vec![
                search(app, words::rules_find(), entered),
                body,
                Element::Rule,
                foot,
            ],
        ),
        wide: if is_narrow { NARROW } else { WIDE },
        tallest,
    }
}

fn shapes(app: &SettingsApp, id: Id) -> Leaf<Message> {
    const WIDE: f32 = 240.0;
    const TALL: f32 = 30.0;
    const SIDE: f32 = 16.0;
    const BESIDE: f32 = 8.0;
    const TALLEST: f32 = 420.0;

    let chosen = app.ruled_of(id).and_then(|ruled| ruled.opens_as);
    let rows = [
        OpensAs::Normal,
        OpensAs::Maximized,
        OpensAs::FullScreen,
        OpensAs::Minimized,
        OpensAs::LeftHalf,
        OpensAs::RightHalf,
        OpensAs::TopLeft,
        OpensAs::TopRight,
        OpensAs::BottomLeft,
        OpensAs::BottomRight,
    ]
    .into_iter()
    .map(|shape| {
        let picture = Element::Drawn(Drawn {
            wide: Some(SIDE),
            tall: SIDE,
            draw: picture_of(shape),
        });
        let mut parts = vec![
            picture,
            Element::text(says::opens_as(shape)),
            Element::Spread,
        ];

        if chosen == Some(shape) {
            parts.push(lead_of_the_chosen());
        }

        let means = changed(id, move |rule| rule.ruled.opens_as = Some(shape));

        Element::from(Area {
            least: TALL,
            around: (BESIDE, 0.0),
            wide: Wide::Stretched,
            means: Some(asked(Asked::Taken(Box::new(means)))),
            ..Area::of(format!("window rule shape {shape:?}"), Element::row(parts))
        })
    })
    .collect();

    Leaf {
        view: Element::scrolled(
            "window rule shapes",
            Element::Several(vde_toolkit::Way::Flush, rows),
        ),
        wide: WIDE,
        tallest: TALLEST,
    }
}

fn lead_of_the_chosen() -> Element<Message> {
    const SIDE: f32 = 14.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(|rect, on| {
            let wear = *on.wear;

            on.icon_within(rect, SIDE, Icon::Check, wear.accent_ink, wear.raised);
        }),
    })
}
