use std::{path::Path, rc::Rc, thread};

use vde_config::{Buttons, Hiding, OwnSign, Page, Panel, Part, SeenIcon, Shows, Watch};
use vde_core::{Edge, Picture};
use vde_toolkit::{Drawn, Element, Post, Setting, widgets::Icon};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    sheet::{Change, Reach, Row, Sheet},
    words,
};

type Said = fn() -> &'static str;

#[derive(Clone, Debug)]
pub struct Remembered {
    pub seen: SeenIcon,
    pub picture: Option<Picture>,
}

#[derive(Clone)]
enum Face {
    Sign(Icon),
    Program(Picture),
}

const PARTS: [(Part, Said, Said); 9] = [
    (Part::Start, words::panel_part_start, || ""),
    (
        Part::Desks,
        words::group_desktops,
        words::panel_part_desks_about,
    ),
    (
        Part::Windows,
        words::group_windows,
        words::panel_part_windows_about,
    ),
    (
        Part::Space,
        words::panel_part_space,
        words::panel_part_space_about,
    ),
    (
        Part::StaysLit,
        words::panel_part_stays_lit,
        words::panel_part_stays_lit_about,
    ),
    (
        Part::Clipboard,
        words::clipboard,
        words::panel_part_clipboard_about,
    ),
    (
        Part::Signs,
        words::panel_part_signs,
        words::panel_part_signs_about,
    ),
    (Part::Day, words::panel_part_day, || ""),
    (Part::Time, words::panel_part_time, || ""),
];

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let edges = [
        (words::edge_bottom(), Edge::Bottom),
        (words::edge_top(), Edge::Top),
        (words::edge_left(), Edge::Left),
        (words::edge_right(), Edge::Right),
    ];
    let sizes = [
        (words::size_slim(), 36),
        (words::size_medium(), 48),
        (words::size_large(), 60),
        (words::size_extra_large(), 76),
    ];
    let shown = [
        (words::icons(), Buttons::Icons),
        (words::panel_names(), Buttons::Names),
    ];
    let hidings = [
        (words::panel_hides_never(), Hiding::Never),
        (words::panel_hides_when_touched(), Hiding::WhenTouched),
        (words::panel_hides_always(), Hiding::Always),
    ];

    let is_one_of_several = app.screens.here.len() > 1;
    let is_everywhere = app.settings.panel.is_everywhere;
    let screens = [(words::panel_first_screen().to_owned(), None)]
        .into_iter()
        .chain(
            app.screens
                .here
                .iter()
                .map(|screen| (screen.label(), Some(screen.name().to_owned()))),
        )
        .collect();
    let mut place = vec![
        sheet.choice(words::panel_edge(), "", &edges, |settings| {
            &mut settings.panel.edge
        }),
        sheet.choice(
            words::size(),
            words::panel_size_about(),
            &sizes,
            |settings| &mut settings.panel.thickness,
        ),
        sheet.number(
            words::panel_exact_size(),
            "",
            Reach {
                least: Panel::THINNEST,
                most: Panel::THICKEST,
                step: 2.0,
                unit: "px",
            },
            |settings| &mut settings.panel.thickness,
        ),
    ];

    place.push(sheet.switch(
        words::panel_floats(),
        words::panel_floats_about(),
        |settings| &mut settings.panel.floats,
    ));

    if app.settings.panel.floats {
        place.push(sheet.switch(
            words::panel_makes_way(),
            words::panel_makes_way_about(),
            |settings| &mut settings.panel.makes_way,
        ));
    }

    place.push(sheet.choice(
        words::panel_hides(),
        words::panel_hides_about(),
        &hidings,
        |settings| &mut settings.panel.hides,
    ));

    if is_one_of_several {
        place.push(sheet.switch(words::panel_every_screen(), "", |settings| {
            &mut settings.panel.is_everywhere
        }));
    }

    if is_one_of_several && !is_everywhere {
        place.push(sheet.drops(words::screen(), "", screens, |settings| {
            &mut settings.panel.screen
        }));
    }

    let is_upright = matches!(app.settings.panel.edge, Edge::Left | Edge::Right);
    let shown_by = (!is_upright).then(|| {
        sheet.choice(words::panel_show_windows_by(), "", &shown, |settings| {
            &mut settings.panel.buttons
        })
    });
    let mut windows: Vec<Row> = shown_by.into_iter().collect();

    windows.push(sheet.switch(words::panel_one_button(), "", |settings| {
        &mut settings.panel.is_stacked
    }));
    windows.push(sheet.switch(words::panel_previews(), "", |settings| {
        &mut settings.panel.shows_previews
    }));

    place.push(sheet.switch(
        words::panel_locked(),
        words::panel_locked_about(),
        |settings| &mut settings.panel.is_locked,
    ));

    if is_one_of_several && is_everywhere {
        windows.push(
            sheet.switch(words::panel_only_own_windows(), "", |settings| {
                &mut settings.panel.shows_only_its_windows
            }),
        );
    }

    let parts = parts_of(&app.settings.panel.parts);

    let icons = icons_of(&app.settings.panel, &app.remembered);

    sheet.group(words::place(), place);
    sheet.group(words::panel_what_is_on_it(), parts);
    sheet.group(words::panel_icons_on_the_right(), icons);
    sheet.group(words::panel_windows_on_it(), windows);
}

pub fn follow_the_icons(post: Post<Message>) {
    let Some(list) = SeenIcon::place() else {
        return;
    };

    thread::spawn(move || {
        let watch = Watch::over(list.clone());

        post.send(Message::Remembered(remembered(&list)));

        match watch {
            Ok(watch) => {
                while watch.wait().is_ok() {
                    post.send(Message::Remembered(remembered(&list)));
                }
            }

            Err(error) => {
                eprintln!("vde-settings: new icons of the taskbar are not seen: {error}");
            }
        }
    });
}

fn remembered(list: &Path) -> Vec<Remembered> {
    const SIDE: u32 = 48;

    SeenIcon::load_from(list)
        .into_iter()
        .map(|seen| {
            let picture = vde_picture::icon(&SeenIcon::picture_beside(list, &seen.id), SIDE)
                .ok()
                .map(Picture::from);

            Remembered { seen, picture }
        })
        .collect()
}

fn icons_of(taskbar: &Panel, remembered: &[Remembered]) -> Vec<Row> {
    let own = OwnSign::ALL.into_iter().map(|sign| {
        let (name, icon) = match sign {
            OwnSign::Music => (words::panel_icon_music(), Icon::Playing),
            OwnSign::Clipboard => (words::clipboard(), Icon::Paste),
            OwnSign::Drives => (words::panel_icon_drives(), Icon::Usb),
            OwnSign::Microphone => (words::panel_icon_microphone(), Icon::Microphone),
            OwnSign::LitScreen => (words::panel_icon_lit_screen(), Icon::Sun),
            OwnSign::Bluetooth => (Page::Bluetooth.name(), Icon::Bluetooth),
            OwnSign::Network => (Page::Network.name(), Icon::Strong),
            OwnSign::Sound => (Page::Sound.name(), Icon::Loud),
            OwnSign::Power => (words::panel_icon_power(), Icon::Full),
            OwnSign::Notifications => (common::notifications(), Icon::Bell),
        };

        row_of_an_icon(taskbar, sign.id(), name, Face::Sign(icon))
    });
    let mut programs: Vec<&Remembered> = remembered.iter().collect();

    programs.sort_by_key(|program| {
        let place = taskbar
            .icon_order
            .iter()
            .position(|id| *id == program.seen.id)
            .unwrap_or(taskbar.icon_order.len());

        (place, program.seen.name.to_lowercase())
    });

    programs
        .into_iter()
        .map(|program| {
            let face = program
                .picture
                .clone()
                .map_or(Face::Sign(Icon::Window), Face::Program);

            row_of_an_icon(taskbar, &program.seen.id, &program.seen.name, face)
        })
        .chain(own)
        .collect()
}

fn row_of_an_icon(taskbar: &Panel, id: &str, name: &str, face: Face) -> Row {
    let choices = [
        (words::panel_icon_always(), Shows::Always),
        (words::panel_icon_behind(), Shows::BehindTheArrow),
        (words::panel_icon_never(), Shows::Never),
    ];
    let shows = taskbar.shows(id);
    let shown_as = |shows: Shows| {
        let id = id.to_owned();

        Change::by(move |settings| settings.panel.show(&id, shows)).into()
    };

    let control = Setting::Choice {
        chosen: choices.iter().position(|(_, known)| *known == shows),
        options: choices
            .iter()
            .map(|(text, choice)| ((*text).to_owned(), shown_as(*choice)))
            .collect(),
    };
    let undo = (shows != Shows::Always).then(|| shown_as(Shows::Always));

    Row::of(
        name,
        "",
        Element::row(vec![
            drawn_face(face),
            Element::setting(name, "", control, undo),
        ]),
    )
}

fn drawn_face(face: Face) -> Element<Message> {
    const SIDE: f32 = 20.0;
    const SIGN: f32 = 16.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |rect, on| match &face {
            Face::Sign(icon) => {
                let wear = *on.wear;

                on.icon_within(rect, SIGN, *icon, wear.text, wear.ground);
            }

            Face::Program(picture) => on.picture_amid(rect, on.of(SIDE), picture),
        }),
    })
}

fn parts_of(shown: &[Part]) -> Vec<Row> {
    let left_out = PARTS
        .iter()
        .map(|(part, ..)| *part)
        .filter(|part| !shown.contains(part));

    shown
        .iter()
        .copied()
        .chain(left_out)
        .map(|part| row_of(part, shown))
        .collect()
}

fn row_of(part: Part, shown: &[Part]) -> Row {
    let (name, about) = PARTS
        .into_iter()
        .find(|(known, ..)| *known == part)
        .map_or(("", ""), |(_, name, about)| (name(), about()));
    let at = shown.iter().position(|known| *known == part);
    let turned = Change::by(move |settings| settings.panel.turn(part));
    let step = |icon, by: isize| {
        let to = at
            .and_then(|at| at.checked_add_signed(by))
            .filter(|to| *to < shown.len());

        Element::icon(
            icon,
            to.zip(at).map(|(to, at)| {
                Change::by(move |settings| {
                    let parts = &mut settings.panel.parts;

                    if at.max(to) < parts.len() {
                        parts.swap(at, to);
                    }
                })
                .into()
            }),
        )
    };

    let switch = Element::setting(
        name,
        about,
        Setting::Switch {
            is_on: at.is_some(),
            turned: turned.into(),
        },
        None,
    );

    Row::of(
        name,
        about,
        Element::row(vec![
            step(Icon::Up, -1).told(words::before_the_one_above()),
            step(Icon::Down, 1).told(words::after_the_one_below()),
            switch,
        ]),
    )
}

#[cfg(test)]
mod tests {
    use vde_config::{SeenIcon, Settings, Shows};

    use super::{Remembered, fill};
    use crate::{
        SettingsApp,
        sheet::{Body, Sheet},
    };

    #[test]
    fn every_icon_there_is_or_was_has_a_row_in_the_order_of_the_taskbar() {
        let remembered = |id: &str, name: &str| Remembered {
            seen: SeenIcon {
                id: id.to_owned(),
                name: name.to_owned(),
            },
            picture: None,
        };
        let mut app = SettingsApp {
            remembered: vec![remembered("chat", "Parley"), remembered("sync", "Cloud")],
            ..SettingsApp::default()
        };

        app.settings.panel.icon_order = vec!["chat".to_owned()];
        app.settings.panel.show("sync", Shows::Never);

        let mut sheet = Sheet::of(&Settings::default());

        fill(&mut sheet, &app);

        let group = sheet
            .groups
            .iter()
            .find(|group| group.name == "Icons on the right")
            .unwrap();
        let rows = match &group.body {
            Body::Rows(rows) => rows,
            Body::Free(_) => panic!("icons must be searchable rows"),
        };
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();

        assert_eq!(
            names,
            [
                "Parley",
                "Cloud",
                "Media player",
                "Clipboard",
                "Drives you plugged in",
                "Microphone in use",
                "Screen kept on",
                "Bluetooth",
                "Network",
                "Sound",
                "Battery and power",
                "Notifications",
            ]
        );
    }
}
