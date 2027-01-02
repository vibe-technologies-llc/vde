mod arranging;
mod preview;
mod rows;
#[cfg(test)]
mod scenes;
#[cfg(test)]
mod tests;

use std::{path::Path, rc::Rc, thread};

use jiff::ZonedDateTime;
use vde_config::{Part, SeenIcon, Watch};
use vde_core::{Edge, Picture};
use vde_taskbar::{Chosen, icon_of};
use vde_theme::Appearance;
use vde_toolkit::{
    Area, BarButton, Brought, Choice, Element, Ground, Leads, Post, Shown, Shuffle, Tone,
    in_a_card, widgets::Icon,
};
use vde_words::common;

pub use self::{
    arranging::{Arranging, Asked, Before, Tab},
    preview::Preview,
};
use self::{
    preview::name_of_an_app,
    rows::{Section, of_the_place, of_what_is_chosen},
};
use crate::{
    Message, SettingsApp, large,
    pages::appearance::desk_with_its_bar,
    sheet::{Body, Change, Group, Sheet},
    words,
};

#[derive(Clone, Debug)]
pub struct Remembered {
    pub seen: SeenIcon,
    pub picture: Option<Picture>,
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    for place in places() {
        for section in sections_at(app, &place) {
            sheet.group(section.name, section.rows);
        }
    }
}

pub fn place_with(app: &SettingsApp, group: &str, name: &str) -> Option<(Tab, Option<Chosen>)> {
    places().into_iter().find(|place| {
        sections_at(app, place)
            .iter()
            .any(|section| section.name == group && section.rows.iter().any(|row| row.name == name))
    })
}

fn places() -> Vec<(Tab, Option<Chosen>)> {
    const WITH_SETTINGS: [Part; 10] = [
        Part::Time,
        Part::Windows,
        Part::Signs,
        Part::Status,
        Part::Desks,
        Part::Progress,
        Part::Player,
        Part::Clipboard,
        Part::Start,
        Part::Keyboard,
    ];

    WITH_SETTINGS
        .into_iter()
        .map(|part| (Tab::Items, Some(Chosen::Item(part))))
        .chain([(Tab::Place, None)])
        .collect()
}

fn sections_at(app: &SettingsApp, (tab, chosen): &(Tab, Option<Chosen>)) -> Vec<Section> {
    let sheet = &mut Sheet::of(&app.settings);

    match (tab, chosen) {
        (Tab::Place, _) => of_the_place(app, sheet),
        (Tab::Items, Some(chosen)) => of_what_is_chosen(app, sheet, chosen),
        (Tab::Items, None) => Vec::new(),
    }
}

pub fn page(app: &SettingsApp, marked: Option<(&str, &str)>) -> Element<Message> {
    let arranging = &app.taskbar;
    let preview = Preview::of(app, ZonedDateTime::now());
    let undo = arranging
        .can_be_undone()
        .then_some(Message::Taskbar(Asked::Undo));
    let name = vde_config::Page::Panel.name();

    let head = Element::row(vec![
        large(name).spoken(name),
        Element::Spread,
        plain_button(Some(Icon::Undo), common::undo(), undo),
        plain_button(
            None,
            words::taskbar_as_at_first(),
            Some(Message::Taskbar(Asked::AsAtFirst)),
        ),
    ]);
    let tabs = Tab::ALL.map(|tab| Choice {
        text: match tab {
            Tab::Items => words::panel_what_is_on_it(),
            Tab::Place => words::taskbar_position_and_size(),
        }
        .to_owned(),
        tone: Tone::Plain,
        means: Message::Taskbar(Asked::Turned(tab)),
    });
    let place = Tab::ALL.iter().position(|tab| *tab == arranging.tab);
    let chosen = (arranging.tab, arranging.chosen.clone());
    let sections = sections_at(app, &chosen)
        .into_iter()
        .map(|section| listed(section, marked));
    let below: Vec<Element<Message>> = match arranging.tab {
        Tab::Items => std::iter::once(Element::prose(words::taskbar_how_to_arrange(), Tone::Faint))
            .chain(
                arranging
                    .chosen
                    .as_ref()
                    .map(|chosen| head_of_what_is_chosen(app, &preview, chosen)),
            )
            .chain(sections)
            .chain([
                Element::label(words::taskbar_add_items()),
                what_is_added(app, &preview),
            ])
            .collect(),

        Tab::Place => vec![Element::label(words::panel_edge()), edges(app)]
            .into_iter()
            .chain(sections)
            .collect(),
    };

    Element::column(vec![
        head,
        Element::Segmented(tabs.into(), place),
        preview.view(),
        Element::tab_of(
            "parts of the taskbar",
            (place.unwrap_or_default(), arranging.tab.key()),
            Element::column(below),
        ),
    ])
}

fn head_of_what_is_chosen(
    app: &SettingsApp,
    preview: &Preview<'_>,
    chosen: &Chosen,
) -> Element<Message> {
    const SIDE: f32 = 20.0;

    let (lead, end) = match chosen {
        Chosen::Item(part) => (
            vec![
                in_a_card::sign(icon_of(*part), Tone::Accent),
                Element::heading(preview.name_of_the_item(*part)),
            ],
            plain_button(
                Some(Icon::Trash),
                words::take_it_away(),
                Some(Message::Taskbar(Asked::TakeOff(*part))),
            ),
        ),

        Chosen::App(program) => {
            let is_pinned = app.settings.panel.pinned.contains(program);
            let pin = if is_pinned {
                words::taskbar_unpin()
            } else {
                words::taskbar_pin()
            };
            let of_all = Asked::Choose(Chosen::Item(Part::Windows));

            (
                vec![
                    in_a_card::sign(icon_of(Part::Windows), Tone::Faint),
                    Element::link(
                        vde_taskbar::name_of(Part::Windows),
                        Message::Taskbar(of_all),
                    ),
                    Element::toned("›", Tone::Faint),
                    in_a_card::pictured(preview.picture_of(program), Icon::Window, SIDE),
                    Element::heading(name_of_an_app(program, app.program(program))),
                ],
                plain_button(
                    Some(Icon::Pin),
                    pin,
                    Some(Message::Taskbar(Asked::Pin(program.clone(), !is_pinned))),
                ),
            )
        }
    };

    Element::row(lead.into_iter().chain([Element::Spread, end]).collect())
}

fn what_is_added(app: &SettingsApp, preview: &Preview<'_>) -> Element<Message> {
    const IN_A_ROW: usize = 4;
    const LEAST_WIDE: f32 = 138.0;

    let least_wide = LEAST_WIDE * app.settings.text.size.max(1.0) as f32;

    let parts = preview.what_can_be_added().into_iter().map(|part| {
        let name = vde_taskbar::name_of(part);
        let tile = tile_to_add(
            (icon_of(part), name),
            Message::Taskbar(Asked::Bring(part)),
            app.taskbar.is_coming(part),
        );
        let brought = Brought {
            told: name.to_owned(),
            carried: Rc::new(move |shuffle: Shuffle| {
                Message::Taskbar(Asked::Carried(Chosen::Item(part), shuffle))
            }),
        };

        Element::Brought(brought, Box::new(tile))
    });
    let own = [
        (Icon::Command, words::taskbar_own_opens(), false),
        (Icon::Folder, words::taskbar_own_opens_folder(), true),
    ]
    .map(|(icon, name, is_a_folder)| {
        tile_to_add(
            (icon, name),
            Message::Taskbar(Asked::AddAnOwn { is_a_folder }),
            false,
        )
    });

    Element::Wrapped(IN_A_ROW, least_wide, parts.chain(own).collect())
}

fn edges(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 70.0;

    let is_on_dark = app.settings.appearance == Appearance::Dark;
    let now = app.settings.panel.edge;

    let all = [
        (words::edge_bottom(), Edge::Bottom),
        (words::edge_top(), Edge::Top),
        (words::edge_left(), Edge::Left),
        (words::edge_right(), Edge::Right),
    ]
    .map(|(name, edge)| {
        Element::Shown(Shown {
            name: name.to_owned(),
            tall: TALL,
            draw: desk_with_its_bar(edge, is_on_dark),
            is_chosen: edge == now,
            is_open: false,
            means: Some(Change::by(move |settings| settings.panel.edge = edge).into()),
            menu: None,
        })
    });

    Element::row(all.into())
}

fn listed(section: Section, marked: Option<(&str, &str)>) -> Element<Message> {
    let Section {
        name,
        is_headed,
        rows,
    } = section;

    if rows.is_empty() {
        return Element::prose(words::taskbar_no_tray_icons(), Tone::Faint);
    }

    let wanted = marked
        .filter(|(group, _)| *group == name)
        .map(|(_, row)| row);
    let rows = rows
        .into_iter()
        .map(|row| crate::sheet::Row {
            element: in_a_card::setting(row.element),
            ..row
        })
        .collect();
    let group = Group {
        name: if is_headed { name } else { String::new() },
        body: Body::Rows(rows),
        lies: vde_toolkit::sheet::Lies::InACard(None),
    };

    match wanted {
        Some(wanted) => group.with_one_marked(wanted),
        None => group,
    }
    .view()
}

pub fn plain_button(icon: Option<Icon>, text: &str, means: Option<Message>) -> Element<Message> {
    Element::BarButton(BarButton {
        icon,
        swatch: None,
        text: text.to_owned(),
        is_chosen: false,
        is_main: false,
        is_small: false,
        leads: Leads::Nowhere,
        means,
        menu: None,
    })
}

pub fn tile_to_add(
    (icon, name): (Icon, &str),
    means: Message,
    is_being_brought: bool,
) -> Element<Message> {
    const TALL: f32 = 32.0;
    const ASIDE: f32 = 11.0;
    const SIGN: f32 = 16.0;

    let tone = if is_being_brought {
        Tone::Faint
    } else {
        Tone::Plain
    };

    Area {
        ground: Ground::Card,
        least: TALL,
        around: (ASIDE, 0.0),
        means: Some(means),
        ..Area::of(
            format!("add {name}"),
            Element::row(vec![
                in_a_card::sign_of(SIGN, icon, Tone::Faint),
                Element::toned(name, tone),
            ]),
        )
    }
    .into()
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
