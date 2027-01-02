mod arranging;
mod preview;
#[cfg(test)]
mod scenes;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use vde_config::{
    Opens, Settings, Start, StartButton, StartPage, StartPart, StartPlace, StartStands,
};
use vde_core::Edge;
use vde_start::{
    Chosen, icon_of, icon_of_a_button, icon_of_a_page, icon_of_a_part, icon_of_a_place,
    name_of_a_button, name_of_a_page, name_of_a_part, name_of_a_place, place_of,
};
use vde_toolkit::{
    Area, Drops, Element, Ground, Setting, Shuffle, Tone, in_a_card,
    launched::Placed,
    widgets::{Entry, Icon},
};
use vde_words::common;

pub use self::arranging::{Arranging, Asked};
use crate::{
    Message, SettingsApp,
    pages::{
        below_a_head,
        panel::{plain_button, tile_to_add, undo_and_reset},
        title_of,
    },
    sheet::{Change, Group, Head, Reach, Row, Sheet, laid, only_a_switch},
    words,
};

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let general = of_the_menu(app, sheet);
    let shows = what_it_shows(app, sheet);
    let places = places(app);
    let buttons = buttons(sheet);

    sheet.group("", general);
    sheet.group(words::start_shows(), shows);
    sheet.group(words::start_group_places(), places);
    sheet.group(words::start_group_buttons(), buttons);
}

pub fn page(app: &SettingsApp, marked: Option<(&str, &str)>) -> Element<Message> {
    const BELOW_THE_PREVIEW: f32 = 12.0;

    let arranging = &app.start_menu;
    let undo = arranging
        .can_be_undone()
        .then_some(Message::StartMenu(Asked::Undo));
    let ends = undo_and_reset(undo, Message::StartMenu(Asked::AsAtFirst));

    below_a_head(
        "head of the start menu",
        title_of(vde_config::Page::Start.name(), Some(ends)),
        Element::stacked(vec![
            preview::view(app),
            Element::gap(BELOW_THE_PREVIEW),
            laid(below_the_preview(app, marked)),
        ]),
    )
}

fn below_the_preview(app: &SettingsApp, marked: Option<(&str, &str)>) -> Vec<Group> {
    const BELOW_A_HEAD: f32 = 16.0;

    let mut sheet = Sheet::of(&app.settings);

    sheet.note(words::start_how_to_arrange());

    if let Some(chosen) = &app.start_menu.chosen {
        sheet.picture("", BELOW_A_HEAD, of_what_is_chosen(app, chosen));
    }

    if let Some(tiles) = what_is_hidden(app) {
        sheet.picture(words::taskbar_add_items(), BELOW_A_HEAD, tiles);
    }

    fill(&mut sheet, app);

    sheet
        .groups
        .into_iter()
        .map(|group| match marked {
            Some((of, name)) if of == group.name => group.with_one_marked(name),
            _ => group,
        })
        .collect()
}

fn of_what_is_chosen(app: &SettingsApp, chosen: &Chosen) -> Element<Message> {
    const SIDE: f32 = 20.0;

    let lead = match chosen {
        Chosen::App(id) => {
            let program = app.program(id);
            let name = program.map_or_else(|| id.clone(), |program| program.name.clone());

            vec![
                in_a_card::pictured(app.faces.of(program), Icon::Window, SIDE),
                Element::heading(name),
            ]
        }

        _ => vec![
            in_a_card::sign(icon_of(chosen), Tone::Accent),
            Element::heading(vde_start::name_of(chosen)),
        ],
    };
    let steps = place_of(&app.settings.start, chosen).map(|(place, count)| {
        let to = |to: Option<usize>| {
            to.filter(|to| *to < count).map(|to| {
                let what = chosen.clone();

                Change::by(move |settings| {
                    vde_start::carry(&mut settings.start, &what, Shuffle::To(to));
                })
                .into()
            })
        };

        [
            Element::icon(Icon::Up, to(place.checked_sub(1))).told(common::move_up()),
            Element::icon(Icon::Down, to(place.checked_add(1))).told(common::move_down()),
        ]
    });
    let end = match chosen {
        Chosen::Button(StartButton::Power) => {
            Element::toned(words::start_power_stays(), Tone::Faint)
        }

        Chosen::App(_) => plain_button(
            Some(Icon::Pin),
            words::taskbar_unpin(),
            Some(Message::StartMenu(Asked::TakeOff(chosen.clone()))),
        ),

        _ => plain_button(
            Some(Icon::EyeShut),
            words::start_hide(),
            Some(Message::StartMenu(Asked::TakeOff(chosen.clone()))),
        ),
    };

    Element::row(
        lead.into_iter()
            .chain([Element::Spread])
            .chain(steps.into_iter().flatten())
            .chain([end])
            .collect(),
    )
}

fn what_is_hidden(app: &SettingsApp) -> Option<Element<Message>> {
    const IN_A_ROW: usize = 3;
    const LEAST_WIDE: f32 = 220.0;

    let least_wide = LEAST_WIDE * app.settings.text.size.max(1.0) as f32;
    let tiles: Vec<Element<Message>> = arranging::what_can_be_added(&app.settings.start)
        .into_iter()
        .map(|chosen| {
            let (icon, name) = match &chosen {
                Chosen::Part(part @ (StartPart::Pinned | StartPart::Recent)) => (
                    icon_of_a_part(*part),
                    words::start_on_the_page(name_of_a_part(*part)),
                ),
                other => (icon_of(other), vde_start::name_of(other)),
            };

            tile_to_add(
                (icon, &name),
                Message::StartMenu(Asked::Bring(chosen)),
                false,
            )
        })
        .collect();

    (!tiles.is_empty()).then(|| Element::Wrapped(IN_A_ROW, least_wide, tiles))
}

fn of_the_menu(app: &SettingsApp, sheet: &mut Sheet) -> Vec<Row> {
    let start = &app.settings.start;
    let pages = start
        .shown_pages()
        .into_iter()
        .map(|page| (name_of_a_page(page).to_owned(), page))
        .collect();
    let is_upright = matches!(app.settings.panel.edge, Edge::Left | Edge::Right);
    let stands = StartStands::ALL
        .map(|stands| (name_of_a_stand(stands, is_upright).to_owned(), stands))
        .into();

    let opens_with = sheet.drops(words::start_opens_with(), "", pages, |settings| {
        &mut settings.start.opens_with
    });
    let super_key = sheet.choice(
        words::start_super_opens(),
        "",
        &[
            (words::start_opens_menu(), Opens::Menu),
            (words::start_opens_search(), Opens::Search),
        ],
        |settings| &mut settings.start.opens,
    );
    let position = sheet.drops(words::start_position(), "", stands, |settings| {
        &mut settings.start.stands
    });
    let sidebar = sheet.switch(
        words::start_sidebar(),
        words::start_sidebar_about(),
        |settings| &mut settings.start.has_a_sidebar,
    );
    vec![opens_with, super_key, position, sidebar, size(app, sheet)]
}

fn size(app: &SettingsApp, sheet: &mut Sheet) -> Row {
    const LENGTH: Reach<u32> = Reach {
        least: Start::SMALLEST,
        most: Start::LARGEST,
        step: 1.0,
        unit: "px",
    };

    let start = &app.settings.start;
    let usual = Start::default();

    let is_usual = start.size() == usual.size();
    let (wide, tall) = start.size();

    let reset = Change::by(|settings| {
        let usual = Start::default();

        settings.start.width = usual.width;
        settings.start.height = usual.height;
    });
    let sides = vec![
        sheet.number(words::width(), "", LENGTH, |settings| {
            &mut settings.start.width
        }),
        sheet.number(words::height(), "", LENGTH, |settings| {
            &mut settings.start.height
        }),
    ];
    let ends = vec![
        in_a_card::small(format!("{wide} × {tall}"), Tone::Faint),
        in_a_card::button(
            "usual size of the start menu",
            words::taskbar_as_at_first(),
            (Tone::Plain, None),
            (!is_usual).then(|| reset.into()),
        ),
    ];

    Row::opening(
        Head::of(words::size(), words::start_size_about(), ends),
        app.fold("size of the start menu"),
        sides,
    )
    .only_to_open()
}

fn row_with(parts: Vec<Element<Message>>) -> Element<Message> {
    const BETWEEN: u16 = 12;

    Element::apart(BETWEEN, parts)
}

fn what_it_shows(app: &SettingsApp, sheet: &mut Sheet) -> Vec<Row> {
    let start = &app.settings.start;
    let pages = [StartPage::Pinned, StartPage::All].map(|page| {
        switched(
            Chosen::Page(page),
            (icon_of_a_page(page), name_of_a_page(page)),
            start.pages.contains(&page),
        )
    });
    let shows_most_used = start.parts.contains(&StartPart::MostUsed);
    let most_used = most_used(app, shows_most_used, sheet);

    pages
        .into_iter()
        .chain([most_used, recent(start), pin_an_app(app)])
        .collect()
}

fn most_used(app: &SettingsApp, is_on: bool, sheet: &mut Sheet) -> Row {
    let part = StartPart::MostUsed;
    let (icon, name) = (icon_of_a_part(part), name_of_a_part(part));

    if !is_on {
        return switched(Chosen::Part(part), (icon, name), is_on);
    }

    let count = sheet.number(
        words::start_used_most_count(),
        "",
        Reach {
            least: 1,
            most: Start::MOST_USED_AT_MOST,
            step: 1.0,
            unit: "",
        },
        |settings| &mut settings.start.most_used,
    );
    let turned = Message::StartMenu(Asked::TakeOff(Chosen::Part(part)));

    Row::opening(
        Head::of(name, "", vec![only_a_switch(name, is_on, turned)]).with_a_sign(icon),
        app.fold("most used apps"),
        vec![count],
    )
}

fn switched(chosen: Chosen, (icon, name): (Icon, &str), is_on: bool) -> Row {
    let asked = if is_on {
        Asked::TakeOff(chosen)
    } else {
        Asked::Bring(chosen)
    };

    Row::of(
        name,
        "",
        row_with(vec![
            in_a_card::sign(icon, Tone::Faint),
            Element::switch(name, is_on, Message::StartMenu(asked)),
        ]),
    )
}

fn recent(start: &Start) -> Row {
    let (name, about) = (
        name_of_a_page(StartPage::Recent),
        words::start_recent_about(),
    );
    let turned = Change::to(
        |settings: &mut Settings| &mut settings.start.recent_files,
        !start.recent_files,
    );

    Row::of(
        name,
        &format!("{about} {}", words::start_forget_recent()),
        row_with(vec![
            in_a_card::sign(icon_of_a_page(StartPage::Recent), Tone::Faint),
            in_a_card::words(name, about),
            in_a_card::button(
                "clear recent files",
                common::clear(),
                (Tone::Plain, None),
                Some(Message::ForgetRecentFiles),
            )
            .told(words::start_forget_recent_about()),
            only_a_switch(name, start.recent_files, turned.into()),
        ]),
    )
}

fn pin_an_app(app: &SettingsApp) -> Row {
    let name = words::start_pin_an_app();
    let pinned = app.settings.start.pinned.clone();
    let others: Vec<(String, String)> = app
        .shortcuts
        .programs
        .iter()
        .filter(|program| !pinned.contains(&program.id))
        .map(|program| (program.id.clone(), program.name.clone()))
        .collect();
    let menu = Rc::new(move || {
        let entries = others
            .iter()
            .map(|(id, name)| Entry {
                means: Message::StartMenu(Asked::Bring(Chosen::App(id.clone()))),
                icon: Icon::Blank,
                text: name.clone(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        vec![entries]
    });
    let control = Setting::Drops {
        text: words::start_choose_an_app().to_owned(),
        drops: Drops::Menu(menu),
    };

    Row::of(
        name,
        "",
        row_with(vec![
            in_a_card::sign(Icon::Plus, Tone::Faint),
            Element::setting(name, "", control, None),
        ]),
    )
}

fn places(app: &SettingsApp) -> Vec<Row> {
    let start = app.start_menu.shown(&app.settings.start);
    let shown = start.places.iter().map(|place| (place.clone(), true));
    let hidden = StartPlace::ALL
        .into_iter()
        .filter(|place| !start.places.contains(place))
        .map(|place| (place, false));
    let add = words::start_add_a_folder();

    shown
        .chain(hidden)
        .map(|(place, is_on)| row_of_a_place(&place, is_on))
        .chain([Row::of(
            add,
            "",
            Area {
                ground: Ground::Clear,
                means: Some(Message::StartMenu(Asked::AddAFolder)),
                ..Area::of(
                    "add a folder to the start menu",
                    row_with(vec![
                        in_a_card::sign(Icon::Plus, Tone::Faint),
                        in_a_card::words(add, ""),
                    ]),
                )
            }
            .into(),
        )])
        .collect()
}

fn row_of_a_place(place: &StartPlace, is_on: bool) -> Row {
    const DOTS: f32 = 14.0;

    let name = name_of_a_place(place);
    let chosen = Chosen::Place(place.clone());

    let Row {
        name: of_the_row,
        about,
        element,
        opens,
    } = switched(chosen.clone(), (icon_of_a_place(place), &name), is_on);
    let handle = if is_on {
        in_a_card::sign_of(DOTS, Icon::Grip, Tone::Faint)
    } else {
        Element::blank(DOTS, DOTS)
    };

    Row {
        name: of_the_row,
        about,
        opens,
        element: Placed {
            key: format!("row of {chosen}"),
            name,
            group: "rows of the folders",
            is_in_a_grid: false,
            can_leave: false,
            is_chosen: false,
            carried: is_on.then(|| {
                let carried: vde_toolkit::Turned<Message, Shuffle> = Rc::new(move |shuffle| {
                    Message::StartMenu(Asked::Carried(chosen.clone(), shuffle))
                });

                carried
            }),
            menu: None,
            inner: row_with(vec![handle, element]),
        }
        .into(),
    }
}

fn buttons(sheet: &mut Sheet) -> Vec<Row> {
    let now = sheet.now(|settings: &mut Settings| &mut settings.start.buttons);

    StartButton::TO_CHOOSE
        .map(|button| {
            switched(
                Chosen::Button(button),
                (icon_of_a_button(button), name_of_a_button(button)),
                now.contains(&button),
            )
        })
        .into()
}

fn name_of_a_stand(stands: StartStands, is_upright: bool) -> &'static str {
    match (stands, is_upright) {
        (StartStands::Button, _) => words::start_at_its_button(),
        (StartStands::Start, false) => words::edge_left(),
        (StartStands::Start, true) => words::edge_top(),
        (StartStands::Middle, _) => words::start_in_the_middle(),
        (StartStands::End, false) => words::edge_right(),
        (StartStands::End, true) => words::edge_bottom(),
    }
}
