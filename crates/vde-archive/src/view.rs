use std::rc::Rc;

use vde_core::{Picture, Rgb};
use vde_packing::{Format, Level};
use vde_toolkit::{
    Afloat, Area, BarButton, Button, Carried, Choice, Drawn, Element, Frame, Ground, Head, Leads,
    Many, Mark, Password, Picks, Quick, Row, RowEnd, SecretTyping, Text, Tone, Typing, Wide,
    widgets::{Icon, Ink, Rect, Size, mixed, named},
};
use vde_words::{common, sized};
use vde_work::name_of;

use crate::{
    app::{
        ArchiveApp, DoneState, FaultKind, LockedState, Message, NewArchiveState, PreviewState,
        Stage, WorkingState, card_facts_line, format_left, inside_facts_line, kind_summary_line,
    },
    tree::{FileKind, Node, SortBy, Tick, VisibleRow, Warnings},
    words,
    worker::{self, PreviewContent},
};

pub const SEARCH_KEY: &str = "archive-search";
pub const PASSWORD_KEY: &str = "archive-password";
pub const NEW_NAME_KEY: &str = "archive-new-name";
pub const NEW_PASSWORD_KEY: &str = "archive-new-password";
pub const DIALOG_FIELD_KEY: &str = "archive-dialog-field";

const CARD_PAD: f32 = 16.0;
const TREE_ROW_TALL: f32 = 34.0;

pub fn page(app: &ArchiveApp) -> Element<Message> {
    let inner = match app.stage {
        Stage::Empty => empty_view(),
        Stage::Card => card_view(app),
        Stage::Inside => inside_view(app),
        Stage::NewArchive => new_archive_view(app),
        Stage::Working => working_view(app),
        Stage::Done => done_view(app),
        Stage::Tested => tested_view(app),
        Stage::Fault => fault_view(app),
    };

    Element::turning(app.stage_key(), app.turn_from, inner)
}

pub fn new_folder_dialog(name: &str) -> Element<Message> {
    let trimmed = name.trim();
    let valid = !trimmed.is_empty() && !trimmed.contains('/');
    let done = valid.then_some(Message::ConfirmNewFolder);

    Element::around(
        16.0,
        14.0,
        Element::column(vec![
            Element::Typing(Typing {
                key: DIALOG_FIELD_KEY.to_owned(),
                text: name.to_owned(),
                unless_typed: words::dialog_new_folder().to_owned(),
                icon: Some(Icon::Folder),
                takes_the_keys: true,
                is_wide: true,
                selects: None,
                typed: Rc::new(Message::NewFolderTyped),
                entered: done.clone(),
            }),
            Element::gap(6.0),
            Element::answers(vec![
                Element::button(common::cancel(), Message::CancelDialog),
                Element::Button(Button {
                    text: words::dialog_create().to_owned(),
                    icon: None,
                    is_main: true,
                    means: done,
                }),
            ]),
        ]),
    )
}

pub fn rename_dialog(name: &str) -> Element<Message> {
    let trimmed = name.trim();
    let valid = !trimmed.is_empty() && !trimmed.contains('/');
    let done = valid.then_some(Message::ConfirmRename);

    Element::around(
        16.0,
        14.0,
        Element::column(vec![
            Element::Typing(Typing {
                key: DIALOG_FIELD_KEY.to_owned(),
                text: name.to_owned(),
                unless_typed: common::name().to_owned(),
                icon: Some(Icon::Pencil),
                takes_the_keys: true,
                is_wide: true,
                selects: Some(name.len()),
                typed: Rc::new(Message::RenameTyped),
                entered: done.clone(),
            }),
            Element::gap(6.0),
            Element::answers(vec![
                Element::button(common::cancel(), Message::CancelDialog),
                Element::Button(Button {
                    text: common::rename().to_owned(),
                    icon: None,
                    is_main: true,
                    means: done,
                }),
            ]),
        ]),
    )
}

pub fn close_while_working_dialog() -> Element<Message> {
    Element::around(
        16.0,
        14.0,
        Element::column(vec![
            Element::prose(words::dialog_close_about(), Tone::Faint),
            Element::gap(8.0),
            Element::answers(vec![
                Element::button(common::not_now(), Message::CancelDialog),
                Element::button(words::dialog_stop_and_close(), Message::StopAndClose),
                Element::main_button(words::dialog_keep_going(), Message::KeepGoingBehind),
            ]),
        ]),
    )
}

fn empty_view() -> Element<Message> {
    let content = Element::column(vec![
        Element::middle(Element::Sign(vde_toolkit::Sign {
            icon: Icon::Fetch,
            tone: Tone::Faint,
            ..vde_toolkit::Sign::of(Icon::Fetch)
        })),
        Element::Centred(Text {
            text: words::nothing_open_title().to_owned(),
            size: Size::Plain,
            tone: Tone::Plain,
            is_bold: true,
        }),
        Element::Centred(Text {
            text: words::nothing_open_about().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
        Element::gap(4.0),
        Element::middle(Element::Button(Button {
            text: words::open_archive().to_owned(),
            icon: Some(Icon::FolderOpen),
            is_main: false,
            means: Some(Message::OpenArchiveChooser),
        })),
    ]);
    let zone = Element::card(Element::around(16.0, 52.0, content))
        .takes(Message::DropOnEmpty)
        .called(words::nothing_open_title());

    Element::around(CARD_PAD, CARD_PAD, zone)
}

fn card_view(app: &ArchiveApp) -> Element<Message> {
    let warnings = app.tree.warnings(app.archive_bytes);
    let mut parts = vec![archive_header(app, &card_facts_line(app), 48.0)];

    if let Some(locked) = &app.locked {
        parts.push(locked_card(locked));
    } else if !warnings.is_empty() {
        parts.push(warnings_card(app, &warnings));
    } else {
        parts.push(contents_card(app));
    }

    parts.push(where_card(app));

    let locked_empty = app
        .locked
        .as_ref()
        .is_some_and(|locked| locked.secret.is_empty());
    let look_means = (!locked_empty).then_some(Message::LookInside);
    let unpack_means = (!locked_empty && !app.scanning).then_some(Message::UnpackAll);

    parts.push(Element::answers(vec![
        Element::Button(Button {
            text: words::look_inside().to_owned(),
            icon: None,
            is_main: false,
            means: look_means,
        }),
        Element::Button(Button {
            text: words::unpack().to_owned(),
            icon: Some(Icon::Upload),
            is_main: true,
            means: unpack_means,
        }),
    ]));

    Element::scrolled(
        "archive-card",
        Element::around(CARD_PAD, CARD_PAD, Element::column(parts)),
    )
}

fn archive_header(app: &ArchiveApp, facts: &str, side: f32) -> Element<Message> {
    let icon = archive_badge(app, side);
    let name = Element::Text(Text {
        text: app.archive_stem(),
        size: Size::Plain,
        tone: Tone::Plain,
        is_bold: true,
    });
    let details = Element::Text(Text {
        text: facts.to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });

    Element::row(vec![icon, Element::close(vec![name, details])])
}

fn archive_badge(app: &ArchiveApp, side: f32) -> Element<Message> {
    let picture = if side >= 40.0 {
        app.icons.archive_large.as_ref()
    } else {
        app.icons.archive_small.as_ref()
    };

    if let Some(picture) = picture {
        return Element::Picture(picture.clone(), side);
    }

    let kind = app.kind;
    let is_locked = app.locked.is_some();

    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, sketch| {
            let corner = sketch.of(if side >= 40.0 { 6.0 } else { 5.0 });
            let body = if matches!(kind, Some(vde_packing::Kind::SevenZip)) || is_locked {
                Rgb::new(72, 134, 210)
            } else if matches!(kind, None | Some(vde_packing::Kind::Zip)) {
                Rgb::new(238, 202, 74)
            } else {
                Rgb::new(224, 158, 66)
            };
            let track = Rgb::new(255, 255, 255);

            sketch.fill(rect, body, corner);

            let zip_w = sketch.of((side * 0.11).max(3.0));
            let zip_x = rect.x + (rect.width - zip_w) * 0.5;
            let zip_h = rect.height * 0.48;

            sketch.faded(Rect::new(zip_x, rect.y, zip_w, zip_h), track, 0.78, 1.0);

            let pull_w = sketch.of((side * 0.17).max(4.0));
            let pull_h = sketch.of((side * 0.17).max(4.0));
            let pull_x = rect.x + (rect.width - pull_w) * 0.5;
            let pull_y = rect.y + zip_h - pull_h * 0.25;

            sketch.faded(
                Rect::new(pull_x, pull_y, pull_w, pull_h),
                track,
                0.92,
                sketch.of(2.0),
            );
        }),
    })
}

fn folder_mark(app: &ArchiveApp, large: bool) -> Mark {
    let picture = if large {
        app.icons.folder_large.as_ref()
    } else {
        app.icons.folder_small.as_ref()
    };

    match picture {
        Some(picture) => Mark::Picture(picture.clone(), if large { 22.0 } else { 16.0 }),
        None => Mark::Icon(Icon::Folder),
    }
}

fn contents_card(app: &ArchiveApp) -> Element<Message> {
    let summary = &app.tree.summary;
    let headline = if app.scanning && summary.file_count == 0 {
        words::facts_reading(0)
    } else if summary.file_count == 0 {
        words::empty_archive().to_owned()
    } else if let Some(folder) = &summary.single_top_folder {
        words::one_folder(folder)
    } else if let Some(file) = &summary.single_top_file {
        words::one_file(file)
    } else {
        words::many_files_one_folder(summary.file_count)
    };
    let kinds = kind_summary_line(&app.tree);

    let mut rows = vec![Element::from(Quick::Row(Row {
        lead: Some(folder_mark(app, true)),
        name: headline,
        about: kinds,
        about_tone: Tone::Faint,
        end: RowEnd::Nothing,
        is_chosen: false,
        means: None,
        menu: None,
    }))];

    if !app.thumbs.is_empty() {
        let extra = summary.photos.saturating_sub(app.thumbs.len() as u64);

        rows.push(Element::around(
            4.0,
            2.0,
            thumbnails_strip(&app.thumbs, extra),
        ));
    }

    Element::card(Element::close(rows))
}

fn thumbnails_strip(thumbs: &[(std::path::PathBuf, Picture)], extra: u64) -> Element<Message> {
    let pictures: Vec<Picture> = thumbs.iter().take(4).map(|(_, pic)| pic.clone()).collect();
    let slots = pictures.len() + usize::from(extra > 0);
    let extra_label = (extra > 0).then(|| format!("+{extra}"));

    Element::Drawn(Drawn {
        wide: None,
        tall: 52.0,
        draw: Rc::new(move |rect, sketch| {
            let gap = sketch.of(6.0);
            let corner = sketch.of(7.0);
            let past = sketch.of(5.0);
            let behind = mixed(sketch.wear.ground, sketch.wear.raised, 0.6);
            let count = slots.max(1) as f32;

            let each_w = ((rect.width - gap * (count - 1.0)) / count).max(16.0);

            for (index, picture) in pictures.iter().enumerate() {
                let x = rect.x + index as f32 * (each_w + gap);
                let tile = Rect::new(x, rect.y, each_w, rect.height);
                let (pw, ph) = (
                    picture.size.width.max(1) as f32,
                    picture.size.height.max(1) as f32,
                );

                let scale = (tile.width / pw).max(tile.height / ph);
                let cover = tile.centered((pw * scale).ceil(), (ph * scale).ceil());
                let outer = sketch.clip_within(tile);

                sketch.picture(cover, picture);
                sketch.clip_to(outer);
                sketch.border(tile.inset(-past), behind, corner + past, past);
            }

            if let Some(label) = &extra_label {
                let x = rect.x + pictures.len() as f32 * (each_w + gap);
                let tile = Rect::new(x, rect.y, each_w, rect.height);
                let lifted = sketch.wear.lifted;
                let faint = sketch.wear.faint;

                sketch.fill(tile, lifted, corner);
                sketch.middle(
                    tile,
                    label,
                    Ink {
                        size: Size::Plain,
                        colour: faint,
                        behind: lifted,
                        is_bold: false,
                    },
                );
            }
        }),
    })
}

fn warnings_card(app: &ArchiveApp, warnings: &Warnings) -> Element<Message> {
    let mut rows = Vec::new();

    if let Some(loose) = warnings.loose_count {
        rows.push(warning_row(
            Icon::Grid,
            words::warn_loose_title(loose),
            words::warn_loose_about().to_owned(),
        ));
    }

    if let Some(times) = warnings.growth_times {
        rows.push(warning_row(
            Icon::Fill,
            words::warn_grows_title(times),
            words::warn_grows_about(
                sized(app.free_bytes),
                sized(app.archive_bytes),
                sized(app.tree.summary.unpacked_bytes),
            ),
        ));
    }

    if !warnings.programs.is_empty() {
        let shown: Vec<&str> = warnings
            .programs
            .iter()
            .take(2)
            .map(String::as_str)
            .collect();
        let names = shown.join(", ");

        rows.push(warning_row(
            Icon::Terminal,
            words::warn_programs_title(warnings.programs.len() as u64),
            words::warn_programs_about(names),
        ));
    }

    Element::Snug(rows)
}

fn warning_row(icon: Icon, title: String, about: String) -> Element<Message> {
    Element::around(
        0.0,
        8.0,
        Element::row(vec![
            Element::Sign(vde_toolkit::Sign {
                icon,
                tone: Tone::Warning,
                ..vde_toolkit::Sign::of(icon)
            }),
            Element::close(vec![
                Element::Text(Text {
                    text: title,
                    size: Size::Plain,
                    tone: Tone::Plain,
                    is_bold: true,
                }),
                Element::Prose(Text {
                    text: about,
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
            ]),
        ]),
    )
}

fn locked_card(locked: &LockedState) -> Element<Message> {
    let subtitle = if locked.names_hidden {
        words::locked_names_hidden()
    } else {
        words::locked_files_only()
    };
    let enter_action = (!locked.secret.is_empty()).then_some(Message::UnpackAll);

    let mut parts = vec![
        Element::from(Quick::Row(Row {
            lead: Some(Mark::Icon(Icon::Lock)),
            name: words::locked_title().to_owned(),
            about: subtitle.to_owned(),
            about_tone: Tone::Faint,
            end: RowEnd::Nothing,
            is_chosen: false,
            means: None,
            menu: None,
        })),
        Element::around(
            4.0,
            2.0,
            Element::from(Quick::Password(Password {
                typing: SecretTyping {
                    key: PASSWORD_KEY.to_owned(),
                    text: locked.secret.clone(),
                    unless_typed: words::password_placeholder().to_owned(),
                    icon: None,
                    takes_the_keys: true,
                    is_wide: true,
                    is_hidden: !locked.show_password,
                    typed: Rc::new(Message::PasswordTyped),
                    entered: enter_action,
                },
                is_wrong: locked.is_wrong,
                show: Message::TogglePasswordVisible,
            })),
        ),
    ];

    if locked.is_wrong {
        parts.push(Element::around(
            4.0,
            2.0,
            Element::Text(Text {
                text: words::password_wrong().to_owned(),
                size: Size::Small,
                tone: Tone::Danger,
                is_bold: false,
            }),
        ));
    }

    Element::card(Element::close(parts))
}

fn where_card(app: &ArchiveApp) -> Element<Message> {
    let folder_name = name_of(&app.target_folder);
    let free = sized(app.free_bytes);

    let where_line = if app.tree.summary.single_top_file.is_some() {
        words::into_folder(folder_name, free)
    } else {
        words::new_folder_in(folder_name, free)
    };

    let dest_row = Element::from(Quick::Row(Row {
        lead: Some(folder_mark(app, true)),
        name: app.target_display_name(),
        about: where_line,
        about_tone: Tone::Faint,
        end: RowEnd::Press(words::change().to_owned(), Message::ChooseTargetFolder),
        is_chosen: false,
        means: None,
        menu: None,
    }));
    let bin_row = Element::from(Quick::Row(Row {
        lead: None,
        name: words::move_afterwards().to_owned(),
        about: String::new(),
        about_tone: Tone::Faint,
        end: RowEnd::Switch(app.prefs.move_to_bin, Message::ToggleMoveToBin),
        is_chosen: false,
        means: Some(Message::ToggleMoveToBin),
        menu: None,
    }));

    Element::Snug(vec![dest_row, bin_row])
}

fn inside_view(app: &ArchiveApp) -> Element<Message> {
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

fn inside_head(app: &ArchiveApp) -> Element<Message> {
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

fn inside_body(app: &ArchiveApp) -> Element<Message> {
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
        let rows: Rc<Vec<VisibleRow>> = Rc::new(app.tree.visible.clone());
        let nodes: Rc<Vec<Node>> = Rc::new(app.tree.nodes.clone());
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

    Element::stacked(vec![
        heads,
        Element::turning(format!("search-{}", app.search), (0.0, 0.0), list_body),
    ])
}

fn tree_row(visible: &VisibleRow, node: &Node, icons: &worker::Icons) -> Element<Message> {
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

fn inside_foot(app: &ArchiveApp) -> Element<Message> {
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

fn preview_overlay(preview: &PreviewState) -> Afloat<Message> {
    let body = if preview.loading {
        Element::around(
            24.0,
            24.0,
            Element::Waiting(1, words::preview_loading().to_owned()),
        )
    } else {
        match &preview.content {
            PreviewContent::Image(picture) => {
                Element::middle(Element::Picture(picture.clone(), 280.0))
            }

            PreviewContent::Text(text) => Element::no_taller_than(
                280.0,
                "archive-preview-text",
                Element::around(
                    10.0,
                    8.0,
                    Element::Prose(Text {
                        text: text.clone(),
                        size: Size::Code,
                        tone: Tone::Plain,
                        is_bold: false,
                    }),
                ),
            ),
            PreviewContent::Unavailable => Element::around(
                20.0,
                20.0,
                Element::toned(words::preview_unavailable(), Tone::Faint),
            ),
        }
    };
    let card = Element::Floating(
        460.0,
        Box::new(Element::column(vec![
            Element::heading(&preview.name),
            body,
            Element::answers(vec![
                Element::button(common::close(), Message::ClosePreview),
                Element::main_button(
                    words::preview_open(),
                    Message::OpenEntry(preview.path.clone()),
                ),
            ]),
        ])),
    );

    Afloat {
        place: Rc::new(|bounds, (width, height), _| {
            (
                bounds.x + (bounds.width - width).max(0.0) * 0.5,
                bounds.y + (bounds.height - height).max(0.0) * 0.5,
            )
        }),
        inner: card,
    }
}

fn new_archive_view(app: &ArchiveApp) -> Element<Message> {
    let Some(state) = &app.new_archive else {
        return empty_view();
    };

    new_archive_form(app, state)
}

fn new_archive_form(app: &ArchiveApp, state: &NewArchiveState) -> Element<Message> {
    let first_name = state
        .sources
        .first()
        .map_or_else(String::new, |path| name_of(path));
    let subtitle = if state.sources.len() <= 1 {
        words::new_sources_one(state.probe.files, first_name, sized(state.probe.bytes))
    } else {
        words::new_sources_many(
            state.probe.files,
            first_name,
            (state.sources.len() - 1) as u64,
            sized(state.probe.bytes),
        )
    };
    let header = Element::row(vec![
        archive_badge(app, 48.0),
        Element::close(vec![
            Element::heading(words::new_archive()),
            Element::Text(Text {
                text: subtitle,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ]);

    let valid_name = !state.name.trim().is_empty() && !state.name.contains('/');
    let pack_means = valid_name.then_some(Message::ConfirmPack);

    let name_field = Element::row(vec![
        Element::Typing(Typing {
            key: NEW_NAME_KEY.to_owned(),
            text: state.name.clone(),
            unless_typed: common::name().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::NewNameTyped),
            entered: pack_means.clone(),
        }),
        Element::Text(Text {
            text: state.format.ending().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ]);

    let formats = [
        ("ZIP", Format::Zip),
        ("7z", Format::SevenZip),
        ("tar.gz", Format::TarGzip),
        ("tar.xz", Format::TarXz),
    ];
    let kind_bar = Element::Segmented(
        formats
            .into_iter()
            .map(|(text, format)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means: Message::NewFormat(format),
            })
            .collect(),
        formats
            .iter()
            .position(|(_, format)| *format == state.format),
    );
    let kind_about = match state.format {
        Format::Zip => words::kind_zip_about(),
        Format::SevenZip => words::kind_seven_about(),
        Format::TarGzip => words::kind_tar_gz_about(),
        Format::TarXz => words::kind_tar_xz_about(),
    };

    let levels = [
        (words::squeeze_fast(), Level::Fast),
        (words::squeeze_normal(), Level::Normal),
        (words::squeeze_small(), Level::Small),
    ];
    let squeeze_bar = Element::Segmented(
        levels
            .into_iter()
            .map(|(text, level)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means: Message::NewLevel(level),
            })
            .collect(),
        levels.iter().position(|(_, level)| *level == state.level),
    );

    let save_in_button = Element::Button(Button {
        text: name_of(&state.save_in),
        icon: Some(Icon::Folder),
        is_main: false,
        means: Some(Message::NewChooseFolder),
    });

    let mut form = vec![
        header,
        Element::gap(2.0),
        form_row(common::name(), name_field),
        Element::close(vec![
            form_row(words::kind_label(), kind_bar),
            form_hint(kind_about),
        ]),
        if state.probe.mostly_media {
            Element::close(vec![
                form_row(words::squeeze_label(), squeeze_bar),
                form_hint(words::squeeze_media_hint()),
            ])
        } else {
            form_row(words::squeeze_label(), squeeze_bar)
        },
        form_row(words::save_in(), save_in_button),
    ];

    if state.format.supports_password() {
        let pass = Element::from(Quick::Password(Password {
            typing: SecretTyping {
                key: NEW_PASSWORD_KEY.to_owned(),
                text: state.password.clone(),
                unless_typed: common::none().to_owned(),
                icon: None,
                takes_the_keys: false,
                is_wide: true,
                is_hidden: !state.show_password,
                typed: Rc::new(Message::NewPasswordTyped),
                entered: pack_means.clone(),
            },
            is_wrong: false,
            show: Message::NewTogglePassword,
        }));

        form.push(form_row(words::password_label(), pass));
    }

    form.push(Element::answers(vec![
        Element::button(common::cancel(), Message::CancelNewArchive),
        Element::Button(Button {
            text: words::pack().to_owned(),
            icon: None,
            is_main: true,
            means: pack_means,
        }),
    ]));

    Element::scrolled(
        "archive-new",
        Element::around(CARD_PAD, CARD_PAD, Element::column(form)),
    )
}

fn form_row(label: &str, control: Element<Message>) -> Element<Message> {
    Element::row(vec![
        Element::from(Area {
            key: format!("label-{label}"),
            ground: Ground::Clear,
            wide: Wide::Fixed(82.0),
            least: 28.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner: Element::Text(Text {
                text: label.to_owned(),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        }),
        control,
    ])
}

fn form_hint(text: &str) -> Element<Message> {
    Element::row(vec![
        Element::Drawn(Drawn {
            wide: Some(82.0),
            tall: 1.0,
            draw: Rc::new(|_, _| {}),
        }),
        Element::Prose(Text {
            text: text.to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ])
}

fn working_view(app: &ArchiveApp) -> Element<Message> {
    let Some(working) = &app.working else {
        return empty_view();
    };

    working_card(app, working)
}

fn working_card(app: &ArchiveApp, working: &WorkingState) -> Element<Message> {
    let (subtitle, share, current) = match &working.progress {
        Some(progress) if progress.whole > 0 => {
            let done = sized(progress.done.min(progress.whole));
            let whole = sized(progress.whole);

            let sub = match format_left(progress) {
                Some(left) => words::progress_of_left(done, left, whole),
                None => words::progress_of(done, whole),
            };
            let share = (progress.done as f64 / progress.whole as f64).clamp(0.0, 1.0) as f32;

            (sub, share, progress.current.clone())
        }

        Some(progress) => (String::new(), 0.0, progress.current.clone()),
        None => (String::new(), 0.0, String::new()),
    };
    let head = Element::row(vec![
        archive_badge(app, 48.0),
        Element::close(vec![
            Element::heading(&working.title),
            Element::Text(Text {
                text: subtitle,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ]);

    let progress_card = Element::card(Element::column(vec![
        Element::Progress(share),
        Element::Text(Text {
            text: current,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ]));

    Element::around(
        CARD_PAD,
        CARD_PAD,
        Element::column(vec![
            head,
            progress_card,
            Element::answers(vec![Element::button(common::stop(), Message::StopWork)]),
        ]),
    )
}

fn done_view(app: &ArchiveApp) -> Element<Message> {
    let Some(done) = &app.done else {
        return empty_view();
    };

    done_card(app, done)
}

fn done_card(app: &ArchiveApp, done: &DoneState) -> Element<Message> {
    let result_name = name_of(&done.result_path);
    let folder_name = name_of(&done.into);
    let title = if done.is_unpack {
        if done.binned_archive.is_some() {
            words::unpacked_undo()
        } else {
            words::unpacked_title()
        }
    } else {
        words::packed_title()
    };

    let subtitle = if done.is_unpack {
        words::unpacked_summary(done.files, folder_name, result_name.clone())
    } else {
        words::packed_summary(folder_name, result_name.clone(), sized(done.size))
    };

    let mut head_row = vec![
        Element::Sign(vde_toolkit::Sign {
            icon: Icon::Check,
            tone: Tone::Success,
            ..vde_toolkit::Sign::of(Icon::Check)
        }),
        Element::close(vec![
            Element::heading(title),
            Element::Text(Text {
                text: subtitle,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ];

    if done.binned_archive.is_some() {
        head_row.push(Element::Spread);
        head_row.push(Element::link(common::undo(), Message::UndoLast));
    }

    let drag_path = done.result_path.clone();
    let drag_icon = app.icons.folder_large.clone();

    let result_row = Element::card(Element::Many(Many {
        count: 1,
        wide: None,
        tall: 54.0,
        is_a_table: false,
        made: Rc::new({
            let mark = folder_mark(app, true);
            let name = result_name.clone();

            move |_| {
                Element::from(Quick::Row(Row {
                    lead: Some(mark.clone()),
                    name: name.clone(),
                    about: words::drag_where_you_want().to_owned(),
                    about_tone: Tone::Faint,
                    end: RowEnd::Nothing,
                    is_chosen: false,
                    means: None,
                    menu: None,
                }))
            }
        }),
        picks: Some(Picks {
            chosen: Rc::default(),
            has_the_keys: false,
            said: Rc::new(|_| Message::CancelDialog),
            menu: None,
            gives: Some(Rc::new(move || Carried {
                paths: vec![drag_path.clone()],
                seen: drag_icon.clone(),
            })),
        }),
        naming: None,
        named: None,
    }));

    let mut buttons = Vec::new();

    if done.can_bin_archive {
        buttons.push(Element::Button(Button {
            text: words::move_archive_to_bin().to_owned(),
            icon: Some(Icon::Trash),
            is_main: false,
            means: Some(Message::MoveArchiveToBin),
        }));
    }

    buttons.push(Element::Button(Button {
        text: words::show_in_files().to_owned(),
        icon: Some(Icon::FolderOpen),
        is_main: true,
        means: Some(Message::ShowInFiles(done.result_path.clone())),
    }));

    Element::around(
        CARD_PAD,
        CARD_PAD,
        Element::column(vec![
            Element::row(head_row),
            result_row,
            Element::answers(buttons),
        ]),
    )
}

fn tested_view(app: &ArchiveApp) -> Element<Message> {
    let head = Element::row(vec![
        Element::Sign(vde_toolkit::Sign {
            icon: Icon::Shield,
            tone: Tone::Success,
            ..vde_toolkit::Sign::of(Icon::Shield)
        }),
        Element::close(vec![
            Element::heading(words::tested_title()),
            Element::Text(Text {
                text: words::tested_about(app.tested_files),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ]);

    Element::around(
        CARD_PAD,
        CARD_PAD,
        Element::column(vec![
            head,
            Element::answers(vec![Element::button(common::close(), Message::CloseWindow)]),
        ]),
    )
}

fn fault_view(app: &ArchiveApp) -> Element<Message> {
    let kind = app.kind.map_or("ZIP", worker::kind_name);
    let facts = words::facts_kind(kind, sized(app.archive_bytes));
    let (title, about, can_bin, can_change_folder) = match app.fault.as_ref() {
        Some(FaultKind::Damaged) => (
            words::damaged_title().to_owned(),
            words::damaged_about().to_owned(),
            true,
            false,
        ),
        Some(FaultKind::UnsafeNames) => (
            words::unsafe_title().to_owned(),
            words::unsafe_about().to_owned(),
            true,
            false,
        ),
        Some(FaultKind::NoRoom { needed, free }) => (
            words::no_room_title().to_owned(),
            words::no_room_about(sized(*free), sized(*needed)),
            false,
            true,
        ),
        Some(FaultKind::Rar) => (
            words::rar_title().to_owned(),
            words::rar_about().to_owned(),
            false,
            false,
        ),
        Some(FaultKind::NotAnArchive) => (
            words::not_archive_title().to_owned(),
            words::not_archive_about().to_owned(),
            false,
            false,
        ),
        Some(FaultKind::UnknownMethod) => (
            words::unknown_method_title().to_owned(),
            words::unknown_method_about().to_owned(),
            false,
            false,
        ),

        Some(FaultKind::Other(why)) => {
            (words::damaged_title().to_owned(), why.clone(), false, false)
        }

        None => (
            words::damaged_title().to_owned(),
            words::damaged_about().to_owned(),
            false,
            false,
        ),
    };

    let strip = Element::card(Element::row(vec![
        Element::Sign(vde_toolkit::Sign {
            icon: Icon::Trouble,
            tone: Tone::Danger,
            ..vde_toolkit::Sign::of(Icon::Trouble)
        }),
        Element::close(vec![
            Element::Text(Text {
                text: title,
                size: Size::Plain,
                tone: Tone::Danger,
                is_bold: true,
            }),
            Element::prose(about, Tone::Plain),
        ]),
    ]));

    let mut buttons = Vec::new();

    if can_change_folder {
        buttons.push(Element::button(
            words::change(),
            Message::ChooseTargetFolder,
        ));
    }

    if can_bin && app.path.is_some() {
        buttons.push(Element::Button(Button {
            text: words::move_to_bin().to_owned(),
            icon: Some(Icon::Trash),
            is_main: false,
            means: Some(Message::MoveArchiveToBin),
        }));
    }

    buttons.push(Element::button(common::close(), Message::CloseWindow));

    Element::around(
        CARD_PAD,
        CARD_PAD,
        Element::column(vec![
            archive_header(app, &facts, 48.0),
            strip,
            Element::answers(buttons),
        ]),
    )
}

fn row_context_menu(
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

fn fallback_icon(kind: FileKind) -> Icon {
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
