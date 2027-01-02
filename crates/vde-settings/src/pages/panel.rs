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
use vde_taskbar::{Chosen, icon_of, name_of};
use vde_toolkit::{
    Area, BarButton, Brought, Choice, Element, Ground, Leads, Post, Room, Setting, Shuffle, Tone,
    in_a_card,
    sheet::{Body, Lies},
    widgets::{Icon, Rect, Sketch, mixed},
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
    Message, SettingsApp,
    pages::{below_a_head, title_of},
    scenes::{Scene, pick},
    sheet::{Change, Group, Row, Sheet, laid},
    words,
};

#[derive(Clone, Debug)]
pub struct Remembered {
    pub seen: SeenIcon,
    pub picture: Option<Picture>,
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let edge = sheet.drops(
        words::panel_edge(),
        "",
        named_edges()
            .map(|(name, edge)| (name.to_owned(), edge))
            .into(),
        |settings| &mut settings.panel.edge,
    );

    sheet.found("", vec![edge]);
    sheet.found(words::panel_what_is_on_it(), items(app));

    for place in places() {
        for section in sections_at(app, &place) {
            sheet.group(section.name, section.rows);
        }
    }
}

fn items(app: &SettingsApp) -> Vec<Row> {
    let shown = app.settings.panel.items();

    what_can_be_shown(app)
        .into_iter()
        .map(|part| {
            let is_on = shown.contains(&part);
            let turned = if is_on {
                Asked::TakeOff(part)
            } else {
                Asked::Bring(part)
            };
            let name = name_of(part);

            Row::of(
                name,
                "",
                Element::setting(
                    name,
                    "",
                    Setting::Switch {
                        is_on,
                        turned: Message::Taskbar(turned),
                    },
                    None,
                ),
            )
        })
        .collect()
}

fn what_can_be_shown(app: &SettingsApp) -> Vec<Part> {
    let shown = app.settings.panel.items();
    let missing = Preview::of(app, ZonedDateTime::now())
        .what_can_be_added()
        .into_iter()
        .filter(|part| !shown.contains(part));

    shown
        .iter()
        .copied()
        .filter(|part| !matches!(part, Part::Own(_)))
        .chain(missing)
        .collect()
}

pub fn place_with(app: &SettingsApp, group: &str, name: &str) -> Option<(Tab, Option<Chosen>)> {
    if group == words::panel_what_is_on_it() {
        let shown = app.settings.panel.items();
        let chosen = shown.into_iter().find(|part| name_of(*part) == name);

        return Some((Tab::Items, chosen.map(Chosen::Item)));
    }

    if group.is_empty() && name == words::panel_edge() {
        return Some((Tab::Place, None));
    }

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
    const BELOW_THE_TABS: f32 = 16.0;
    const BELOW_THE_PREVIEW: f32 = 12.0;

    let arranging = &app.taskbar;
    let preview = Preview::of(app, ZonedDateTime::now());
    let undo = arranging
        .can_be_undone()
        .then_some(Message::Taskbar(Asked::Undo));
    let name = vde_config::Page::Panel.name();

    let ends = undo_and_reset(undo, Message::Taskbar(Asked::AsAtFirst));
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

    below_a_head(
        "head of the taskbar",
        title_of(name, Some(ends)),
        Element::stacked(vec![
            Element::Segmented(tabs.into(), place),
            Element::gap(BELOW_THE_TABS),
            preview.view(),
            Element::gap(BELOW_THE_PREVIEW),
            Element::tab_of(
                "parts of the taskbar",
                (place.unwrap_or_default(), arranging.tab.key()),
                laid(below_the_preview(app, &preview, marked)),
            ),
        ]),
    )
}

fn below_the_preview(
    app: &SettingsApp,
    preview: &Preview<'_>,
    marked: Option<(&str, &str)>,
) -> Vec<Group> {
    const BELOW_A_HEAD: f32 = 8.0;

    let arranging = &app.taskbar;
    let chosen = (arranging.tab, arranging.chosen.clone());
    let sections = sections_at(app, &chosen)
        .into_iter()
        .map(|section| listed(section, marked));
    let mut sheet = Sheet::of(&app.settings);

    match arranging.tab {
        Tab::Items => {
            sheet.note(words::taskbar_how_to_arrange());

            if let Some(chosen) = &arranging.chosen {
                let head = head_of_what_is_chosen(app, preview, chosen);

                sheet.picture("", BELOW_A_HEAD, head);
            }

            sheet.groups.extend(sections);
            sheet.free(words::taskbar_add_items(), what_is_added(app, preview));
        }

        Tab::Place => {
            sheet.picture(words::panel_edge(), BELOW_A_HEAD, edges(app));
            sheet.groups.extend(sections);
        }
    }

    sheet.groups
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

fn named_edges() -> [(&'static str, Edge); 4] {
    [
        (words::edge_bottom(), Edge::Bottom),
        (words::edge_top(), Edge::Top),
        (words::edge_left(), Edge::Left),
        (words::edge_right(), Edge::Right),
    ]
}

fn edges(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 76.0;
    const LEAST_WIDE: f32 = 120.0;

    let now = app.settings.panel.edge;
    let scene = Scene::of(app);
    let all = named_edges().map(|(name, edge)| {
        let scene = scene.clone();

        pick(
            name,
            TALL,
            edge == now,
            Change::by(move |settings| settings.panel.edge = edge).into(),
            move |within, on| draw_a_bar_at(edge, &scene, within, on),
        )
    });

    Element::Wrapped(all.len(), LEAST_WIDE, all.into())
}

fn draw_a_bar_at(edge: Edge, scene: &Scene, within: Rect, on: &mut Sketch<'_>) {
    const THICK: f32 = 10.0;
    const SIGN: f32 = 4.0;
    const FROM_ONE_TO_THE_NEXT: f32 = 8.0;
    const SIGNS: [(u8, bool); 6] = [
        (0, false),
        (1, false),
        (2, false),
        (2, true),
        (1, true),
        (0, true),
    ];

    let thick = on.of(THICK);
    let is_upright = matches!(edge, Edge::Left | Edge::Right);
    let bar = match edge {
        Edge::Top => Rect {
            height: thick,
            ..within
        },
        Edge::Bottom => Rect {
            y: within.bottom() - thick,
            height: thick,
            ..within
        },
        Edge::Left => Rect {
            width: thick,
            ..within
        },
        Edge::Right => Rect {
            x: within.right() - thick,
            width: thick,
            ..within
        },
    };
    let (ground, ink) = (on.wear.bar, mixed(on.wear.bar, on.wear.text, 0.6));
    let (side, step) = (on.of(SIGN), on.of(FROM_ONE_TO_THE_NEXT));

    let inset = (thick - side) / 2.0;
    let long = if is_upright { bar.height } else { bar.width };

    scene.hang(within, on);
    on.fill(bar, ground, 0.0);

    for (place, is_at_the_end) in SIGNS {
        let along = inset + step * f32::from(place) + on.of(2.0);
        let along = if is_at_the_end {
            long - along - side
        } else {
            along
        };
        let (x, y) = if is_upright {
            (bar.x + inset, bar.y + along)
        } else {
            (bar.x + along, bar.y + inset)
        };

        on.fill(Rect::new(x, y, side, side), ink, side / 4.0);
    }
}

fn listed(section: Section, marked: Option<(&str, &str)>) -> Group {
    let Section {
        name,
        is_headed,
        rows,
    } = section;

    if rows.is_empty() {
        return Group {
            name: String::new(),
            body: Body::Free(Box::new(Element::prose(
                words::taskbar_no_tray_icons(),
                Tone::Faint,
            ))),
            lies: Lies::AsANote,
        };
    }

    let wanted = marked
        .filter(|(group, _)| *group == name)
        .map(|(_, row)| row);
    let group = Group {
        name: if is_headed { name } else { String::new() },
        body: Body::Rows(rows),
        lies: Lies::InACard(None),
    };

    match wanted {
        Some(wanted) => group.with_one_marked(wanted),
        None => group,
    }
}

pub fn undo_and_reset(undo: Option<Message>, reset: Message) -> Element<Message> {
    const BETWEEN: u16 = 4;
    const LIFTED: f32 = -2.0;

    Element::with_room(
        Room {
            above: LIFTED,
            ..Room::default()
        },
        Element::apart(
            BETWEEN,
            vec![
                plain_button(Some(Icon::Undo), common::undo(), undo),
                plain_button(None, words::taskbar_as_at_first(), Some(reset)),
            ],
        ),
    )
}

pub fn plain_button(icon: Option<Icon>, text: &str, means: Option<Message>) -> Element<Message> {
    Element::BarButton(BarButton {
        icon,
        swatch: None,
        text: text.to_owned(),
        is_chosen: false,
        is_main: false,
        is_small: true,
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
