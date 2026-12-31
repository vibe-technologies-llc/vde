use std::rc::Rc;

use vde_toolkit::{
    Area, BarButton, Button, Carried, Drawn, Element, Frame, Ground, Head, Leads, Many, Picks,
    Quick, Text, Tone, Typing, Wide,
    widgets::{Icon, Rect, Size, named},
};
use vde_words::sized;
use vde_work::name_of;

use super::{SEARCH_KEY, archive_header, facts::inside_facts_line, preview::preview_overlay};
use crate::{
    app::{ArchiveApp, Message},
    tree::{FileKind, Node, SortBy, Tick, VisibleRow},
    words,
    worker::{self},
};

const TREE_ROW_TALL: f32 = 34.0;

pub(super) fn inside_view(app: &ArchiveApp) -> Element<Message> {
    let head = inside_head(app);
    let body = inside_body(app);
    let foot = inside_foot(app);

    let framed = Element::framed(Frame {
        aside: None,
        head: Some(head),
        body,
        foot: Some(foot),
    });

    if let Some(preview) = &app.preview {
        return framed.under(vec![preview_overlay(preview)]);
    }

    framed
}

pub(super) fn inside_head(app: &ArchiveApp) -> Element<Message> {
    let left = archive_header(app, &inside_facts_line(app), 32.0);
    let search = Element::at_most(
        284.0,
        Element::Typing(Typing {
            key: SEARCH_KEY.to_owned(),
            text: app.search.clone(),
            unless_typed: words::search_placeholder().to_owned(),
            icon: Some(Icon::Search),
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::SearchTyped),
            entered: None,
        }),
    );
    let add = Element::bar_button(Icon::Plus, app.can_edit().then_some(Message::AddFiles))
        .told(words::menu_add_files());
    let menu = app.more_menu();
    let more = Element::BarButton(BarButton {
        icon: Some(Icon::More),
        swatch: None,
        text: String::new(),
        is_chosen: false,
        is_main: false,
        is_small: false,
        leads: Leads::ToAList,
        means: None,
        menu: Some(Rc::new(move || menu.clone())),
    });

    Element::around(
        12.0,
        10.0,
        Element::row(vec![left, Element::Spread, search, add, more]),
    )
}

pub(super) fn inside_body(app: &ArchiveApp) -> Element<Message> {
    let heads = Element::Heads(vec![
        Head {
            text: words::column_name().to_owned(),
            wide: None,
            is_at_the_end: false,
            is_falling: (app.tree.sort_by == SortBy::Name).then_some(app.tree.descending),
            means: Message::Sort(SortBy::Name),
            resized: None,
            menu: None,
        },
        Head {
            text: words::column_size().to_owned(),
            wide: Some(96.0),
            is_at_the_end: true,
            is_falling: (app.tree.sort_by == SortBy::Size).then_some(app.tree.descending),
            means: Message::Sort(SortBy::Size),
            resized: None,
            menu: None,
        },
    ]);

    let list_body = if app.tree.visible.is_empty() && !app.search.is_empty() {
        Element::around(
            24.0,
            48.0,
            Element::Hollow(
                Icon::Search,
                words::search_empty_title().to_owned(),
                words::search_empty_about().to_owned(),
            ),
        )
    } else if app.tree.visible.is_empty() && !app.scanning {
        Element::around(
            24.0,
            48.0,
            Element::Hollow(
                Icon::Folder,
                words::empty_archive().to_owned(),
                String::new(),
            ),
        )
    } else {
        let rows: Rc<Vec<VisibleRow>> = Rc::clone(&app.tree.visible);
        let nodes: Rc<Vec<Rc<Node>>> = Rc::clone(&app.tree.nodes);
        let icons: Rc<worker::Icons> = Rc::new(app.icons.clone());
        let chosen_state = Rc::new(app.chosen.clone());
        let can_edit = app.can_edit();
        let target_folder = app.target_folder.clone();
        let rows_for_menu = Rc::clone(&rows);
        let rows_for_name = Rc::clone(&rows);
        let nodes_for_menu = Rc::clone(&nodes);
        let chosen_for_menu = Rc::clone(&chosen_state);

        let many = Element::Many(Many {
            count: rows.len(),
            wide: None,
            tall: TREE_ROW_TALL,
            is_a_table: true,
            made: Rc::new(move |place| {
                let Some(visible) = rows.get(place) else {
                    return Element::Spread;
                };
                let node = &nodes[visible.node_id];

                tree_row(visible, node, &icons)
            }),
            picks: Some(Picks {
                chosen: Rc::new(app.chosen.clone()),
                has_the_keys: app.preview.is_none() && app.dialog.is_none(),
                said: Rc::new(Message::Picked),
                menu: Some(Rc::new(move || {
                    let Some(place) = chosen_for_menu.stands_at() else {
                        return Vec::new();
                    };
                    let Some(visible) = rows_for_menu.get(place) else {
                        return Vec::new();
                    };
                    let node = &nodes_for_menu[visible.node_id];

                    row_context_menu(node, can_edit, &target_folder)
                })),
                gives: Some(Rc::new(Carried::default)),
            }),
            naming: None,
            named: Some(Rc::new(move |place| {
                rows_for_name
                    .get(place)
                    .map_or(0, |row| named(("archive-entry", row.node_id)))
            })),
        });

        let scrolled = Element::scrolled("archive-tree", Element::around(8.0, 4.0, many));

        if app.can_edit() {
            scrolled.takes(Message::DropOnInside)
        } else {
            scrolled
        }
    };

    Element::close(vec![
        Element::around(8.0, 4.0, heads),
        Element::turning(format!("search-{}", app.search), (0.0, 0.0), list_body),
    ])
}

pub(super) fn tree_row(
    visible: &VisibleRow,
    node: &Node,
    icons: &worker::Icons,
) -> Element<Message> {
    let tick = node.tick;
    let node_id = node.id;

    let tick_box = Element::from(Area {
        key: format!("tick-{node_id}"),
        ground: Ground::Clear,
        wide: Wide::Fixed(24.0),
        least: 24.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(Message::ToggleTick(node_id)),
        menu: None,
        told: None,
        inner: Element::Drawn(Drawn {
            wide: Some(24.0),
            tall: 24.0,
            draw: Rc::new(move |rect, sketch| {
                let side = sketch.of(16.0);
                let box_rect = Rect::new(
                    rect.x + (rect.width - side) * 0.5,
                    rect.y + (rect.height - side) * 0.5,
                    side,
                    side,
                );
                let corner = sketch.of(5.0);

                match tick {
                    Tick::Empty => {
                        sketch.border(box_rect, sketch.wear.faint, corner, sketch.of(1.5));
                    }

                    Tick::All => {
                        sketch.fill(box_rect, sketch.wear.accent, corner);
                        sketch.icon_within(
                            box_rect,
                            11.0,
                            Icon::Check,
                            sketch.wear.on_accent,
                            sketch.wear.accent,
                        );
                    }

                    Tick::Some => {
                        sketch.fill(box_rect, sketch.wear.accent, corner);
                        sketch.icon_within(
                            box_rect,
                            11.0,
                            Icon::Minus,
                            sketch.wear.on_accent,
                            sketch.wear.accent,
                        );
                    }
                }
            }),
        }),
    });

    let indent = visible.depth as f32 * 20.0;
    let chevron_or_blank = if node.is_folder {
        let chevron = if node.expanded {
            Icon::Down
        } else {
            Icon::Right
        };

        Element::from(Area {
            key: format!("expand-{node_id}"),
            ground: Ground::Clear,
            wide: Wide::Fixed(18.0),
            least: 18.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: Some(Message::ToggleExpand(node_id)),
            menu: None,
            told: None,
            inner: Element::Sign(vde_toolkit::Sign {
                icon: chevron,
                tone: Tone::Faint,
                ..vde_toolkit::Sign::of(chevron)
            }),
        })
    } else {
        Element::Drawn(Drawn {
            wide: Some(18.0),
            tall: 1.0,
            draw: Rc::new(|_, _| {}),
        })
    };

    let lead = if indent > 0.0 {
        Element::beside(vec![
            Element::Drawn(Drawn {
                wide: Some(indent),
                tall: 1.0,
                draw: Rc::new(|_, _| {}),
            }),
            chevron_or_blank,
        ])
    } else {
        chevron_or_blank
    };
    let mut row_items = vec![tick_box, lead];

    let file_icon = match icons.by_kind.iter().find(|(kind, _)| *kind == node.kind) {
        Some((_, picture)) => Element::Picture(picture.clone(), 16.0),
        None => Element::Sign(vde_toolkit::Sign {
            icon: fallback_icon(node.kind),
            tone: if node.is_folder {
                Tone::Accent
            } else {
                Tone::Faint
            },
            ..vde_toolkit::Sign::of(fallback_icon(node.kind))
        }),
    };

    row_items.push(file_icon);
    row_items.push(Element::Text(Text {
        text: node.name.clone(),
        size: Size::Plain,
        tone: Tone::Plain,
        is_bold: false,
    }));

    if let Some(parent) = &visible.parent_label {
        row_items.push(Element::Text(Text {
            text: parent.clone(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }));
    }

    if node.is_program {
        row_items.push(Element::from(Quick::Chip(vde_toolkit::Chip {
            icon: None,
            text: words::program_chip().to_owned(),
            after: None,
            is_flat: true,
            tone: Tone::Warning,
            means: None,
        })));
    }

    row_items.push(Element::Spread);
    row_items.push(Element::Text(Text {
        text: sized(node.size),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    }));

    Element::around(8.0, 4.0, Element::row(row_items))
}

pub(super) fn inside_foot(app: &ArchiveApp) -> Element<Message> {
    let (chosen_count, chosen_bytes) = app.tree.chosen_summary();

    let status = if chosen_count > 0 {
        words::chosen_summary(chosen_count, sized(chosen_bytes))
    } else {
        words::drag_hint().to_owned()
    };
    let folder_name = name_of(&app.target_folder);
    let to_button = Element::Button(Button {
        text: folder_name,
        icon: Some(Icon::Folder),
        is_main: false,
        means: Some(Message::ChooseTargetFolder),
    });

    let mut items = vec![
        Element::Text(Text {
            text: status,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
        Element::Spread,
        Element::Text(Text {
            text: words::to().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
        to_button,
    ];

    if chosen_count > 0 {
        items.push(Element::button(words::unpack_all(), Message::UnpackAll));
        items.push(Element::Button(Button {
            text: words::unpack_chosen(chosen_count),
            icon: Some(Icon::Upload),
            is_main: true,
            means: Some(Message::UnpackChosen),
        }));
    } else {
        items.push(Element::Button(Button {
            text: words::unpack().to_owned(),
            icon: Some(Icon::Upload),
            is_main: true,
            means: (!app.scanning).then_some(Message::UnpackAll),
        }));
    }

    Element::around(12.0, 10.0, Element::row(items))
}

pub(super) fn row_context_menu(
    node: &Node,
    can_edit: bool,
    target_folder: &std::path::Path,
) -> Vec<Vec<vde_toolkit::widgets::Entry<Message>>> {
    let entry = |icon, text: &str, means| vde_toolkit::widgets::Entry {
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
        means,
    };
    let path = node.path.clone();

    let mut first = vec![entry(
        Icon::Open,
        words::menu_open(),
        if node.is_folder {
            Message::ToggleExpand(node.id)
        } else {
            Message::OpenEntry(path.clone())
        },
    )];

    if !node.is_folder {
        first.push(entry(
            Icon::Eye,
            words::menu_preview(),
            Message::ShowPreview(path.clone()),
        ));
    }

    let unpack_group = vec![
        entry(
            Icon::Upload,
            words::menu_unpack_here(),
            Message::UnpackSingleTo(path.clone(), target_folder.to_path_buf()),
        ),
        entry(
            Icon::Folder,
            words::menu_unpack_to(),
            Message::UnpackEntriesTo(vec![path.clone()]),
        ),
    ];
    let copy_group = vec![entry(
        Icon::Copy,
        words::menu_copy_path(),
        Message::CopyPath(path.clone()),
    )];

    let mut groups = vec![first, unpack_group, copy_group];

    if can_edit {
        groups.push(vec![
            entry(
                Icon::Pencil,
                words::menu_rename(),
                Message::StartRename(path.clone()),
            ),
            entry(
                Icon::Trash,
                words::menu_delete(),
                Message::DeleteEntries(vec![path]),
            ),
        ]);
    }

    groups
}

pub(super) fn fallback_icon(kind: FileKind) -> Icon {
    match kind {
        FileKind::Folder => Icon::Folder,
        FileKind::Photo => Icon::Image,
        FileKind::Film => Icon::Strip,
        FileKind::Music => Icon::Music,
        FileKind::Document => Icon::Page,
        FileKind::Code => Icon::Code,
        FileKind::Archive => Icon::FolderOpen,
        FileKind::Program => Icon::Terminal,
        FileKind::Other => Icon::File,
    }
}
