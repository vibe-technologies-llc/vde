use std::{path::Path, rc::Rc};

use jiff::ZonedDateTime;
use vde_config::{
    Buttons, Glass, Hiding, Hours, OwnSign, Page, Panel, Part, Settings, Shows,
    taskbar::{
        ClockShows, DateLook, DesksLook, LetterSize, MiddleClick, OwnApp, OwnItem, PlayerButtons,
        ProgressLook,
    },
};
use vde_dates::Dates;
use vde_taskbar::{Chosen, is_upright, name_of};
use vde_toolkit::{
    Drops, Element, Setting, Tone, Typing, in_a_card,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    sheet::{Change, Lens, Reach, Row, Sheet},
    words,
};

const SIGN_OF_A_ROW: f32 = 18.0;
const ZONES: [&str; 26] = [
    "Pacific/Honolulu",
    "America/Anchorage",
    "America/Los_Angeles",
    "America/Denver",
    "America/Chicago",
    "America/New_York",
    "America/Sao_Paulo",
    "Atlantic/Reykjavik",
    "Europe/London",
    "Europe/Berlin",
    "Europe/Paris",
    "Europe/Athens",
    "Europe/Istanbul",
    "Europe/Moscow",
    "Africa/Cairo",
    "Africa/Johannesburg",
    "Asia/Dubai",
    "Asia/Karachi",
    "Asia/Kolkata",
    "Asia/Dhaka",
    "Asia/Bangkok",
    "Asia/Shanghai",
    "Asia/Seoul",
    "Asia/Tokyo",
    "Australia/Sydney",
    "Pacific/Auckland",
];

pub struct Section {
    pub name: String,
    pub is_headed: bool,
    pub rows: Vec<Row>,
}

impl Section {
    fn of(name: &str, rows: Vec<Row>) -> Self {
        Self {
            name: name.to_owned(),
            is_headed: false,
            rows,
        }
    }

    fn headed(name: &str, rows: Vec<Row>) -> Self {
        Self {
            is_headed: true,
            ..Self::of(name, rows)
        }
    }
}

pub fn of_what_is_chosen(app: &SettingsApp, sheet: &mut Sheet, chosen: &Chosen) -> Vec<Section> {
    match chosen {
        Chosen::Item(part) => of_an_item(app, sheet, *part),

        Chosen::App(program) => {
            let own = app.settings.panel.own_apps.get(program);
            let own = own.cloned().unwrap_or_default();

            vec![
                Section::of(program, of_one_app(app, program, &own, sheet)),
                Section::headed(words::taskbar_all_apps(), of_all_apps(app, sheet)),
            ]
        }
    }
}

fn of_an_item(app: &SettingsApp, sheet: &mut Sheet, part: Part) -> Vec<Section> {
    let taskbar = &app.settings.panel;
    let rows = match part {
        Part::Signs => return of_the_tray(app, sheet),
        Part::Start => vec![leads_to(words::taskbar_start_settings(), Page::Start)],
        Part::Keyboard => vec![leads_to(words::taskbar_keyboard_settings(), Page::Keyboard)],
        Part::Windows => of_all_apps(app, sheet),
        Part::Day | Part::Time => of_the_clock(app, sheet),
        Part::Status => of_the_status(app, sheet),
        Part::Own(number) => of_an_own(app, number),

        Part::Desks => vec![sheet.drops(
            words::taskbar_desks_look(),
            "",
            vec![
                (words::taskbar_desks_maps().to_owned(), DesksLook::Maps),
                (
                    words::taskbar_desks_numbers().to_owned(),
                    DesksLook::Numbers,
                ),
            ],
            |settings| &mut settings.panel.desks_look,
        )],

        Part::Progress => vec![sheet.drops(
            words::taskbar_progress_look(),
            "",
            vec![
                (
                    words::taskbar_progress_both().to_owned(),
                    ProgressLook::CurveAndPercent,
                ),
                (
                    words::taskbar_progress_graph().to_owned(),
                    ProgressLook::Curve,
                ),
                (
                    words::taskbar_progress_percent().to_owned(),
                    ProgressLook::Percent,
                ),
            ],
            |settings| &mut settings.panel.progress_look,
        )],

        Part::Player => vec![
            row_of_an_icon(
                taskbar,
                (OwnSign::Music.id(), words::taskbar_clock_show()),
                None,
            ),
            sheet.switch(words::taskbar_player_title(), "", |settings| {
                &mut settings.panel.player.shows_the_title
            }),
            sheet.drops(
                words::taskbar_player_controls(),
                "",
                vec![
                    (
                        words::taskbar_player_play().to_owned(),
                        PlayerButtons::PlayAndPause,
                    ),
                    (words::taskbar_player_all().to_owned(), PlayerButtons::All),
                ],
                |settings| &mut settings.panel.player.buttons,
            ),
        ],

        Part::Clipboard => vec![row_of_an_icon(
            taskbar,
            (OwnSign::Clipboard.id(), words::taskbar_clock_show()),
            None,
        )],

        _ => Vec::new(),
    };

    if rows.is_empty() {
        Vec::new()
    } else {
        vec![Section::of(name_of(part), rows)]
    }
}

fn of_the_tray(app: &SettingsApp, sheet: &mut Sheet) -> Vec<Section> {
    let taskbar = &app.settings.panel;
    let mut programs: Vec<_> = app.remembered.iter().collect();

    programs.sort_by_key(|program| {
        let place = taskbar
            .icon_order
            .iter()
            .position(|id| *id == program.seen.id)
            .unwrap_or(taskbar.icon_order.len());

        (place, program.seen.name.to_lowercase())
    });

    let of_programs = programs
        .into_iter()
        .map(|program| {
            row_of_an_icon(
                taskbar,
                (&program.seen.id, &program.seen.name),
                Some(in_a_card::pictured(
                    program.picture.clone(),
                    Icon::Window,
                    SIGN_OF_A_ROW,
                )),
            )
        })
        .collect();
    let ours = [
        OwnSign::Drives,
        OwnSign::Microphone,
        OwnSign::Clipboard,
        OwnSign::LitScreen,
    ]
    .map(|sign| row_of_our_own(taskbar, sign));
    let opens = sheet.switch(words::taskbar_tray_unfolds(), "", |settings| {
        &mut settings.panel.tray.unfolds_in_the_bar
    });

    vec![
        Section::of(name_of(Part::Signs), of_programs),
        Section::headed(words::taskbar_tray_of_ours(), ours.into()),
        Section::of("", vec![opens]),
    ]
}

pub fn of_the_place(app: &SettingsApp, sheet: &mut Sheet) -> Vec<Section> {
    let taskbar = &app.settings.panel;
    let size = sheet.number(
        words::size(),
        "",
        Reach {
            least: Panel::THINNEST,
            most: Panel::THICKEST,
            step: 1.0,
            unit: "px",
        },
        |settings| &mut settings.panel.thickness,
    );
    let floating = sheet.switch(
        words::panel_floats(),
        words::panel_floats_about(),
        |settings| &mut settings.panel.floats,
    );
    let makes_way = taskbar.floats.then(|| {
        sheet.switch(
            words::panel_makes_way(),
            words::panel_makes_way_about(),
            |settings| &mut settings.panel.makes_way,
        )
    });
    let hides = sheet.drops(
        words::panel_hides(),
        "",
        vec![
            (words::panel_hides_never().to_owned(), Hiding::Never),
            (
                words::panel_hides_when_touched().to_owned(),
                Hiding::WhenTouched,
            ),
            (words::panel_hides_always().to_owned(), Hiding::Always),
        ],
        |settings| &mut settings.panel.hides,
    );
    let is_see_through = app.settings.glass.is_on;
    let glass = is_see_through.then(|| {
        sheet.switch(words::taskbar_glass(), "", |settings| {
            &mut settings.glass.taskbar
        })
    });
    let strength = (is_see_through && app.settings.glass.taskbar).then(|| {
        sheet.share(
            words::taskbar_glass_strength(),
            "",
            Reach {
                least: Glass::LEAST_SEEN_THROUGH,
                most: Glass::MOST_SEEN_THROUGH,
                step: 0.01,
                unit: "%",
            },
            |settings| &mut settings.glass.see_through,
        )
    });
    let everywhere = sheet.switch(words::panel_every_screen(), "", |settings| {
        &mut settings.panel.is_everywhere
    });
    let of_the_screens = if taskbar.is_everywhere {
        sheet.switch(words::panel_only_own_windows(), "", |settings| {
            &mut settings.panel.shows_only_its_windows
        })
    } else {
        let first = (words::panel_first_screen().to_owned(), None);
        let screens = app
            .screens
            .here
            .iter()
            .map(|screen| (screen.label(), Some(screen.name().to_owned())));

        sheet.drops(
            words::screen(),
            "",
            std::iter::once(first).chain(screens).collect(),
            |settings| &mut settings.panel.screen,
        )
    };
    let locked = sheet.switch(
        words::panel_locked(),
        words::panel_locked_about(),
        |settings| &mut settings.panel.is_locked,
    );

    let shape = [size, floating]
        .into_iter()
        .chain(makes_way)
        .chain([hides])
        .chain(glass)
        .chain(strength)
        .collect();

    vec![
        Section::of("", shape),
        Section::headed(words::taskbar_displays(), vec![everywhere, of_the_screens]),
        Section::of("", vec![locked]),
    ]
}

fn leads_to(name: &str, page: Page) -> Row {
    let control = Setting::Press {
        text: common::open().to_owned(),
        means: Some(Message::Turn(page)),
    };

    Row::of(name, "", Element::setting(name, "", control, None))
}

const fn entry(icon: Icon, text: String, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text,
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

fn row_of_our_own(taskbar: &Panel, sign: OwnSign) -> Row {
    let (name, icon) = match sign {
        OwnSign::Music => (words::panel_icon_music(), Icon::Playing),
        OwnSign::Clipboard => (words::clipboard(), Icon::Paste),
        OwnSign::Drives => (words::panel_icon_drives(), Icon::Usb),
        OwnSign::Microphone => (words::panel_icon_microphone(), Icon::Microphone),
        OwnSign::LitScreen => (words::panel_icon_lit_screen(), Icon::Sun),
        OwnSign::Bluetooth => (Page::Bluetooth.name(), Icon::Bluetooth),
        OwnSign::Network => (Page::Network.name(), Icon::Strong),
        OwnSign::Sound => (Page::Sound.name(), Icon::Loud),
        OwnSign::Power => (words::panel_icon_power(), Icon::Half),
        OwnSign::Notifications => (common::notifications(), Icon::Bell),
    };

    row_of_an_icon(
        taskbar,
        (sign.id(), name),
        Some(in_a_card::sign_of(SIGN_OF_A_ROW, icon, Tone::Faint)),
    )
}

pub fn of_the_clock(app: &SettingsApp, sheet: &mut Sheet) -> Vec<Row> {
    let dates = Dates::of_the_person(app.settings.time.hours);
    let date = ZonedDateTime::now().date();
    let shows = app.settings.panel.clock_shows();
    let shown = drops_by(
        words::taskbar_clock_show(),
        vec![
            (
                words::taskbar_clock_date_and_time(),
                ClockShows::DateAndTime,
            ),
            (words::taskbar_clock_only_time(), ClockShows::Time),
            (words::taskbar_clock_only_date(), ClockShows::Date),
        ],
        shows,
        |settings, shows| settings.panel.clock.shows = Some(shows),
    );
    let hours = sheet.drops(
        words::taskbar_clock_hours(),
        "",
        vec![
            (
                words::taskbar_clock_hours_language().to_owned(),
                Hours::Language,
            ),
            (
                words::taskbar_clock_hours_twelve().to_owned(),
                Hours::Twelve,
            ),
            (
                words::taskbar_clock_hours_twenty_four().to_owned(),
                Hours::TwentyFour,
            ),
        ],
        |settings| &mut settings.time.hours,
    );

    let written = (shows != ClockShows::Time).then(|| {
        sheet.drops(
            words::taskbar_clock_date(),
            "",
            vec![
                (dates.day_in_short(date), DateLook::Short),
                (
                    dates.day_and_month_in_short(date),
                    DateLook::WithoutTheWeekday,
                ),
                (dates.date_in_numbers(date), DateLook::Numbers),
            ],
            |settings| &mut settings.panel.clock.date,
        )
    });
    let seconds = sheet.switch(words::taskbar_clock_seconds(), "", |settings| {
        &mut settings.panel.clock.has_seconds
    });
    let week = sheet.switch(words::taskbar_clock_week(), "", |settings| {
        &mut settings.panel.clock.has_the_week
    });
    let below = (!is_upright(&app.settings.panel)).then(|| {
        sheet.switch(words::taskbar_clock_below(), "", |settings| {
            &mut settings.panel.clock.is_in_two_lines
        })
    });
    let zones = std::iter::once((common::none().to_owned(), None))
        .chain(ZONES.map(|zone| (name_of_a_zone(zone), Some(zone.to_owned()))))
        .collect();
    let zone = sheet.drops(words::taskbar_clock_zone(), "", zones, |settings| {
        &mut settings.panel.clock.second_zone
    });
    let size = sheet.drops(
        words::taskbar_clock_size(),
        "",
        vec![
            (words::size_small().to_owned(), LetterSize::Small),
            (words::taskbar_size_normal().to_owned(), LetterSize::Usual),
            (words::size_large().to_owned(), LetterSize::Large),
        ],
        |settings| &mut settings.panel.clock.size,
    );

    let waits = row_of_an_icon(
        &app.settings.panel,
        (OwnSign::Notifications.id(), common::notifications()),
        None,
    );

    std::iter::once(shown)
        .chain(written)
        .chain([hours, seconds, week])
        .chain(below)
        .chain([zone, size, waits])
        .collect()
}

fn of_the_status(app: &SettingsApp, sheet: &mut Sheet) -> Vec<Row> {
    const OURS: [OwnSign; 4] = [
        OwnSign::Network,
        OwnSign::Sound,
        OwnSign::Power,
        OwnSign::Bluetooth,
    ];

    let taskbar = &app.settings.panel;

    OURS.into_iter()
        .map(|sign| row_of_our_own(taskbar, sign))
        .chain([
            sheet.switch(words::taskbar_battery_percentage(), "", |settings| {
                &mut settings.panel.tray.tells_the_battery
            }),
        ])
        .collect()
}

fn of_an_own(app: &SettingsApp, number: u8) -> Vec<Row> {
    let Some(item) = app.settings.panel.own_item(number) else {
        return Vec::new();
    };
    let (opens, unless) = if item.is_a_folder {
        (
            words::taskbar_own_opens_folder(),
            words::taskbar_own_folder_unless(),
        )
    } else {
        (
            words::taskbar_own_opens(),
            words::taskbar_own_command_unless(),
        )
    };
    let own = move |settings: &mut Settings, change: &dyn Fn(&mut OwnItem)| {
        let item = settings
            .panel
            .own
            .iter_mut()
            .find(|own| own.number == number);

        if let Some(item) = item {
            change(item);
        }
    };

    vec![
        typed(opens, &item.opens, unless, move |settings, text| {
            own(settings, &|item| text.clone_into(&mut item.opens));
        }),
        typed(common::name(), &item.name, "", move |settings, text| {
            own(settings, &|item| text.clone_into(&mut item.name));
        }),
        typed(
            words::taskbar_app_icon(),
            &item.icon,
            words::taskbar_app_icon_unless(),
            move |settings, text| {
                own(settings, &|item| text.clone_into(&mut item.icon));
            },
        ),
        switched(
            words::taskbar_own_shows_name(),
            item.shows_its_name,
            move |settings, is_on| {
                own(settings, &|item| item.shows_its_name = is_on);
            },
        ),
    ]
}

fn of_one_app(app: &SettingsApp, program: &str, own: &OwnApp, sheet: &mut Sheet) -> Vec<Row> {
    let usual = words::taskbar_app_title_usual;
    let id = program.to_owned();

    let title = (!is_upright(&app.settings.panel)).then(|| {
        sheet.drops(
            words::taskbar_app_title(),
            "",
            vec![
                (usual().to_owned(), None),
                (words::taskbar_app_title_always().to_owned(), Some(true)),
                (words::taskbar_app_title_never().to_owned(), Some(false)),
            ],
            of_the_app(&id, |own| &mut own.shows_its_title),
        )
    });
    let written = |settings: &mut Settings, id: &str, change: &dyn Fn(&mut OwnApp)| {
        change(settings.panel.own_apps.entry(id.to_owned()).or_default());
    };
    let (of_the_name, of_the_icon) = (id.clone(), id.clone());

    let name = typed(
        common::name(),
        own.name.as_deref().unwrap_or_default(),
        words::taskbar_app_name_unless(),
        move |settings, text| {
            written(settings, &of_the_name, &|own| {
                own.name = (!text.is_empty()).then(|| text.to_owned());
            });
        },
    );
    let icon = typed(
        words::taskbar_app_icon(),
        own.icon.as_deref().unwrap_or_default(),
        words::taskbar_app_icon_unless(),
        move |settings, text| {
            written(settings, &of_the_icon, &|own| {
                own.icon = (!text.is_empty()).then(|| text.to_owned());
            });
        },
    );
    let badge = sheet.drops(
        words::taskbar_app_badge(),
        "",
        vec![
            (usual().to_owned(), None),
            (common::on().to_owned(), Some(true)),
            (common::off().to_owned(), Some(false)),
        ],
        of_the_app(&id, |own| &mut own.has_a_badge),
    );
    let clicks = std::iter::once((usual().to_owned(), None))
        .chain(middle_clicks().map(|(name, does)| (name, Some(does))))
        .collect();
    let middle = sheet.drops(
        words::taskbar_middle_click(),
        "",
        clicks,
        of_the_app(&id, |own| &mut own.middle_click),
    );

    title
        .into_iter()
        .chain([name, icon, badge, middle])
        .collect()
}

fn of_all_apps(app: &SettingsApp, sheet: &mut Sheet) -> Vec<Row> {
    let buttons = app.settings.panel.buttons;
    let (titled, plain) = (words::taskbar_icon_and_title(), words::taskbar_icon_only());

    let shown_by = (!is_upright(&app.settings.panel)).then(|| {
        [
            drops_by(
                words::taskbar_active_window(),
                vec![(titled, true), (plain, false)],
                buttons != Buttons::Icons,
                |settings, is_titled| {
                    settings.panel.buttons = if is_titled {
                        Buttons::OnlyTheActive
                    } else {
                        Buttons::Icons
                    };
                },
            ),
            drops_by(
                words::taskbar_other_windows(),
                vec![(titled, true), (plain, false)],
                buttons == Buttons::Names,
                |settings, are_titled| {
                    settings.panel.buttons = if are_titled {
                        Buttons::Names
                    } else if settings.panel.buttons == Buttons::Names {
                        Buttons::OnlyTheActive
                    } else {
                        settings.panel.buttons
                    };
                },
            ),
        ]
    });
    let stacked = sheet.switch(words::panel_one_button(), "", |settings| {
        &mut settings.panel.is_stacked
    });
    let previews = sheet.switch(words::panel_previews(), "", |settings| {
        &mut settings.panel.shows_previews
    });
    let badges = sheet.switch(words::taskbar_app_badges(), "", |settings| {
        &mut settings.panel.apps.has_badges
    });
    let progress = sheet.switch(words::taskbar_app_progress(), "", |settings| {
        &mut settings.panel.apps.shows_progress
    });
    let middle = sheet.drops(
        words::taskbar_middle_click(),
        "",
        middle_clicks().into(),
        |settings| &mut settings.panel.apps.middle_click,
    );
    let own = app.settings.panel.is_everywhere.then(|| {
        sheet.switch(words::panel_only_own_windows(), "", |settings| {
            &mut settings.panel.shows_only_its_windows
        })
    });

    shown_by
        .into_iter()
        .flatten()
        .chain([stacked, previews, badges, progress, middle])
        .chain(own)
        .collect()
}

fn of_the_app<T>(
    program: &str,
    of: impl Fn(&mut OwnApp) -> &mut T + Clone + Send + Sync + 'static,
) -> impl Lens<T> {
    let program = program.to_owned();

    move |settings: &mut Settings| of(settings.panel.own_apps.entry(program.clone()).or_default())
}

fn middle_clicks() -> [(String, MiddleClick); 4] {
    [
        (words::taskbar_middle_new_window(), MiddleClick::NewWindow),
        (words::taskbar_middle_close(), MiddleClick::Close),
        (words::taskbar_middle_minimize(), MiddleClick::Minimize),
        (words::taskbar_middle_nothing(), MiddleClick::Nothing),
    ]
    .map(|(name, does)| (name.to_owned(), does))
}

fn drops_by<T: Copy + PartialEq + Send + Sync + 'static>(
    name: &str,
    options: Vec<(&'static str, T)>,
    now: T,
    change: impl Fn(&mut Settings, T) + Copy + Send + Sync + 'static,
) -> Row {
    let text = options
        .iter()
        .find(|(_, value)| *value == now)
        .map_or("", |(name, _)| name)
        .to_owned();
    let menu = Rc::new(move || {
        let entries = options.iter().map(|(name, value)| {
            let value = *value;
            let icon = if value == now {
                Icon::Check
            } else {
                Icon::Blank
            };

            entry(
                icon,
                (*name).to_owned(),
                Change::by(move |settings| change(settings, value)).into(),
            )
        });

        vec![entries.collect()]
    });

    let control = Setting::Drops {
        text,
        drops: Drops::Menu(menu),
    };

    Row::of(name, "", Element::setting(name, "", control, None))
}

fn typed(
    name: &str,
    text: &str,
    unless_typed: &str,
    change: impl Fn(&mut Settings, &str) + Clone + Send + Sync + 'static,
) -> Row {
    let control = Setting::Typed(Typing {
        key: format!("edited {name}"),
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: None,
        takes_the_keys: false,
        is_wide: false,
        selects: None,
        typed: Rc::new(move |text: String| {
            let change = change.clone();

            Change::by(move |settings| change(settings, &text)).into()
        }),
        entered: None,
    });

    Row::of(name, "", Element::setting(name, "", control, None))
}

fn switched(
    name: &str,
    is_on: bool,
    change: impl Fn(&mut Settings, bool) + Send + Sync + 'static,
) -> Row {
    let control = Setting::Switch {
        is_on,
        turned: Change::by(move |settings| change(settings, !is_on)).into(),
    };

    Row::of(name, "", Element::setting(name, "", control, None))
}

fn row_of_an_icon(
    taskbar: &Panel,
    (id, name): (&str, &str),
    lead: Option<Element<Message>>,
) -> Row {
    const BETWEEN: u16 = 10;

    let id = id.to_owned();
    let choices = [
        (words::panel_icon_always(), Shows::Always),
        (words::panel_icon_behind(), Shows::BehindTheArrow),
        (words::panel_icon_never(), Shows::Never),
    ];
    let shows = taskbar.shows(&id);

    let text = choices
        .iter()
        .find(|(_, known)| *known == shows)
        .map_or("", |(text, _)| text)
        .to_owned();
    let menu = Rc::new(move || {
        let entries = choices.map(|(text, known)| {
            let id = id.clone();
            let icon = if known == shows {
                Icon::Check
            } else {
                Icon::Blank
            };

            entry(
                icon,
                text.to_owned(),
                Change::by(move |settings| settings.panel.show(&id, known)).into(),
            )
        });

        vec![entries.into()]
    });

    let control = Setting::Drops {
        text,
        drops: Drops::Menu(menu),
    };

    let setting = Element::setting(name, "", control, None);

    Row::of(
        name,
        "",
        match lead {
            Some(lead) => Element::apart(BETWEEN, vec![lead, setting]),
            None => setting,
        },
    )
}

fn name_of_a_zone(zone: &str) -> String {
    Path::new(zone)
        .file_name()
        .map_or_else(String::new, |place| {
            place.to_string_lossy().replace('_', " ")
        })
}
