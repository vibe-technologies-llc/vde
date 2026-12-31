use std::rc::Rc;

use vde_toolkit::{
    Area, Dialog, Drawn, Element, Ground, Leaf, Tone, Way, Wide,
    widgets::{Entry, Icon},
};
use vde_words::{common, numbers, sized};

use crate::{
    app::{Message, PLACES_LEAF, SpaceApp, UNDO_LASTS},
    count::Node,
    parts::{
        View, action_button, bold, bold_toned, button, dangerous, faint, fill, fixed, icon, orbit,
        plain, rule, running_bar, scan_rail, sign_button, small, small_bold, snug, spacer, stacked,
        swatch, vertical_rule,
    },
    rings::{DisplayRow, DrawContext, RingGeometry},
    words,
};

const RIGHT_WIDE: f32 = 396.0;
const RIGHT_NARROW: f32 = 352.0;
const NARROW_BELOW: f32 = 840.0;
const MAX_RING_DIAMETER: f32 = 448.0;
const LIST_HEADER_HEIGHT: f32 = 36.0;
const ROW_HEIGHT: f32 = 36.0;
const ACTION_BAR_HEIGHT: f32 = 52.0;
const NAV_HEIGHT: f32 = 44.0;

pub fn window(app: &SpaceApp) -> View {
    if app.own.is_in_front() {
        return app.own.view(words::space(), |rows| {
            rows.sheet
                .group(words::appearance(), vec![rows.font(), rows.text_size()]);
        });
    }

    let current = app.current_node();
    let rows = app.rows();

    let mut top = vec![nav_strip(app, current), rule()];

    if app.is_counting() {
        top.push(scan_rail(true));
    }

    top.push(split_body(app, current, &rows));

    stacked(top)
}

pub fn places_leaf(app: &SpaceApp) -> Leaf<Message> {
    let mut items = Vec::new();
    let home = app.home_path().to_path_buf();
    let home_chosen = app.root == home;

    items.push(place_row(
        "place:home",
        Icon::House,
        words::home(),
        String::new(),
        home_chosen,
        Message::Scan(home),
    ));

    let mounted: Vec<_> = app
        .drives
        .iter()
        .filter_map(|drive| Some((drive, drive.at.as_ref()?)))
        .collect();

    if !mounted.is_empty() {
        items.push(Element::gap(4.0));
        items.push(rule());
        items.push(Element::gap(4.0));
        items.push(
            Area {
                around: (10.0, 2.0),
                ..Area::of(
                    "places-drives-head",
                    small_bold(words::drives(), Tone::Faint),
                )
            }
            .into(),
        );

        for (index, (drive, mount_path)) in mounted.iter().enumerate() {
            let sign = match drive.make {
                vde_status::Make::Stick => Icon::Usb,
                vde_status::Make::BuiltIn | vde_status::Make::Disc => Icon::Drive,
            };
            let is_chosen = app.root == **mount_path;
            let about = if drive.size > 0 {
                sized(drive.size)
            } else {
                String::new()
            };

            items.push(place_row(
                &format!("place:drive:{index}"),
                sign,
                &drive.called(),
                about,
                is_chosen,
                Message::Scan((*mount_path).clone()),
            ));
        }
    }

    items.push(Element::gap(4.0));
    items.push(rule());
    items.push(Element::gap(4.0));
    items.push(place_row(
        "place:choose",
        Icon::FolderOpen,
        words::choose_folder(),
        String::new(),
        false,
        Message::ChooseFolder,
    ));

    Leaf {
        view: Area {
            around: (6.0, 6.0),
            ..Area::of("places-leaf", Element::Several(Way::Close, items))
        }
        .into(),
        wide: 268.0,
        tallest: 380.0,
    }
}

pub fn unreadable_dialog(app: &SpaceApp) -> Dialog<Message> {
    let paths: Vec<View> = app
        .snapshot
        .unreadable
        .names
        .iter()
        .enumerate()
        .map(|(index, path)| {
            Area {
                around: (10.0, 4.0),
                least: 28.0,
                ..Area::of(
                    format!("unreadable:{index}"),
                    Element::row(vec![
                        icon(Icon::Folder, 14.0, Tone::Faint),
                        fill(
                            format!("unreadable:path:{index}"),
                            plain(path.display().to_string()),
                        ),
                    ]),
                )
            }
            .into()
        })
        .collect();

    let body = Element::column(vec![
        faint(words::unreadable_folders(
            app.snapshot.unreadable.count as u64,
        )),
        Element::scrolled("unreadable-list", Element::Several(Way::Close, paths)),
        Element::answers(vec![button(
            common::close(),
            None,
            Some(Message::ToggleUnreadable(false)),
        )]),
    ]);

    Dialog {
        title: words::unreadable_title().to_owned(),
        icon: Icon::Warning,
        view: body,
        wide: 440.0,
        tall: 320.0,
        closed: Message::ToggleUnreadable(false),
    }
}

fn place_row(
    key: &str,
    sign: Icon,
    name: &str,
    about: String,
    is_chosen: bool,
    means: Message,
) -> View {
    let tone = if is_chosen { Tone::Accent } else { Tone::Plain };
    let mut parts = vec![
        icon(
            sign,
            15.0,
            if is_chosen { Tone::Accent } else { Tone::Faint },
        ),
        fill(
            format!("{key}:name"),
            if is_chosen {
                bold_toned(name, tone)
            } else {
                plain(name)
            },
        ),
    ];

    if !about.is_empty() {
        parts.push(snug(format!("{key}:about"), faint(about)));
    }

    Area {
        around: (10.0, 0.0),
        least: 32.0,
        is_chosen,
        means: Some(means),
        told: Some(name.to_owned()),
        ..Area::of(key, Element::row(parts))
    }
    .into()
}

fn nav_strip(app: &SpaceApp, current: &Node) -> View {
    let back_means = (!app.history.is_empty()).then_some(Message::Back);
    let up_means = app.can_go_up().then_some(Message::Up);

    let picker = Element::Raises(
        PLACES_LEAF,
        Box::new(
            Area {
                ground: Ground::Button,
                wide: Wide::Snug,
                around: (9.0, 2.0),
                least: 28.0,
                means: Some(Message::Nothing),
                told: Some(words::places().to_owned()),
                ..Area::of(
                    "place-picker",
                    Element::row(vec![
                        icon(app.root_icon(), 14.0, Tone::Faint),
                        snug("picker-text", plain(app.picker_label())),
                        icon(Icon::Down, 11.0, Tone::Faint),
                    ]),
                )
            }
            .into(),
        ),
    );

    let crumbs = breadcrumbs(app);
    let trailing = nav_trailing(app, current);

    let mut left_group = vec![
        sign_button(Icon::Back, words::back(), back_means),
        sign_button(Icon::Above, words::up(), up_means),
        picker,
    ];

    left_group.extend(crumbs);

    let mut row = vec![fill("nav-left", Element::row(left_group))];

    row.push(snug("nav-right", trailing));

    Area {
        ground: Ground::Bar,
        around: (14.0, 4.0),
        least: NAV_HEIGHT,
        ..Area::of("nav-strip", Element::row(row))
    }
    .into()
}

fn breadcrumbs(app: &SpaceApp) -> Vec<View> {
    let segments = app.breadcrumb_segments();
    let last = segments.len().saturating_sub(1);
    let mut parts = Vec::with_capacity(segments.len() * 2);

    for (index, (label, depth)) in segments.into_iter().enumerate() {
        if index > 0 {
            parts.push(icon(Icon::Right, 11.0, Tone::Faint));
        }

        let is_current = index == last;
        let text = if is_current {
            bold(&label)
        } else {
            small(&label, Tone::Faint)
        };
        let ground = if is_current {
            Ground::Well
        } else {
            Ground::Clear
        };
        let means = (!is_current).then_some(Message::GoToDepth(depth));

        parts.push(
            Area {
                ground,
                wide: Wide::Snug,
                around: (8.0, 2.0),
                least: 26.0,
                means,
                told: Some(label),
                ..Area::of(format!("crumb:{index}"), text)
            }
            .into(),
        );
    }

    parts
}

fn nav_trailing(app: &SpaceApp, current: &Node) -> View {
    let total = sized(current.bytes);

    if app.is_counting() {
        let summary = words::counting_summary(current.items, &total);

        Element::row(vec![
            snug("nav-summary", faint(summary)),
            button(common::stop(), Some(Icon::Maximize), Some(Message::Stop)),
        ])
    } else {
        let summary = if app.snapshot.is_stopped {
            words::stopped_summary(current.items, &total)
        } else {
            words::finished_summary(current.items, &total)
        };

        Element::row(vec![
            snug("nav-summary", faint(summary)),
            sign_button(Icon::Restart, words::rescan(), Some(Message::Rescan)),
        ])
    }
}

fn split_body(app: &SpaceApp, current: &Node, rows: &[DisplayRow]) -> View {
    let right_width = right_pane_width(app);

    Element::Several(
        Way::Joined,
        vec![
            left_pane(app, current, rows),
            vertical_rule(),
            right_pane(app, rows, right_width),
        ],
    )
}

fn right_pane_width(app: &SpaceApp) -> f32 {
    let base = if app.width > 0.0 && app.width < NARROW_BELOW {
        RIGHT_NARROW
    } else {
        RIGHT_WIDE
    };
    let grown = (base * (1.0 + (app.text_share - 1.0).max(0.0) * 0.35)).round();

    if app.width > 0.0 {
        grown.min((app.width * 0.48).max(280.0))
    } else {
        grown
    }
}

fn left_pane(app: &SpaceApp, current: &Node, rows: &[DisplayRow]) -> View {
    const BELOW_THE_RINGS: f32 = 138.0;
    const UNDO_STRIP: f32 = 56.0;

    if current.is_empty_folder() {
        let mut empty_parts = vec![Element::Hollow(
            Icon::Folder,
            words::empty_title().to_owned(),
            words::empty_about().to_owned(),
        )];

        if app.can_go_up() {
            empty_parts.push(Element::row(vec![
                Element::Spread,
                button(words::up(), Some(Icon::Above), Some(Message::Up)),
                Element::Spread,
            ]));
        }

        return Area {
            around: (16.0, 16.0),
            ..Area::of("left-empty", Element::column(empty_parts))
        }
        .into();
    }

    let node = current.clone();
    let rows_cloned = rows.to_vec();
    let is_counting = app.is_counting();
    let folder_name = app.current_folder_name();
    let subtitle = app.center_subtitle(current);
    let can_go_up = app.can_go_up();
    let selected = app.selected;
    let hovered = app.effective_hovered();
    let ring_cache = Rc::clone(&app.ring_cache);
    let spoken = app.ring_spoken(current, rows);

    let below = if app.undo.is_some() {
        BELOW_THE_RINGS + UNDO_STRIP
    } else {
        BELOW_THE_RINGS
    };
    let ring_tall = (app.height - below).clamp(240.0, MAX_RING_DIAMETER + 12.0);
    let ring = Element::Stroked(
        Rc::new(Message::RingStroke),
        Box::new(Element::Drawn(Drawn {
            wide: None,
            tall: ring_tall,
            draw: Rc::new(move |rect, on| {
                let max_diameter = on.of(MAX_RING_DIAMETER);
                let geometry =
                    RingGeometry::build(rect, &node, &rows_cloned, is_counting, max_diameter);
                let context = DrawContext {
                    folder_name: &folder_name,
                    total_bytes: node.bytes,
                    subtitle: &subtitle,
                    can_go_up,
                    selected,
                    hovered,
                };

                geometry.draw(&context, on);
                *ring_cache.borrow_mut() = Some((rect, geometry));
            }),
        })),
    )
    .spoken(spoken);

    let mut column = vec![fill("ring-canvas", ring), footer_caption(app, rows)];

    if let Some(strip) = undo_strip(app) {
        column.push(Element::gap(8.0));
        column.push(strip);
    }

    fill("left-pane", Element::around(16.0, 14.0, stacked(column)))
}

fn footer_caption(app: &SpaceApp, rows: &[DisplayRow]) -> View {
    if let Some(inspected) = app.inspected_caption(rows) {
        return Element::row(vec![
            Element::Spread,
            snug("caption-inspect", faint(inspected)),
            Element::Spread,
        ]);
    }

    if app.is_counting() {
        let path_text = app
            .snapshot
            .scanning_at
            .as_ref()
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| words::scanning_path(path.display()))
            .unwrap_or_else(|| words::counting().to_owned());

        return Element::row(vec![
            Element::Spread,
            orbit(13.0),
            snug("caption-scan", faint(path_text)),
            Element::Spread,
        ]);
    }

    if app.snapshot.unreadable.count > 0 {
        let note = words::unreadable_folders(app.snapshot.unreadable.count as u64);

        return Element::row(vec![
            Element::Spread,
            Area {
                wide: Wide::Snug,
                around: (8.0, 2.0),
                least: 24.0,
                means: Some(Message::ToggleUnreadable(true)),
                told: Some(words::unreadable_title().to_owned()),
                ..Area::of(
                    "unreadable-note",
                    Element::row(vec![
                        icon(Icon::Warning, 13.0, Tone::Faint),
                        snug("unreadable-text", faint(note)),
                    ]),
                )
            }
            .into(),
            Element::Spread,
        ]);
    }

    Element::row(vec![
        Element::Spread,
        snug("caption-hint", faint(words::hover_hint())),
        Element::Spread,
    ])
}

fn undo_strip(app: &SpaceApp) -> Option<View> {
    let undo = app.undo.as_ref()?;
    let label = words::put_in_bin_done(&undo.name);

    let row = Element::row(vec![
        icon(Icon::Trash, 14.0, Tone::Faint),
        fill("undo-label", plain(label)),
        button(common::undo(), Some(Icon::Undo), Some(Message::Undo)),
    ]);

    let mut all = vec![
        Area {
            around: (12.0, 4.0),
            least: 38.0,
            ..Area::of("undo-row", row)
        }
        .into(),
    ];

    if let Some(until) = undo.until {
        all.push(running_bar(until, UNDO_LASTS));
    }

    Some(
        Area {
            ground: Ground::Strip,
            ..Area::of("undo-strip", stacked(all))
        }
        .into(),
    )
}

fn right_pane(app: &SpaceApp, rows: &[DisplayRow], width: f32) -> View {
    let header = Area {
        around: (16.0, 0.0),
        least: LIST_HEADER_HEIGHT,
        ..Area::of(
            "list-header",
            Element::row(vec![
                fill(
                    "list-header-title",
                    small_bold(
                        words::largest_inside(app.current_folder_name()),
                        Tone::Faint,
                    ),
                ),
                snug(
                    "list-header-meta",
                    small_bold(words::size_and_share(), Tone::Faint),
                ),
            ]),
        )
    }
    .into();

    let list_rows: Vec<View> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| breakdown_row(app, index, row))
        .collect();

    let list = Element::scrolled(
        "breakdown-list",
        Element::around(8.0, 8.0, Element::Several(Way::Close, list_rows)),
    );

    let footer = action_bar(app, rows, width);

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(width),
        ..Area::of(
            "right-pane",
            stacked(vec![
                header,
                rule(),
                fill("list-wrap", list),
                rule(),
                footer,
            ]),
        )
    }
    .into()
}

fn breakdown_row(app: &SpaceApp, index: usize, row: &DisplayRow) -> View {
    let is_chosen = app.selected == Some(index);
    let is_folded = row.name.is_none();

    let name_tone = if is_chosen {
        Tone::Accent
    } else if is_folded || row.is_scanning {
        Tone::Faint
    } else {
        Tone::Plain
    };
    let icon_tone = if is_chosen { Tone::Accent } else { Tone::Faint };

    let leading_icon = if row.is_scanning {
        orbit(15.0)
    } else if row.is_folder {
        icon(Icon::Folder, 15.0, icon_tone)
    } else {
        icon(Icon::File, 15.0, icon_tone)
    };

    let display_name = if row.is_scanning {
        words::row_counting(&row.shown)
    } else {
        row.shown.clone()
    };
    let name_view = if is_folded || row.is_scanning {
        Element::toned(&display_name, name_tone)
    } else {
        bold_toned(&display_name, name_tone)
    };

    let size_text = sized(row.bytes);
    let size_tone = if is_chosen {
        Tone::Accent
    } else if is_folded || row.is_scanning {
        Tone::Faint
    } else {
        Tone::Plain
    };
    let share_text = if row.is_scanning {
        "…".to_owned()
    } else {
        words::share_percent(numbers().whole(row.share))
    };
    let share_tone = if is_chosen { Tone::Accent } else { Tone::Faint };

    let trailing = if row.is_folder && !row.is_scanning {
        icon(Icon::Right, 12.0, icon_tone)
    } else {
        spacer(12.0)
    };

    let share_wide = (42.0 * app.text_share.max(1.0)).round();
    let share_box = fixed(
        format!("row:pct:{index}"),
        share_wide,
        Element::row(vec![Element::Spread, small(&share_text, share_tone)]),
    );

    let row_content = Element::row(vec![
        swatch(row.tone, is_folded),
        leading_icon,
        fill(format!("row:name:{index}"), name_view),
        snug(
            format!("row:size:{index}"),
            Element::toned(&size_text, size_tone),
        ),
        share_box,
        trailing,
    ]);

    let menu = row.name.as_ref().map(|_| {
        let entries = row_menu(row, index, app.can_bin_row(index));

        Rc::new(move || entries.clone()) as vde_toolkit::Menus<Message>
    });

    let spoken = words::ring_spoken(&row.shown, &size_text, &share_text);
    let area: View = Area {
        around: (10.0, 0.0),
        least: ROW_HEIGHT,
        is_chosen,
        means: (!is_folded).then_some(Message::ClickRow(index)),
        menu,
        told: Some(spoken),
        ..Area::of(format!("row:{index}"), row_content)
    }
    .into();

    if is_folded {
        area
    } else {
        Element::LookedAt(
            Rc::new(move |over| Message::HoverRow(index, over)),
            Box::new(area),
        )
    }
}

fn row_menu(row: &DisplayRow, index: usize, can_bin: bool) -> Vec<Vec<Entry<Message>>> {
    let mut primary = Vec::new();

    if row.is_folder {
        primary.push(Entry {
            means: Message::EnterRow(index),
            icon: Icon::FolderOpen,
            text: words::go_inside().to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        });
    }

    primary.push(Entry {
        means: Message::ShowRowInFiles(index),
        icon: Icon::Open,
        text: words::show_in_files().to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    });

    let mut groups = vec![primary];

    if can_bin {
        groups.push(vec![Entry {
            means: Message::BinRow(index),
            icon: Icon::Trash,
            text: words::put_in_bin().to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        }]);
    }

    groups
}

fn action_bar(app: &SpaceApp, rows: &[DisplayRow], pane_width: f32) -> View {
    let selected = app.selected.and_then(|index| rows.get(index));
    let can_enter = selected.is_some_and(|row| row.is_folder && row.name.is_some());
    let has_item = selected.is_some_and(|row| row.name.is_some());
    let can_bin = has_item && app.selected.is_some_and(|index| app.can_bin_row(index));

    let bin_tooltip = if has_item && !can_bin {
        Some(words::cannot_bin_read_only().to_owned())
    } else {
        None
    };

    let go_label = words::go_inside();
    let files_label = words::show_in_files();
    let bin_label = words::put_in_bin();

    let go_btn = action_button(
        "act-go",
        Icon::FolderOpen,
        go_label,
        can_enter.then_some(Message::GoInsideSelected),
    );
    let files_btn = action_button(
        "act-files",
        Icon::Open,
        files_label,
        has_item.then_some(Message::ShowSelectedInFiles),
    );
    let bin_btn = dangerous(
        "put-in-bin",
        Icon::Trash,
        bin_label,
        can_bin.then_some(Message::BinSelected),
        bin_tooltip,
    );

    let chars = go_label.chars().count() + files_label.chars().count() + bin_label.chars().count();
    let estimated = (chars as f32 * 7.2 + 168.0) * app.text_share.max(1.0);
    let fits_one_row = estimated <= pane_width - 24.0;

    let inner = if fits_one_row {
        Element::row(vec![go_btn, files_btn, Element::Spread, bin_btn])
    } else {
        Element::Flowing(8.0, vec![go_btn, files_btn, bin_btn])
    };

    Area {
        around: (12.0, 10.0),
        least: ACTION_BAR_HEIGHT,
        ..Area::of("action-bar", inner)
    }
    .into()
}
