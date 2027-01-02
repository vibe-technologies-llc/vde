use std::rc::Rc;

use vde_config::{
    Allowed, Bar, Kinds, Large, OnDesktop, OpensAs, OpensAt, Page, Reads, Rule, Ruled,
};
use vde_programs::Entry as Program;
use vde_toolkit::{
    Area, Button, Drawn, Element, Fold, Folded, Ground, Menus, Room, Setting, Stepper, Text, Tone,
    Typing, Wide, in_a_card,
    widgets::{Entry, Icon, Number, Size},
};
use vde_words::common;

use super::{
    ACROSS, Asked, CHOOSING, DOWN, Edit, HEIGHT, Id, MORE, NAMING, OPENING, Thing, WIDTH,
    leaves::picture_of, says,
};
use crate::{
    Message, SettingsApp,
    pages::{below_a_head, title_of},
    sheet::field,
    words,
};

const SIGN: f32 = 14.0;
const PRESSED: f32 = 28.0;
const BETWEEN_CONTROLS: f32 = 12.0;
const BETWEEN_CHIPS: f32 = 6.0;
const SIGN_OF_A_VALUE: f32 = 18.0;
const WIDE_CONTROL: f32 = 220.0;

enum Shows {
    Menu(Menus<Message>),
    Leaf(&'static str),
}

pub fn page(app: &SettingsApp) -> Element<Message> {
    if app.settings.rules.is_empty() {
        return empty(app.window_rules.is_unsighted);
    }

    let state = &app.window_rules;
    let pick = (!state.is_unsighted).then(|| {
        in_a_card::acting(
            "pick a window",
            Icon::Crosshair,
            words::rules_pick(),
            asked(Asked::Pick),
        )
    });
    let new = Element::apart(8, pick.into_iter().chain([new_rule()]).collect());

    let mut parts = Vec::from_iter(warning(state.is_unsighted));

    parts.push(list(app));

    if app.settings.rules.len() > 1 {
        parts.push(Element::prose(words::rules_order(), Tone::Faint));
    }

    below_the_title(Some(new), parts)
}

pub fn foot(app: &SettingsApp) -> Option<Element<Message>> {
    let deleted = app.window_rules.deleted.as_ref()?;

    Some(Element::row(vec![
        Element::text(words::rules_deleted(&deleted.name)),
        Element::Spread,
        Element::button(words::rules_undo(), asked(Asked::Undo)),
    ]))
}

pub fn name_of(app: &SettingsApp, program: &str) -> String {
    match program_of(app, program) {
        Some(entry) => entry.name.clone(),
        None if program.is_empty() => "—".to_owned(),
        None => program.to_owned(),
    }
}

pub fn program_of<'a>(app: &'a SettingsApp, program: &str) -> Option<&'a Program> {
    let plain = program.strip_suffix(".desktop").unwrap_or(program);

    vde_programs::of_a_window(&app.shortcuts.programs, plain)
}

pub fn key_of_the_card(id: Id) -> String {
    format!("{} card", id.key())
}

pub fn key_of_the_sign(thing: Thing) -> String {
    format!("window rule out {thing:?}")
}

pub fn asked(asked: Asked) -> Message {
    Message::WindowRules(asked)
}

pub fn changed(id: Id, edit: impl Fn(&mut Rule) + Send + Sync + 'static) -> Message {
    asked(Asked::Change(id, Edit::new(edit)))
}

fn written(id: Id, edit: impl Fn(&mut Rule) + Send + Sync + 'static) -> Message {
    asked(Asked::Write(id, Edit::new(edit)))
}

fn below_the_title(
    end: Option<Element<Message>>,
    parts: Vec<Element<Message>>,
) -> Element<Message> {
    below_a_head(
        "head of the window rules",
        title_of(Page::WindowRules.name(), end),
        Element::column(parts),
    )
}

fn new_rule() -> Element<Message> {
    Element::Button(Button {
        text: words::rules_new().to_owned(),
        icon: Some(Icon::Plus),
        is_main: true,
        means: Some(asked(Asked::Choose)),
    })
    .raises(CHOOSING)
}

fn warning(is_unsighted: bool) -> Option<Element<Message>> {
    is_unsighted.then(|| Element::prose(words::rules_windows_unseen(), Tone::Warning))
}

fn empty(is_unsighted: bool) -> Element<Message> {
    const ABOVE: f32 = 130.0;
    const LARGE_SIGN: f32 = 40.0;
    const MOST: f32 = 380.0;

    let pick = (!is_unsighted).then(|| {
        Element::Button(Button {
            text: words::rules_pick().to_owned(),
            icon: Some(Icon::Crosshair),
            is_main: false,
            means: Some(asked(Asked::Pick)),
        })
    });
    let sign = Element::Drawn(Drawn {
        wide: Some(LARGE_SIGN),
        tall: LARGE_SIGN,
        draw: Rc::new(|rect, on| {
            let wear = *on.wear;

            on.icon_within(rect, LARGE_SIGN, Icon::Rows, wear.faint, wear.ground);
        }),
    });
    let said = Element::Centred(Text {
        text: words::rules_none_about().to_owned(),
        tone: Tone::Faint,
        ..Text::default()
    });
    let none = Element::Centred(Text {
        text: words::rules_none().to_owned(),
        is_bold: true,
        ..Text::default()
    });

    let buttons = pick.into_iter().chain([new_rule()]).collect();
    let mut parts = Vec::from_iter(warning(is_unsighted));

    parts.push(Element::around(
        0.0,
        ABOVE,
        Element::column(vec![
            Element::Middle(Box::new(sign)),
            none,
            Element::row(vec![
                Element::Spread,
                Element::at_most(MOST, said),
                Element::Spread,
            ]),
            Element::Middle(Box::new(Element::row(buttons))),
        ]),
    ));

    below_the_title(None, parts)
}

fn list(app: &SettingsApp) -> Element<Message> {
    let folds = app
        .window_rules
        .ids
        .iter()
        .zip(&app.settings.rules)
        .map(|(id, rule)| fold(app, *id, rule))
        .collect();

    Element::Folding(folds)
}

fn fold(app: &SettingsApp, id: Id, rule: &Rule) -> Fold<Message> {
    let entry = program_of(app, &rule.program);
    let is_running = app
        .window_rules
        .running
        .iter()
        .any(|running| rule.is_of_program(&running.program));

    let is_gone = !app.shortcuts.programs.is_empty()
        && !rule.program.is_empty()
        && entry.is_none()
        && !is_running;

    let name = name_of(app, &rule.program);
    let aside = match (rule.title.as_str(), rule.title_reads, rule.windows) {
        ("", _, Kinds::All) => String::new(),
        ("", _, Kinds::Main) => words::rules_windows_main().to_owned(),
        ("", _, Kinds::Dialogs) => words::rules_windows_dialogs().to_owned(),
        (title, Reads::Exactly, _) => words::rules_title_is(title),
        (title, Reads::Within, _) => words::rules_title_has(title),
    };
    let about = if rule.ruled.is_empty() {
        words::rules_nothing().to_owned()
    } else {
        says::sentence(&rule.ruled, &app.screens.here)
    };
    let delete = Entry {
        means: asked(Asked::Delete(id)),
        icon: Icon::Trash,
        text: words::rules_delete().to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };

    Fold {
        key: id.key(),
        icon: Icon::Window,
        picture: entry.and_then(|entry| app.faces.of(Some(entry))),
        switch: words::rules_use(&name),
        name,
        aside,
        warning: if is_gone {
            words::rules_gone().to_owned()
        } else {
            String::new()
        },
        about,
        is_on: rule.is_on,
        means: asked(Asked::Open(id)),
        turned: asked(Asked::Turn(id)),
        carried: Rc::new(move |shuffle| asked(Asked::Carry(id, shuffle))),
        menu: Some(Rc::new(move || vec![vec![delete.clone()]])),
        shows: (app.window_rules.open == Some(id)).then(|| below(app, id, rule)),
    }
}

fn below(app: &SettingsApp, id: Id, rule: &Rule) -> Vec<Folded<Message>> {
    let mut parts = vec![
        program_row(app, rule),
        kinds_row(id, rule),
        title_row_of_the_rule(id, rule),
    ];

    for thing in Thing::ALL {
        if !thing.is_set(&rule.ruled) {
            continue;
        }

        parts.push(Folded::Row {
            name: thing.name().to_owned(),
            control: Box::new(control(app, id, &rule.ruled, thing)),
            end: Some(Box::new(pressed_sign(
                key_of_the_sign(thing),
                Icon::Close,
                words::rules_take_out(),
                changed(id, move |rule| thing.take_out_of(&mut rule.ruled)),
            ))),
        });
    }

    let as_it_is = as_it_is(app, id, &rule.ruled);

    if !as_it_is.is_empty() {
        parts.push(Folded::Band(words::rules_now().to_owned()));
        parts.push(Folded::Whole(Element::Flowing(BETWEEN_CHIPS, as_it_is)));
    }

    let add = in_a_card::offering_a_leaf(
        "window rule add",
        Icon::Plus,
        words::rules_add_setting(),
        MORE,
    );
    let delete = in_a_card::acting_with_danger(
        "window rule delete",
        Icon::Trash,
        words::rules_delete(),
        asked(Asked::Delete(id)),
    );

    parts.push(Folded::Whole(Element::apart(
        8,
        vec![add, Element::Spread, delete],
    )));
    parts
}

fn as_it_is(app: &SettingsApp, id: Id, ruled: &Ruled) -> Vec<Element<Message>> {
    let Some((_, running)) = app
        .window_rules
        .as_it_is
        .as_ref()
        .filter(|(of, _)| *of == id)
    else {
        return Vec::new();
    };

    let now = running.now(&app.screens.here);
    let mut chips = Vec::new();

    if let Some(OnDesktop::One(number)) = now.desktop
        && !Thing::Desktop.is_set(ruled)
    {
        chips.push(chip(
            common::desktop_numbered(number),
            changed(id, move |rule| {
                rule.ruled.desktop = Some(OnDesktop::One(number));
            }),
        ));
    }

    if let Some(size) = now.size
        && !Thing::Size.is_set(ruled)
    {
        chips.push(chip(
            words::rules_now_size(size.height, size.width),
            changed(id, move |rule| rule.ruled.size = Some(size)),
        ));
    }

    if let Some((x, y)) = now.place
        && !Thing::Place.is_set(ruled)
    {
        chips.push(chip(
            words::rules_now_place(x, y),
            changed(id, move |rule| {
                rule.ruled.opens_at = Some(OpensAt::Place { x, y });
            }),
        ));
    }

    if let Some(screen) = now.screen
        && app.screens.here.len() > 1
        && !Thing::Screen.is_set(ruled)
    {
        chips.push(chip(
            words::rules_now_screen(says::screen_of(&screen, &app.screens.here)),
            changed(id, move |rule| rule.ruled.screen = Some(screen.clone())),
        ));
    }

    chips
}

fn chip(text: String, means: Message) -> Element<Message> {
    Element::Button(Button {
        text,
        icon: Some(Icon::Plus),
        is_main: false,
        means: Some(means),
    })
}

fn pressed_sign(key: String, icon: Icon, hint: &'static str, means: Message) -> Element<Message> {
    let sign = Element::Drawn(Drawn {
        wide: Some(SIGN),
        tall: SIGN,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;

            on.icon_within(rect, SIGN, icon, wear.faint, wear.raised);
        }),
    });
    let around = (PRESSED - SIGN) / 2.0;

    Element::from(Area {
        wide: Wide::Fixed(PRESSED),
        least: PRESSED,
        around: (around, around),
        means: Some(means),
        told: Some(hint.to_owned()),
        ..Area::of(key, sign)
    })
    .called(hint)
}

fn program_row(app: &SettingsApp, rule: &Rule) -> Folded<Message> {
    let face = program_of(app, &rule.program).and_then(|entry| app.faces.of(Some(entry)));
    let lead = in_a_card::pictured(face, Icon::Window, SIGN_OF_A_VALUE);

    let program = value(
        "window rule program",
        words::rules_program(),
        (Some(lead), name_of(app, &rule.program)),
        Shows::Leaf(NAMING),
    );

    Folded::Row {
        name: words::rules_program().to_owned(),
        control: Box::new(program),
        end: None,
    }
}

fn kinds_row(id: Id, rule: &Rule) -> Folded<Message> {
    let kinds = [
        (words::rules_windows_all(), Kinds::All),
        (words::rules_windows_main(), Kinds::Main),
        (words::rules_windows_dialogs(), Kinds::Dialogs),
    ];
    let chosen = kinds
        .iter()
        .find(|(_, kind)| *kind == rule.windows)
        .map_or_else(String::new, |(name, _)| (*name).to_owned());
    let options = kinds
        .into_iter()
        .map(|(name, kind)| {
            let means = changed(id, move |rule| rule.windows = kind);

            (name.to_owned(), rule.windows == kind, means)
        })
        .collect();

    let kind = value(
        "window rule kind",
        words::rules_which_windows(),
        (None, chosen),
        menu_of(options),
    );

    Folded::Row {
        name: words::rules_which_windows().to_owned(),
        control: Box::new(kind),
        end: None,
    }
}

fn title_row_of_the_rule(id: Id, rule: &Rule) -> Folded<Message> {
    let reads = [
        (words::rules_title_contains(), Reads::Within),
        (words::rules_title_exactly(), Reads::Exactly),
    ];
    let chosen = reads
        .iter()
        .find(|(_, reads)| *reads == rule.title_reads)
        .map_or_else(String::new, |(name, _)| (*name).to_owned());
    let options = reads
        .into_iter()
        .map(|(name, reads)| {
            let means = changed(id, move |rule| rule.title_reads = reads);

            (name.to_owned(), rule.title_reads == reads, means)
        })
        .collect();

    let reads = value(
        "window rule title reads",
        words::rules_title_reads(),
        (None, chosen),
        menu_of(options),
    );

    let typed = Typing {
        entered: Some(asked(Asked::Commit)),
        ..field(
            &format!("{} title", id.key()),
            &rule.title,
            words::rules_title_any(),
            move |title: String| written(id, move |rule| rule.title.clone_from(&title)),
        )
    };
    let typed = Element::from(Area {
        wide: Wide::Fixed(WIDE_CONTROL),
        ..Area::of("window rule title", Element::Typing(typed))
    })
    .called(words::rules_title());

    Folded::Row {
        name: words::rules_title().to_owned(),
        control: Box::new(Element::Flowing(BETWEEN_CONTROLS, vec![reads, typed])),
        end: None,
    }
}

fn value(
    key: &str,
    name: &str,
    (lead, text): (Option<Element<Message>>, String),
    shows: Shows,
) -> Element<Message> {
    const AROUND: f32 = 6.0;
    const LEAST: f32 = 28.0;
    const BETWEEN: u16 = 7;

    let parts = lead
        .into_iter()
        .chain([
            Element::text(text),
            in_a_card::sign_of(12.0, Icon::Down, Tone::Faint),
        ])
        .collect();
    let (menu, leaf) = match shows {
        Shows::Menu(menu) => (Some(menu), None),
        Shows::Leaf(leaf) => (None, Some(leaf)),
    };

    let pressed = Element::from(Area {
        ground: Ground::Clear,
        wide: Wide::Snug,
        around: (AROUND, 0.0),
        least: LEAST,
        menu,
        ..Area::of(key, Element::apart(BETWEEN, parts))
    })
    .called(name);
    let pressed = match leaf {
        Some(leaf) => pressed.raises(leaf),
        None => pressed,
    };

    Element::with_room(
        Room {
            before: -AROUND,
            after: -AROUND,
            ..Room::default()
        },
        pressed,
    )
}

fn menu_of(options: Vec<(String, bool, Message)>) -> Shows {
    Shows::Menu(Rc::new(move || {
        vec![
            options
                .iter()
                .map(|(text, is_chosen, means)| Entry {
                    means: means.clone(),
                    icon: if *is_chosen { Icon::Check } else { Icon::Blank },
                    text: text.clone(),
                    about: String::new(),
                    chords: Vec::new(),
                    marked: None,
                })
                .collect(),
        ]
    }))
}

fn nameless(control: Setting<Message>) -> Element<Message> {
    Element::Setting {
        name: String::new(),
        about: String::new(),
        control,
        before: None,
    }
}

fn switch(name: &str, is_on: bool, means: Message) -> Element<Message> {
    nameless(Setting::Switch {
        is_on,
        turned: means,
    })
    .called(name)
}

fn choice(name: &str, options: Vec<(String, Message)>, chosen: Option<usize>) -> Element<Message> {
    nameless(Setting::Choice { options, chosen }).called(name)
}

fn either<T: Copy + PartialEq + Send + Sync + 'static>(
    id: Id,
    name: &str,
    options: [(&str, T); 2],
    now: Option<T>,
    put: fn(&mut Ruled, T),
) -> Element<Message> {
    let chosen = options.iter().position(|(_, value)| Some(*value) == now);
    let options = options
        .into_iter()
        .map(|(text, value)| {
            let means = changed(id, move |rule| put(&mut rule.ruled, value));

            (text.to_owned(), means)
        })
        .collect();

    choice(name, options, chosen)
}

fn control(app: &SettingsApp, id: Id, ruled: &Ruled, thing: Thing) -> Element<Message> {
    let name = thing.name();
    let turned = |is_on: bool, put: fn(&mut Ruled, bool)| {
        switch(
            name,
            is_on,
            changed(id, move |rule| put(&mut rule.ruled, !is_on)),
        )
    };
    let is_so = |value: Option<bool>| value == Some(true);

    match thing {
        Thing::OnTop => turned(is_so(ruled.stays_on_top), |ruled, is_on| {
            ruled.stays_on_top = Some(is_on);
        }),

        Thing::Taskbar => turned(ruled.in_the_taskbar == Some(false), |ruled, is_left_out| {
            ruled.in_the_taskbar = Some(!is_left_out);
        }),

        Thing::Switcher => turned(
            ruled.in_the_switcher == Some(false),
            |ruled, is_left_out| ruled.in_the_switcher = Some(!is_left_out),
        ),

        Thing::Awake => turned(is_so(ruled.keeps_awake), |ruled, is_on| {
            ruled.keeps_awake = Some(is_on);
        }),

        Thing::Black => turned(is_so(ruled.hidden_from_captures), |ruled, is_on| {
            ruled.hidden_from_captures = Some(is_on);
        }),

        Thing::AllKeys => Element::Flowing(
            BETWEEN_CHIPS + 2.0,
            vec![
                Element::Text(Text {
                    text: words::rules_all_keys_short().to_owned(),
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
                turned(is_so(ruled.gets_all_keys), |ruled, is_on| {
                    ruled.gets_all_keys = Some(is_on);
                }),
            ],
        ),

        Thing::Desktop => desktops(id, ruled.desktop, app.settings.desks.count),
        Thing::Screen => screens(app, id, ruled.screen.as_deref()),
        Thing::OpensAs => shapes(ruled.opens_as.unwrap_or(OpensAs::Normal)),
        Thing::Place => places(id, ruled.opens_at.unwrap_or(OpensAt::TheMiddle)),
        Thing::Size => size(id, ruled.size),

        Thing::Keyboard => either(
            id,
            name,
            [
                (words::rules_keyboard_yes(), true),
                (words::rules_keyboard_no(), false),
            ],
            ruled.takes_the_keyboard,
            |ruled, takes| ruled.takes_the_keyboard = Some(takes),
        ),

        Thing::TitleBar => either(
            id,
            name,
            [
                (words::rules_title_bar_none(), Bar::Never),
                (words::rules_title_bar_vde(), Bar::Always),
            ],
            ruled.title_bar,
            |ruled, bar| ruled.title_bar = Some(bar),
        ),

        Thing::Animations => either(
            id,
            name,
            [
                (words::rules_as_usual(), true),
                (words::rules_animations_none(), false),
            ],
            ruled.animated,
            |ruled, moves| ruled.animated = Some(moves),
        ),

        Thing::Front => either(
            id,
            name,
            [
                (words::rules_as_usual(), true),
                (words::rules_never(), false),
            ],
            ruled.comes_forward,
            |ruled, comes| ruled.comes_forward = Some(comes),
        ),

        Thing::Refresh => either(
            id,
            name,
            [
                (words::rules_always(), Allowed::Always),
                (words::rules_never(), Allowed::Never),
            ],
            ruled.variable_refresh,
            |ruled, allowed| ruled.variable_refresh = Some(allowed),
        ),

        Thing::Tearing => either(
            id,
            name,
            [
                (words::rules_tearing_allowed(), Allowed::Always),
                (words::rules_never(), Allowed::Never),
            ],
            ruled.tearing,
            |ruled, allowed| ruled.tearing = Some(allowed),
        ),

        Thing::SeeThrough => see_through(id, name, ruled.opacity, |ruled, opacity| {
            ruled.opacity = Some(opacity);
        }),

        Thing::Unused => see_through(id, name, ruled.opacity_unused, |ruled, opacity| {
            ruled.opacity_unused = Some(opacity);
        }),
    }
}

fn see_through(
    id: Id,
    name: &str,
    opacity: Option<u8>,
    put: fn(&mut Ruled, u8),
) -> Element<Message> {
    const WHOLE: f64 = 100.0;
    const STEP: f64 = 0.05;

    let least = f64::from(Ruled::LEAST_OPACITY) / WHOLE;
    let value = opacity.map_or(1.0, |opacity| {
        (f64::from(opacity) / WHOLE).clamp(least, 1.0)
    });

    let number = Number {
        value,
        least,
        most: 1.0,
        step: STEP,
        unit: "%",
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: true,
    };

    nameless(Setting::Slider {
        of: String::new(),
        number,
        slid: Rc::new(move |share| {
            let opacity = (share * WHOLE).round() as u8;

            written(id, move |rule| put(&mut rule.ruled, opacity))
        }),
    })
    .called(name)
}

fn desktops(id: Id, desktop: Option<OnDesktop>, count: u32) -> Element<Message> {
    const SIDE_BY_SIDE: u32 = 6;

    let name = Thing::Desktop.name();
    let all = (words::rules_desktop_all().to_owned(), OnDesktop::All);
    let options: Vec<(String, OnDesktop)> = (1..=count.max(1))
        .map(|number| (common::desktop_numbered(number), OnDesktop::One(number)))
        .chain([all])
        .collect();
    let chosen = options
        .iter()
        .position(|(_, value)| Some(*value) == desktop);
    let means = |value: OnDesktop| changed(id, move |rule| rule.ruled.desktop = Some(value));

    if count <= SIDE_BY_SIDE {
        let options = options
            .into_iter()
            .map(|(text, value)| (text, means(value)))
            .collect();

        return choice(name, options, chosen);
    }

    let text = match desktop {
        Some(OnDesktop::One(number)) => common::desktop_numbered(number),
        _ => words::rules_desktop_all().to_owned(),
    };
    let options = options
        .into_iter()
        .enumerate()
        .map(|(place, (text, value))| (text, chosen == Some(place), means(value)))
        .collect();

    value("window rule desktop", name, (None, text), menu_of(options))
}

fn screens(app: &SettingsApp, id: Id, stored: Option<&str>) -> Element<Message> {
    let here = &app.screens.here;
    let means = |name: String| changed(id, move |rule| rule.ruled.screen = Some(name.clone()));

    let mut options: Vec<(String, bool, Message)> = here
        .iter()
        .map(|screen| {
            (
                screen.label(),
                stored == Some(screen.name()),
                means(screen.name().to_owned()),
            )
        })
        .collect();

    if let Some(stored) = stored
        && here.iter().all(|screen| screen.name() != stored)
    {
        options.push((
            says::screen_of(stored, here),
            true,
            means(stored.to_owned()),
        ));
    }

    let text = stored.map_or_else(String::new, |stored| says::screen_of(stored, here));
    let lead = in_a_card::sign_of(SIGN_OF_A_VALUE, Icon::Screen, Tone::Faint);

    value(
        "window rule screen",
        Thing::Screen.name(),
        (Some(lead), text),
        menu_of(options),
    )
}

fn shapes(shape: OpensAs) -> Element<Message> {
    let lead = Element::Drawn(Drawn {
        wide: Some(SIGN_OF_A_VALUE),
        tall: SIGN_OF_A_VALUE,
        draw: picture_of(shape),
    });

    value(
        "window rule opens as",
        Thing::OpensAs.name(),
        (Some(lead), says::opens_as(shape).to_owned()),
        Shows::Leaf(OPENING),
    )
}

fn places(id: Id, at: OpensAt) -> Element<Message> {
    let (x, y) = match at {
        OpensAt::Place { x, y } => (x, y),
        _ => (0, 0),
    };

    let choices = [
        OpensAt::TheMiddle,
        OpensAt::WhereItWas,
        OpensAt::ThePointer,
        OpensAt::Place { x, y },
    ];
    let options = choices
        .into_iter()
        .map(|choice| {
            let means = changed(id, move |rule| rule.ruled.opens_at = Some(choice));

            (says::place(choice).to_owned(), choice == at, means)
        })
        .collect();
    let is_at = matches!(at, OpensAt::Place { .. });

    let drop = value(
        "window rule place",
        Thing::Place.name(),
        (None, says::place(at).to_owned()),
        menu_of(options),
    );

    if !is_at {
        return drop;
    }

    let across = stepper(
        words::rules_across(),
        ACROSS,
        x.to_string(),
        move |notches| {
            written(id, move |rule| {
                if let Some(OpensAt::Place { x, .. }) = &mut rule.ruled.opens_at {
                    *x = stepped(*x, notches);
                }
            })
        },
    );
    let down = stepper(words::rules_down(), DOWN, y.to_string(), move |notches| {
        written(id, move |rule| {
            if let Some(OpensAt::Place { y, .. }) = &mut rule.ruled.opens_at {
                *y = stepped(*y, notches);
            }
        })
    });

    Element::Flowing(BETWEEN_CONTROLS, vec![drop, across, down])
}

fn size(id: Id, size: Option<Large>) -> Element<Message> {
    let Large { width, height } = size.unwrap_or(Large {
        width: 0,
        height: 0,
    });
    let across = stepper(
        words::rules_width(),
        WIDTH,
        width.to_string(),
        move |notches| {
            written(id, move |rule| {
                if let Some(size) = &mut rule.ruled.size {
                    size.width = stretched(size.width, notches);
                }
            })
        },
    );
    let down = stepper(
        words::rules_height(),
        HEIGHT,
        height.to_string(),
        move |notches| {
            written(id, move |rule| {
                if let Some(size) = &mut rule.ruled.size {
                    size.height = stretched(size.height, notches);
                }
            })
        },
    );
    let by = Element::Text(Text {
        text: "×".to_owned(),
        tone: Tone::Faint,
        ..Text::default()
    });

    Element::Flowing(BETWEEN_CHIPS + 2.0, vec![across, by, down])
}

fn stepper(
    name: &str,
    leaf: &'static str,
    text: String,
    wheeled: impl Fn(i32) -> Message + 'static,
) -> Element<Message> {
    nameless(Setting::Stepped(Stepper {
        name: name.to_owned(),
        text,
        leaf,
        wheeled: Rc::new(wheeled),
    }))
}

fn stepped(place: i32, notches: i32) -> i32 {
    const STEP: i32 = 10;

    place.saturating_sub(notches.saturating_mul(STEP))
}

fn stretched(side: u16, notches: i32) -> u16 {
    const STEP: i32 = 10;
    const LEAST: i32 = 100;

    let wanted = i32::from(side).saturating_sub(notches.saturating_mul(STEP));

    u16::try_from(wanted.max(LEAST.min(i32::from(side)))).unwrap_or(u16::MAX)
}
