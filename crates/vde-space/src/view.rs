use std::rc::Rc;

use vde_toolkit::{
    Area, Crumb, Dialog, Element, Ground, Leaf, Menus, Room, Text, Tone, Trail as Path, Typing,
    Way, Wide,
    page_head::{PageHead, Quiet, parting, side_search},
    widgets::{Entry, Icon, Size},
};
use vde_words::{common, sized};

use crate::{
    app::{Deed, Message, PLACES_LEAF, SEARCH, SpaceApp, UNDO_LASTS, key_of},
    parts::{
        View, button, faint, fill, filled_ring, icon, plain, running_bar, small, small_bold,
        small_rings, snug, stacked, tinted,
    },
    places::{Counted, Mounted},
    rings::{BETWEEN_NAMES, Order, Row, Scene, Trail},
    search::Found,
    words,
};

const SIDE: f32 = 268.0;
const NARROW_SIDE: f32 = 54.0;
const AROUND: f32 = 16.0;
const SIGN: f32 = 16.0;
const TALL: f32 = 36.0;

pub fn window(app: &SpaceApp) -> View {
    if app.own.is_in_front() {
        return app.own.view(words::space(), |rows| {
            rows.sheet
                .group(words::appearance(), vec![rows.font(), rows.text_size()]);
        });
    }

    Element::joined(vec![sidebar(app), fill("page", page(app))])
}

fn side_wide(app: &SpaceApp) -> f32 {
    const MOST: f32 = 1.3;

    if app.is_narrow() {
        (NARROW_SIDE * app.text_share.max(1.0)).round()
    } else {
        (SIDE * app.text_share.clamp(1.0, MOST)).round()
    }
}

fn sidebar(app: &SpaceApp) -> View {
    if app.is_narrow() {
        return narrow_sidebar(app);
    }

    let is_sought = !app.sought.is_empty();
    let rows: Vec<View> = if is_sought {
        app.found
            .iter()
            .map(|found| found_row(app, found))
            .collect()
    } else {
        way_up(app)
            .into_iter()
            .chain(app.rows().iter().map(|row| row_of(app, row)))
            .collect()
    };
    let has_rows = !rows.is_empty();
    let list = Element::scrolled("items", marked(app, Element::close(rows)));

    let mut inner = Vec::new();

    if is_sought {
        inner.push(named_band(
            if has_rows {
                words::results()
            } else {
                words::no_results()
            },
            None,
        ));
    } else if !app.current().is_empty_folder() {
        inner.push(named_band(
            match app.order {
                Order::Size => words::largest_items(),
                Order::Name => words::all_items(),
            },
            Some(sorting(app)),
        ));
    }

    inner.push(fill("list", list));
    inner.extend(undo_strip(app));
    side_search(side_wide(app), search(app), stacked(inner))
}

fn marked(app: &SpaceApp, rows: View) -> View {
    if app.chosen.len() > 1 {
        rows
    } else {
        Element::with_one_mark("items", rows)
    }
}

fn search(app: &SpaceApp) -> Typing<Message> {
    Typing {
        key: SEARCH.to_owned(),
        text: app.sought.clone(),
        unless_typed: words::search_in(app.name_of_the_folder()),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Seek),
        entered: Some(Message::OpensWhatIsFound),
    }
}

fn named_band(name: &str, end: Option<View>) -> View {
    const LEAST: f32 = 26.0;
    const BEFORE: f32 = 11.0;
    const AFTER: f32 = 5.0;
    const BELOW: f32 = 4.0;

    let row = Element::row(
        [small_bold(name, Tone::Faint), Element::Spread]
            .into_iter()
            .chain(end)
            .collect(),
    );

    Area {
        least: LEAST,
        ..Area::of(
            "name-of-the-list",
            Element::with_room(
                Room {
                    before: BEFORE,
                    after: AFTER,
                    below: BELOW,
                    ..Room::default()
                },
                row,
            ),
        )
    }
    .into()
}

fn sorting(app: &SpaceApp) -> View {
    let order = app.order;
    let name = match order {
        Order::Size => words::by_size(),
        Order::Name => words::by_name(),
    };
    let entry = |one: Order, text: &str| Entry {
        means: Message::SortBy(one),
        icon: if one == order {
            Icon::Check
        } else {
            Icon::Blank
        },
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };
    let menu = vec![vec![
        entry(Order::Size, words::by_size()),
        entry(Order::Name, words::by_name()),
    ]];

    Area {
        wide: Wide::Snug,
        around: (6.0, 2.0),
        least: 24.0,
        menu: Some(Rc::new(move || menu.clone())),
        told: Some(words::sorted_by().to_owned()),
        ..Area::of(
            "sorting",
            Element::apart(
                4,
                vec![
                    icon(Icon::Down, 11.0, Tone::Accent),
                    small_bold(name, Tone::Accent),
                ],
            ),
        )
    }
    .into()
}

fn way_up(app: &SpaceApp) -> Option<View> {
    let (_, above) = app.trail.split_last()?;
    let name = above.last().map_or_else(
        || app.name_of_the_root(),
        |name| name.to_string_lossy().into_owned(),
    );

    Some(
        Area {
            around: (11.0, 0.0),
            least: 32.0,
            means: Some(Message::Up),
            told: Some(words::up().to_owned()),
            ..Area::of(
                "row-up",
                Element::row(vec![
                    icon(Icon::Above, SIGN, Tone::Faint),
                    fill("row-up:name", Element::toned(name, Tone::Faint)),
                ]),
            )
        }
        .into(),
    )
}

fn sign_of(row: &Row, side: f32) -> View {
    if row.is_scanning {
        icon(Icon::Hourglass, side, Tone::Faint)
    } else if row.name.is_none() {
        icon(Icon::More, side, Tone::Faint)
    } else {
        tinted(
            if row.is_folder {
                Icon::Folder
            } else {
                Icon::File
            },
            side,
            row.tone,
        )
    }
}

fn row_of(app: &SpaceApp, row: &Row) -> View {
    let Some(name) = row.name.clone() else {
        return Area {
            around: (11.0, 0.0),
            least: 32.0,
            ..Area::of(
                "row-of-the-rest",
                Element::row(vec![
                    sign_of(row, SIGN),
                    fill(
                        "row-of-the-rest:name",
                        Element::toned(&row.shown, Tone::Faint),
                    ),
                    snug(
                        "row-of-the-rest:size",
                        Element::toned(sized(row.bytes), Tone::Faint),
                    ),
                ]),
            )
        }
        .into();
    };
    let trail = app.below(name);
    let key = key_of(&trail);
    let tone = if app.is_chosen(&trail) {
        Tone::Accent
    } else if row.is_scanning {
        Tone::Faint
    } else {
        Tone::Plain
    };
    let size = if row.is_scanning {
        words::row_scanning().to_owned()
    } else {
        sized(row.bytes)
    };

    let inner = Element::row(vec![
        sign_of(row, SIGN),
        fill(format!("{key}:name"), Element::toned(&row.shown, tone)),
        snug(format!("{key}:size"), Element::toned(size, tone)),
    ]);

    pressed_row(app, trail, (&row.shown, row.bytes), 32.0, inner)
}

fn pressed_row(
    app: &SpaceApp,
    trail: Trail,
    (name, bytes): (&str, u64),
    least: f32,
    inner: View,
) -> View {
    let menu: Menus<Message> = {
        let about = trail.clone();
        let entries = if app.is_chosen(&trail) {
            app.menu_of_the_chosen(Message::Does)
        } else {
            menu_about(app, &about)
        };

        Rc::new(move || entries.clone())
    };
    let looked_at = trail.clone();
    let around = if app.is_narrow() { 0.0 } else { 11.0 };

    let area = Area {
        around: (around, 0.0),
        least,
        is_chosen: app.is_chosen(&trail),
        menu: Some(menu),
        told: app
            .is_narrow()
            .then(|| words::row_spoken(name, sized(bytes))),
        means: Some(Message::Press(trail.clone())),
        ..Area::of(key_of(&trail), inner)
    };

    Element::LookedAt(
        Rc::new(move |is_over| Message::LookAt(looked_at.clone(), is_over)),
        Box::new(area.into()),
    )
}

fn menu_about(app: &SpaceApp, trail: &Trail) -> Vec<Vec<Entry<Message>>> {
    let is_folder = app.node_of(trail).is_some_and(|node| node.is_folder);

    app.menu_of_one(is_folder, |deed| Message::DoesTo(trail.clone(), deed))
}

fn found_row(app: &SpaceApp, found: &Found) -> View {
    let key = key_of(&found.trail);
    let (tone, quiet) = if app.is_chosen(&found.trail) {
        (Tone::Accent, Tone::Accent)
    } else {
        (Tone::Plain, Tone::Faint)
    };
    let sign = if found.is_folder {
        Icon::Folder
    } else {
        Icon::File
    };

    let inner = Element::row(vec![
        tinted(sign, SIGN, found.tone),
        fill(
            format!("{key}:name"),
            stacked(vec![
                Element::toned(&found.shown, tone),
                small(&found.lies_in, quiet),
            ]),
        ),
        snug(
            format!("{key}:size"),
            Element::toned(sized(found.bytes), tone),
        ),
    ]);
    let named = format!("{}{BETWEEN_NAMES}{}", found.lies_in, found.shown);

    pressed_row(
        app,
        found.trail.clone(),
        (&named, found.bytes),
        46.0,
        Element::around(if app.is_narrow() { 11.0 } else { 0.0 }, 0.0, inner),
    )
}

fn narrow_sidebar(app: &SpaceApp) -> View {
    const LEAST: f32 = 42.0;
    const LARGER_SIGN: f32 = 18.0;

    let pressed = |key: &str, sign: Icon, told: &str, means| {
        Element::from(Area {
            least: 34.0,
            means: Some(means),
            told: Some(told.to_owned()),
            ..Area::of(
                key,
                Element::row(vec![
                    Element::Spread,
                    icon(sign, LARGER_SIGN, Tone::Faint),
                    Element::Spread,
                ]),
            )
        })
    };
    let in_the_middle = |inner| Element::row(vec![Element::Spread, inner, Element::Spread]);

    let rows = app.rows().into_iter().map(|row| {
        let sign = in_the_middle(sign_of(&row, LARGER_SIGN));
        let Some(name) = row.name.clone() else {
            return Area {
                least: LEAST,
                told: Some(words::row_spoken(&row.shown, sized(row.bytes))),
                ..Area::of("row-of-the-rest", sign)
            }
            .into();
        };
        let trail = app.below(name);
        let tone = if app.is_chosen(&trail) {
            Tone::Accent
        } else {
            Tone::Faint
        };
        let size = if row.is_scanning {
            "…".to_owned()
        } else {
            sized(row.bytes)
        };

        let inner = stacked(vec![
            sign,
            Element::Centred(Text {
                text: size,
                size: Size::Small,
                tone,
                is_bold: false,
            }),
        ]);

        pressed_row(app, trail, (&row.shown, row.bytes), LEAST, inner)
    });
    let up = app
        .can_go_up()
        .then(|| pressed("row-up", Icon::Above, words::up(), Message::Up));

    let all = up.into_iter().chain(rows).collect();
    let list = Element::scrolled("items", marked(app, Element::close(all)));

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(side_wide(app)),
        around: (4.0, 6.0),
        ..Area::of(
            "side",
            stacked(vec![
                pressed(
                    "search",
                    Icon::Search,
                    common::search(),
                    Message::OpensTheSearch,
                ),
                Element::gap(2.0),
                list,
            ]),
        )
    }
    .into()
}

fn page(app: &SpaceApp) -> View {
    let mut all = vec![head(app)];
    let is_sought = app.is_narrow() && (app.is_searching || !app.sought.is_empty());

    if is_sought {
        all.push(Element::around(AROUND, 0.0, Element::Typing(search(app))));
        all.push(Element::gap(8.0));
    }

    if is_sought && !app.sought.is_empty() {
        all.push(found_on_the_page(app));
    } else if app.current().is_empty_folder() {
        all.push(in_what_is_left(nothing_here(app)));
    } else {
        all.push(rings(app));
    }

    if app.is_narrow() {
        all.extend(
            undo_strip(app)
                .into_iter()
                .flat_map(|strip| [Element::around(AROUND, 0.0, strip), Element::gap(4.0)]),
        );
    }

    if !app.current().is_empty_folder() || app.snapshot.unreadable.count > 0 {
        all.push(foot(app));
    }

    stacked(all)
}

fn in_what_is_left(inner: View) -> View {
    Element::scrolled("nothing", Element::in_the_middle_of_the_page([inner]))
}

fn found_on_the_page(app: &SpaceApp) -> View {
    if app.found.is_empty() {
        return in_what_is_left(Element::Hollow(
            Icon::Search,
            words::no_results().to_owned(),
            String::new(),
        ));
    }

    let rows = app
        .found
        .iter()
        .map(|found| found_row(app, found))
        .collect();

    Element::scrolled(
        "found",
        Element::around(8.0, 0.0, marked(app, Element::close(rows))),
    )
}

fn nothing_here(app: &SpaceApp) -> View {
    let way_out = app.can_go_up().then(|| {
        Element::row(vec![
            Element::Spread,
            button(words::up(), Some(Icon::Above), Some(Message::Up)),
            Element::Spread,
        ])
    });

    stacked(
        [Element::Hollow(
            Icon::Folder,
            words::empty_title().to_owned(),
            words::empty_about().to_owned(),
        )]
        .into_iter()
        .chain(way_out)
        .collect(),
    )
}

fn rings(app: &SpaceApp) -> View {
    let scene = Scene {
        snapshot: Rc::clone(&app.snapshot),
        trail: app.trail.clone(),
        name: app.name_of_the_folder(),
        before: app.before(),
        chosen: app.chosen.clone(),
        row: app.row.clone(),
        pointer: app.pointer,
        is_held: app.is_held,
        is_detailed: app.is_detailed,
        is_counting: app.is_counting(),
        rings: Rc::clone(&app.rings),
    };
    let current = app.current();

    Element::Filling(Rc::new(move |rect, on| scene.draw(rect, on))).spoken(words::rings_spoken(
        current.items,
        app.name_of_the_folder(),
        sized(current.bytes),
    ))
}

fn head(app: &SpaceApp) -> View {
    let (about, about_tone) = match sum_of_the_chosen(app) {
        Some(sum) => (sum, Tone::Accent),
        None => (about_the_folder(app), Tone::Faint),
    };

    let trail = Element::Trail(Box::new(Path {
        parents: parents(app),
        parents_as: Size::Large,
        leads_to_others: true,
        name: app.name_of_the_folder(),
        about: if app.is_narrow() {
            String::new()
        } else {
            about
        },
        about_tone,
        means: Some(Message::Nothing),
        menu: None,
    }));

    PageHead {
        before: way_back(app).into_iter().collect(),
        name: Element::Raises(PLACES_LEAF, Box::new(trail)),
        about: String::new(),
        commands: commands(app),
    }
    .element()
}

fn parents(app: &SpaceApp) -> Vec<Crumb<Message>> {
    if app.is_narrow() || !app.can_go_up() {
        return Vec::new();
    }

    let names = std::iter::once(app.name_of_the_root()).chain(
        app.trail
            .iter()
            .map(|name| name.to_string_lossy().into_owned()),
    );

    names
        .take(app.trail.len())
        .enumerate()
        .map(|(depth, text)| Crumb {
            picture: None,
            text,
            means: Message::GoToDepth(depth),
            menu: None,
        })
        .collect()
}

fn sum_of_the_chosen(app: &SpaceApp) -> Option<String> {
    let count = app.chosen.len() as u64;

    (count > 1).then(|| words::selected_sum(count, sized(app.bytes_chosen())))
}

fn about_the_folder(app: &SpaceApp) -> String {
    let current = app.current();
    let size = sized(current.bytes);

    if app.is_counting() {
        words::counting().to_owned()
    } else if app.snapshot.is_stopped {
        words::stopped_summary(current.items, size)
    } else if app.can_go_up() {
        size
    } else if current.is_empty_folder() {
        String::new()
    } else {
        words::finished_summary(current.items, size)
    }
}

fn way_back(app: &SpaceApp) -> Option<View> {
    (app.can_go_up() || !app.history.is_empty()).then(|| {
        Quiet {
            has_words: false,
            ..Quiet::of("back", Icon::Back, words::back(), Some(Message::Back))
        }
        .element()
    })
}

fn commands(app: &SpaceApp) -> Vec<View> {
    const ROOM_FOR_WORDS: f32 = 690.0;

    let has_words = app.width - side_wide(app) >= ROOM_FOR_WORDS * app.text_share.max(1.0);

    if app.is_counting() {
        return vec![Quiet::of("stop", Icon::Close, common::stop(), Some(Message::Stop)).element()];
    }

    let has_chosen = !app.chosen.is_empty();
    let quiet = |key, sign, text: &str, means| Quiet {
        has_words,
        ..Quiet::of(key, sign, text, means)
    };
    let open = quiet(
        "open",
        Icon::FolderOpen,
        words::go_inside(),
        app.chosen_folder().map(|_| Message::Does(Deed::Open)),
    );

    let show = quiet(
        "show",
        Icon::Open,
        words::show_in_files(),
        has_chosen.then_some(Message::Does(Deed::ShowInFiles)),
    );
    let bin = Quiet {
        tone: if has_chosen && app.can_be_binned {
            Tone::Danger
        } else {
            Tone::Plain
        },
        ..quiet(
            "bin",
            Icon::Trash,
            words::put_in_bin(),
            (has_chosen && app.can_be_binned).then_some(Message::Does(Deed::Bin)),
        )
    }
    .element();
    let bin = if has_chosen && !app.can_be_binned {
        bin.told(words::cannot_bin_read_only())
    } else {
        bin
    };
    let menu = app.menu_of_the_app();

    (!app.is_narrow())
        .then(|| open.element())
        .into_iter()
        .chain([
            show.element(),
            bin,
            parting(),
            Quiet {
                has_words: false,
                ..Quiet::of(
                    "refresh",
                    Icon::Restart,
                    words::rescan(),
                    Some(Message::Rescan),
                )
            }
            .element(),
            Quiet {
                has_words: false,
                menu: Some(Rc::new(move || menu.clone())),
                ..Quiet::of("more", Icon::More, words::more(), None)
            }
            .element(),
        ])
        .collect()
}

fn foot(app: &SpaceApp) -> View {
    const LEAST: f32 = 32.0;
    const BESIDE: f32 = 8.0;

    let told = match (app.is_counting(), &app.snapshot.scanning_at) {
        (true, Some(path)) if !path.as_os_str().is_empty() => {
            let names: Vec<_> = path.iter().map(|name| name.to_string_lossy()).collect();

            words::scanning_path(names.join(BETWEEN_NAMES))
        }

        (true, _) => String::new(),
        (false, _) => app
            .snapshot
            .space
            .map(|space| words::free_space(sized(space.free)))
            .unwrap_or_default(),
    };
    let count = app.snapshot.unreadable.count;
    let unreadable = (count > 0).then(|| {
        Element::from(Area {
            wide: Wide::Snug,
            around: (BESIDE, 0.0),
            least: 22.0,
            means: Some(Message::Unreadable(true)),
            told: Some(words::unreadable_title().to_owned()),
            ..Area::of(
                "unreadable",
                Element::apart(
                    7,
                    vec![
                        icon(Icon::Warning, 14.0, Tone::Faint),
                        faint(words::unreadable_folders(count as u64)),
                    ],
                ),
            )
        })
    });

    Area {
        least: LEAST,
        ..Area::of(
            "foot",
            Element::with_room(
                Room {
                    before: AROUND,
                    after: AROUND - if unreadable.is_some() { BESIDE } else { 0.0 },
                    below: 10.0,
                    above: 0.0,
                },
                Element::row(
                    [fill("foot:told", faint(told))]
                        .into_iter()
                        .chain(unreadable)
                        .collect(),
                ),
            ),
        )
    }
    .into()
}

fn undo_strip(app: &SpaceApp) -> Option<View> {
    const RUNNING: f32 = 2.0;
    const WITHIN_THE_CORNERS: f32 = 6.0;

    let undo = app.undo.as_ref().filter(|undo| undo.is_shown)?;

    let told = match undo.gone.names.as_slice() {
        [name] => {
            let told = words::put_in_bin_done(name);

            plain(&told).told(told)
        }

        names => stacked(vec![
            plain(words::several_in_bin(names.len() as u64)),
            faint(sized(undo.gone.nodes.iter().map(|node| node.bytes).sum())),
        ]),
    };
    let (tall, before, between) = if undo.gone.names.len() == 1 {
        (42.0, 14.0, 12)
    } else {
        (50.0, 12.0, 8)
    };
    let undoes = Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (10.0, 0.0),
        least: 28.0,
        means: Some(Message::Undo),
        ..Area::of("undo", plain(common::undo()))
    }
    .into();

    let row = Area {
        least: tall - RUNNING,
        ..Area::of(
            "undo-row",
            Element::with_room(
                Room {
                    before,
                    after: 7.0,
                    above: RUNNING,
                    below: 0.0,
                },
                Element::apart(
                    4,
                    vec![
                        fill(
                            "undo-told",
                            Element::apart(
                                between,
                                vec![
                                    icon(Icon::Trash, SIGN, Tone::Faint),
                                    fill("undo-told:words", told),
                                ],
                            ),
                        ),
                        undoes,
                    ],
                ),
            ),
        )
    };
    let bar = undo
        .until
        .map(|until| Element::around(WITHIN_THE_CORNERS, 0.0, running_bar(until, UNDO_LASTS)));

    Some(
        Area {
            ground: Ground::Strip,
            ..Area::of(
                "undo-strip",
                stacked(std::iter::once(row.into()).chain(bar).collect()),
            )
        }
        .into(),
    )
}

pub fn places_leaf(app: &SpaceApp) -> Leaf<Message> {
    const WIDE: f32 = 271.0;
    const TALLEST: f32 = 520.0;
    const MOST: f32 = 1.3;

    let home = app.home_path();
    let of_home = app
        .counted
        .iter()
        .find(|counted| counted.root == home)
        .cloned()
        .unwrap_or_else(|| Counted {
            root: home.to_owned(),
            bytes: 0,
            parts: Vec::new(),
        });
    let others = app
        .counted
        .iter()
        .filter(|counted| counted.root != home)
        .filter(|counted| !app.mounted.iter().any(|mounted| mounted.at == counted.root));

    let folders = std::iter::once(&of_home)
        .chain(others)
        .map(|counted| place_of_a_folder(app, counted));
    let drives = app
        .mounted
        .iter()
        .map(|mounted| place_of_a_drive(app, mounted));

    let mut all = vec![band(words::folders())];

    all.extend(folders);

    if !app.mounted.is_empty() {
        all.push(Element::gap(6.0));
        all.push(band(words::drives()));
        all.extend(drives);
    }

    all.push(Element::gap(9.0));
    all.push(place(
        ("choose", 30.0),
        Message::ChooseFolder,
        false,
        vec![
            icon(Icon::FolderOpen, SIGN, Tone::Faint),
            fill("place:choose:name", plain(words::choose_folder())),
        ],
    ));

    Leaf {
        view: Element::around(0.0, 0.0, stacked(all)),
        wide: (WIDE * app.text_share.clamp(1.0, MOST)).round(),
        tallest: TALLEST,
    }
}

fn band(name: &str) -> View {
    Area {
        around: (10.0, 0.0),
        least: 26.0,
        ..Area::of(format!("places:{name}"), small_bold(name, Tone::Faint))
    }
    .into()
}

fn place((key, least): (&str, f32), means: Message, is_chosen: bool, all: Vec<View>) -> View {
    Area {
        around: (10.0, 0.0),
        least,
        ground: if is_chosen {
            Ground::Button
        } else {
            Ground::Clear
        },
        means: Some(means),
        ..Area::of(format!("place:{key}"), Element::row(all))
    }
    .into()
}

fn place_of_a_folder(app: &SpaceApp, counted: &Counted) -> View {
    let is_chosen = counted.root == app.root;
    let key = counted.root.to_string_lossy();
    let mut all = vec![
        small_rings(counted.parts.clone()),
        fill(
            format!("place:{key}:name"),
            plain(crate::app::folder_label(&counted.root, app.home_path())),
        ),
    ];

    if counted.bytes > 0 {
        all.push(snug(
            format!("place:{key}:size"),
            faint(sized(counted.bytes)),
        ));
    }

    place(
        (&key, TALL),
        Message::Scan(counted.root.clone()),
        is_chosen,
        all,
    )
}

fn place_of_a_drive(app: &SpaceApp, mounted: &Mounted) -> View {
    let is_chosen = mounted.at == app.root;
    let key = mounted.at.to_string_lossy();
    let is_nearly_full = mounted.is_nearly_full();

    let mut all = vec![
        filled_ring(mounted.share_in_use(), is_nearly_full),
        fill(format!("place:{key}:name"), plain(&mounted.name)),
    ];

    if mounted.whole > 0 {
        let tone = if is_nearly_full {
            Tone::Warning
        } else {
            Tone::Faint
        };

        all.push(snug(
            format!("place:{key}:free"),
            small(words::free_space(sized(mounted.free)), tone),
        ));
    }

    place(
        (&key, TALL),
        Message::Scan(mounted.at.clone()),
        is_chosen,
        all,
    )
}

pub fn unreadable_dialog(app: &SpaceApp) -> Dialog<Message> {
    const TALLEST_LIST: f32 = 200.0;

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
        Element::no_taller_than(
            TALLEST_LIST,
            "unreadable-list",
            Element::Several(Way::Close, paths),
        ),
        Element::answers(vec![button(
            common::close(),
            None,
            Some(Message::Unreadable(false)),
        )]),
    ]);

    Dialog {
        title: words::unreadable_title().to_owned(),
        icon: Icon::Warning,
        view: body,
        wide: 440.0,
        tall: 0.0,
        closed: Message::Unreadable(false),
    }
}
