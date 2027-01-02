use std::{
    collections::{HashMap, HashSet},
    env,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use jiff::ZonedDateTime;
use vde_compress::{Below, Ongoing, card, kind_of};
use vde_core::{Picture, Pixels, Secret, Size as Extent};
use vde_dates::Dates;
use vde_programs::{Entry as Program, FOLDER};
use vde_shares::{Address, Joined, Neighbour};
use vde_status::{Drive, Make};
use vde_toolkit::{
    Area, Aside, Button, Carried, Cell, Column, Crumb, Element, Frame, Ground, Halves, Head, Item,
    Leaf, Line, Many, Menus, OwnAsked, Password, Picks, Quick, Room, Rows, SecretTyping, Setting,
    Spot, Text, Tone, Typing, Wide,
    config::{self, Arranged, Detail, InTheMenu, Settings, SidePart},
    sheet::{Change, Reach, Row, Sheet},
    wayland::Gift,
    widgets::{Icon, Size, TabId, named as item_of},
};
use vde_words::{as_a_sentence, common, mid_sentence, sized};
use vde_work::{Entry, Error as WorkError, Work, checked_name, name_of, spelled};

use crate::{
    admin::Asking,
    behind::{self, Tells},
    beside::Siding,
    choosing, completing,
    counts::Counts,
    doing::{Deed, Running},
    files::{Arranging, Files, Message},
    finding::{Scope, chosen_one, lies_in},
    menus::{self, Around, DETAILS, Menu, SORTED},
    pictures::{FINER, Pictures, Wanted},
    places::{Place, Places},
    plugged::{self, Plug},
    previews::Source,
    seen::{Listing, Step},
    shares::{Field, Net, Stage, is_let_go_here},
    side::{self, Beside},
    sizes,
    telling::{counted, when},
    words,
};

pub const OPENING: &str = "opening";
pub const NAMING: &str = "naming";
pub const RENAMING: &str = "renaming";
pub const CLASHING: &str = "clashing";
pub const UNLOCKING: &str = "unlocking";
pub const VISITING: &str = "visiting";
pub const SHARE_PASSWORD: &str = "visiting Password";
pub const TROUBLES: &str = "troubles";
pub const LOCKED: &str = "locked";

const FOLDER_WIDE: f32 = 220.0;
const BESIDE: f32 = 10.0;
const ABOVE: f32 = 8.0;
const AROUND_THE_HEADS: f32 = 3.0;

#[derive(Clone, Copy)]
struct Side {
    id: TabId,
    is_in_use: bool,
    is_one_of_two: bool,
}

struct Shown {
    side: Side,
    listing: Listing,
    pictures: Rc<Pictures>,
    places: Rc<Places>,
    by: config::Files,
    menu: Menus<Message>,
    now: ZonedDateTime,
    dates: Dates,
    cut: Rc<HashSet<PathBuf>>,
    counts: Option<Rc<Counts>>,
    columns: Vec<(Detail, f32)>,
    is_found: bool,
    named: Option<usize>,
}

pub fn of(files: &Files) -> Element<Message> {
    if files.own.is_in_front() {
        return files.own.view(common::files(), |rows| {
            settings(rows, &files.kept_off_the_side())
        });
    }

    let is_admin = files.admin.helper().is_some();
    let mut head = vec![toolbar(files)];

    let searched = files.shown().sought.as_ref();

    head.extend(
        files
            .scope_in(files.shown())
            .filter(|_| searched.is_some())
            .map(scope_of),
    );

    let mut foot: Vec<Element<Message>> = files
        .doing
        .running
        .iter()
        .filter_map(|running| going(files, running))
        .collect();

    if is_admin {
        head.push(Element::row(vec![
            Element::toned(words::admin_banner(), Tone::Warning),
            Element::Spread,
            Element::button(common::stop(), Message::Admin(Asking::Stop)),
        ]));
    } else if let Some(note) = files
        .shares
        .nfs_read_only_note(&files.shown().listing.folder)
    {
        head.push(Element::row(vec![
            Element::toned(note, Tone::Warning),
            Element::Spread,
        ]));
    }

    match &files.chooser {
        Some(chooser) => foot.extend(choosing::foot(files, chooser)),
        None => foot.push(told_below(files)),
    }

    let body = match *files.sides() {
        [first, second] => Element::halves(Halves {
            first: half(files, first),
            second: half(files, second),
            share: files.share,
            is_stacked: false,
            shared: Rc::new(|share| Message::Side(Siding::Share(share))),
        }),
        _ => folder(files, Side::of(files, files.in_use())),
    };
    let tab = (
        files.tabs.focused_place(),
        format!("{:?}", files.tabs.focused().id),
    );

    let body = Element::tab_of("tabs of the window", tab, body);
    let body = body.zooms(|zoom| Message::Arrange(Arranging::Zoom(zoom)));

    Element::framed(Frame {
        aside: Some(Aside {
            view: Element::scrolled("places", places(files)),
            foot: None,
            is_a_rail: false,
            wide: files.by.sidebar.map(|wide| wide as f32),
            resized: Rc::new(|wide| Message::Arrange(Arranging::Sidebar(wide))),
        }),
        head: Some(Element::column(head)),
        body: body.spoken(files.shown().title()),
        foot: Some(Element::column(foot)),
    })
}

fn half(files: &Files, id: TabId) -> Element<Message> {
    let side = Side::of(files, id);

    Element::close(vec![name_of_a_side(files, side), folder(files, side)])
}

fn name_of_a_side(files: &Files, side: Side) -> Element<Message> {
    let seen = &files.seen[&side.id];
    let tone = if side.is_in_use {
        Tone::Plain
    } else {
        Tone::Faint
    };

    let name = Element::Area(Box::new(Area {
        key: format!("side {:?}", side.id),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 0.0,
        around: (10.0, 2.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(Message::Side(Siding::TurnTo(side.id))),
        menu: None,
        told: Some(seen.path().display().to_string()),
        inner: Element::row(vec![
            Element::Text(Text {
                text: seen.title(),
                size: Size::default(),
                tone,
                is_bold: side.is_in_use,
            }),
            Element::Spread,
            Element::icon(Icon::Close, Some(Message::Side(Siding::Close(side.id))))
                .told(words::side_close_this()),
        ]),
    }));

    Element::around(BESIDE, ABOVE / 2.0, name)
}

pub fn region_of_a_side(side: TabId) -> String {
    format!("{side:?} ")
}

fn folder(files: &Files, side: Side) -> Element<Message> {
    if files.by.arranged == Arranged::List {
        Element::close(vec![
            Element::around(BESIDE, AROUND_THE_HEADS, heads(files, side)),
            contents(files, side, (BESIDE, 0.0)),
        ])
    } else {
        contents(files, side, (BESIDE, ABOVE))
    }
}

fn settings(rows: &mut Rows<'_, Message>, kept_off: &[Beside]) {
    let shown_as: [(&str, Arranged); 2] = [
        (words::menu_icons(), Arranged::Grid),
        (words::menu_a_list(), Arranged::List),
    ];
    let sorted_choices: Vec<(&str, config::Sorted)> = SORTED
        .into_iter()
        .map(|(name, sorted)| (name(), sorted))
        .collect();

    let reach = |arranged, step| {
        let (least, most) = sizes::bounds(arranged);

        Reach {
            least,
            most,
            step,
            unit: "px",
        }
    };
    let (of_icons, of_rows) = (reach(Arranged::Grid, 8.0), reach(Arranged::List, 2.0));
    let text = vec![rows.font(), rows.text_size()];
    let sheet = &mut rows.sheet;

    let shown = vec![
        sheet.choice(words::settings_shown_as(), "", &shown_as, |settings| {
            &mut settings.files.arranged
        }),
        sheet.number(words::settings_icon_size(), "", of_icons, |settings| {
            &mut settings.files.icon_size
        }),
        sheet.number(words::settings_list_icons(), "", of_rows, |settings| {
            &mut settings.files.row_size
        }),
        sheet.switch(words::settings_previews(), "", |settings| {
            &mut settings.files.shows_previews
        }),
        sheet.switch(
            words::settings_hidden(),
            words::settings_hidden_about(),
            |settings| &mut settings.files.shows_hidden,
        ),
    ];
    let sorted = vec![
        sheet.choice(
            words::settings_sorted_by(),
            words::settings_sorted_by_about(),
            &sorted_choices,
            |settings| &mut settings.files.sorted,
        ),
        sheet.switch(words::menu_other_way_around(), "", |settings| {
            &mut settings.files.is_falling
        }),
        sheet.switch(words::menu_folders_first(), "", |settings| {
            &mut settings.files.puts_folders_first
        }),
        sheet.switch(words::menu_hidden_last(), "", |settings| {
            &mut settings.files.puts_hidden_last
        }),
    ];
    let beside = side_rows(sheet, kept_off);
    let menu = sheet.some_of(
        &InTheMenu::ALL.map(|part| (part, name_in_the_menu(part))),
        |settings| &mut settings.files.menu,
    );

    sheet.group(words::settings_group_files(), shown);
    sheet.group(words::settings_group_order(), sorted);
    sheet.group(words::settings_group_side(), beside);
    sheet.group(words::settings_group_menu(), menu);
    sheet.group(words::settings_group_text(), text);
}

fn side_rows(sheet: &mut Sheet<Message>, kept_off: &[Beside]) -> Vec<Row<Message>> {
    let parts = sheet.in_order(
        &SidePart::ALL.map(|part| (part, name_of_a_part(part))),
        |settings| &mut settings.files.side_parts,
    );
    let hidden = sheet.now(|settings: &mut Settings| &mut settings.files.side_hidden);
    let shows_again = kept_off.iter().map(|beside| {
        let without = hidden
            .iter()
            .filter(|key| !beside.goes_by(key))
            .cloned()
            .collect();
        let shown = Change::to(
            |settings: &mut Settings| &mut settings.files.side_hidden,
            without,
        );

        Row::of(
            &beside.name,
            words::side_is_hidden(),
            Element::setting(
                &beside.name,
                words::side_is_hidden(),
                Setting::Press {
                    text: words::side_show_again().to_owned(),
                    means: Some(shown.into()),
                },
                None,
            ),
        )
    });

    parts.into_iter().chain(shows_again).collect()
}

fn name_in_the_menu(part: InTheMenu) -> &'static str {
    match part {
        InTheMenu::NewFolder => words::menu_new_folder_more(),
        InTheMenu::NewFile => words::menu_new_file_more(),
        InTheMenu::NewTab => words::menu_new_tab(),
        InTheMenu::OpenBeside => words::side_open_here(),
        InTheMenu::Terminal => words::menu_open_a_terminal(),
        InTheMenu::WhatFillsIt => words::menu_what_fills_it(),
        InTheMenu::CopyThePath => words::menu_copy_folder_path(),
        InTheMenu::Favourite => words::menu_add_favourite(),
        InTheMenu::Pack => words::menu_pack_more(),
        InTheMenu::Sorting => words::menu_sort_by_more(),
        InTheMenu::Hidden => words::menu_show_hidden(),
        InTheMenu::Look => words::settings_shown_as(),
    }
}

fn room_of_the_toolbar(files: &Files) -> f32 {
    const USUAL_SIDEBAR: f32 = 236.0;
    const SHARE_OF_THE_SIDEBAR: f32 = 0.36;

    let usual = USUAL_SIDEBAR.min(files.width * SHARE_OF_THE_SIDEBAR);

    files.width - files.by.sidebar.map_or(usual, |wide| wide as f32)
}

fn toolbar(files: &Files) -> Element<Message> {
    const ROOM_FOR_THE_ARRANGEMENTS: f32 = 450.0;
    const ROOM_FOR_EVERY_SIGN: f32 = 380.0;
    const TALL_OF_THE_TOOLBAR: f32 = 28.0;

    let room = room_of_the_toolbar(files);
    let seen = files.shown();
    let step = |icon, step, told: &str| {
        Element::icon(icon, seen.can_go(step).then_some(Message::Step(step))).told(told)
    };
    let above = seen.path().parent().map(|_| Message::Up);
    let path = if let Some(typed) = &files.typed {
        let field = Element::Typing(Typing {
            key: "path".to_owned(),
            text: typed.clone(),
            unless_typed: words::toolbar_type_path().to_owned(),
            icon: Some(Icon::Folder),
            takes_the_keys: true,
            is_wide: true,
            selects: Some(typed.len()),
            typed: Rc::new(Message::Typed),
            entered: Some(
                files
                    .path_marked()
                    .map_or(Message::GoToWhatIsTyped, Message::Go),
            ),
        });

        match completing::shown(files) {
            Some(folders) => field.drops(folders),
            None => field,
        }
    } else if let Some(sought) = &seen.sought {
        Element::Typing(Typing {
            key: "sought".to_owned(),
            text: sought.clone(),
            unless_typed: words::toolbar_find_in(seen.title()),
            icon: Some(Icon::Search),
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::Seek),
            entered: (!seen.listing.order.is_empty())
                .then_some(Message::Picked(vde_toolkit::Pick::Open(0))),
        })
    } else {
        Element::Crumbs(crumbs(seen.path(), files), Some(Message::TypeAPath))
            .called(words::type_a_path())
    };
    let seeking = match seen.sought {
        Some(_) => (
            Icon::Close,
            Message::StopTyping,
            words::toolbar_stop_finding(),
        ),
        None => (
            Icon::Search,
            Message::Seek(String::new()),
            words::toolbar_find_in_folder(),
        ),
    };
    let arranged = |icon, arranged| (icon, Message::Arrange(Arranging::As(arranged)));
    let shown_as = Element::setting(
        "",
        "",
        Setting::Icons {
            options: vec![
                arranged(Icon::Grid, Arranged::Grid),
                arranged(Icon::List, Arranged::List),
            ],
            chosen: Some(match files.by.arranged {
                Arranged::Grid => 0,
                Arranged::List => 1,
            }),
        },
        None,
    );

    let beside = (files.chooser.is_none() && room >= ROOM_FOR_EVERY_SIGN).then(|| {
        Element::icon(Icon::Halves, Some(Message::Side(Siding::Turn))).told(
            match files.the_other() {
                Some(_) => words::side_close(),
                None => words::side_open(),
            },
        )
    });

    let parts = [
        step(Icon::Back, Step::Back, words::toolbar_back()),
        step(Icon::Arrow, Step::Forward, words::toolbar_forward()),
        Element::icon(Icon::Above, above).told(words::toolbar_folder_above()),
        path,
        Element::icon(seeking.0, Some(seeking.1)).told(seeking.2),
    ];
    let shown_as = (room >= ROOM_FOR_THE_ARRANGEMENTS)
        .then(|| Element::as_tall_as(TALL_OF_THE_TOOLBAR, shown_as));
    let sorts = (room >= ROOM_FOR_EVERY_SIGN).then(|| {
        Element::icon(Icon::Sort, Some(Message::OfferSorting)).told(words::menu_sort_by_more())
    });
    let settings = files.chooser.is_none().then(|| {
        Element::icon(Icon::Settings, Some(OwnAsked::Open.into())).told(common::settings())
    });

    Element::row(
        parts
            .into_iter()
            .chain(shown_as)
            .chain(sorts)
            .chain(beside)
            .chain(settings)
            .collect(),
    )
}

fn scope_of(chosen: Scope) -> Element<Message> {
    let named = |scope| match scope {
        Scope::Here => words::scope_here(),
        Scope::Below => words::scope_below(),
        Scope::Inside => words::scope_inside(),
    };

    Element::row(vec![
        Element::setting(
            "",
            "",
            Setting::Choice {
                options: Scope::ALL
                    .into_iter()
                    .map(|scope| (named(scope).to_owned(), Message::SearchIn(scope)))
                    .collect(),
                chosen: Scope::ALL.iter().position(|scope| *scope == chosen),
            },
            None,
        ),
        Element::Spread,
    ])
}

fn crumbs(path: &Path, files: &Files) -> Vec<Crumb<Message>> {
    let shown = &files.shown().listing.folder;
    let bin = shown.bin.as_deref().filter(|bin| path.starts_with(bin));
    let drives = files
        .plugged
        .drives
        .iter()
        .filter_map(|drive| Some((drive.at.as_deref()?, drive.called())));
    let shares = files
        .shares
        .joined
        .iter()
        .map(|joined| (joined.at(), name_of_a_joined(files, joined)));

    let drive = drives
        .chain(shares)
        .filter(|(at, _)| path.starts_with(at))
        .max_by_key(|(at, _)| at.components().count());
    let of_the_drive = drive.as_ref().map(|(at, _)| *at);
    let home = env::home_dir().filter(|home| path.starts_with(home));

    let mut folders: Vec<&Path> = path
        .ancestors()
        .take_while(|folder| {
            bin.or(of_the_drive)
                .or(home.as_deref())
                .is_none_or(|first| folder.starts_with(first))
        })
        .collect();

    folders.reverse();
    folders
        .into_iter()
        .map(|folder| {
            let path = files.as_the_one_bin(folder);

            Crumb {
                picture: None,
                text: drive
                    .as_ref()
                    .filter(|(at, _)| *at == folder)
                    .map_or_else(|| shown.title_of(folder), |(_, name)| name.clone()),
                means: Message::Go(path.clone()),
                menu: Some(Rc::new(move || menus::of_a_place(path.clone(), false))),
            }
        })
        .collect()
}

fn places(files: &Files) -> Element<Message> {
    let of_a_place = |place: &Place, is_a_favourite: bool| {
        let (path, into) = (place.path.clone(), place.path.clone());
        let key = side::key_of(place);

        let held = Message::OpenWhileCarrying(place.path.clone());
        let (is_the_bin, is_full) = (place.sign == Icon::Trash, files.is_the_bin_full);

        let sign = if is_the_bin && is_full {
            Icon::TrashFull
        } else {
            place.sign
        };

        Element::Spot(Spot {
            is_chosen: files.shown().path() == place.path,
            menu: Some(Rc::new(move || {
                let menu = if is_the_bin {
                    menus::of_the_bin(path.clone(), is_full)
                } else {
                    menus::of_a_place(path.clone(), is_a_favourite)
                };

                menus::of_what_is_beside(menu, key.clone())
            })),
            ..Spot::of(sign, &place.name, Message::Go(place.path.clone()))
        })
        .takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
        .keeps(kept_in(place.path.clone()))
        .opens_when_held(held)
    };
    let Places { own, favourites } = &*files.places;

    let own = own
        .iter()
        .filter(|place| files.chooser.is_none() || place.sign != Icon::Trash)
        .map(|place| (side::key_of(place), of_a_place(place, false)));
    let favourites = favourites
        .iter()
        .map(|place| (side::key_of(place), of_a_place(place, true)));
    let drives = files
        .plugged
        .drives
        .iter()
        .map(|drive| (side::key_of_a_drive(drive), drive_of(files, drive)));
    let of_the_computer = (
        side::key_at(Path::new(plugged::THIS_COMPUTER)),
        this_computer(files),
    );

    let mut known: HashMap<String, Element<Message>> = own
        .chain(favourites)
        .chain([of_the_computer])
        .chain(drives)
        .collect();
    let shown = files.at_the_side();

    let mut spots_of = |part| -> Vec<Element<Message>> {
        shown
            .iter()
            .filter(|beside| beside.part == part)
            .filter_map(|beside| Some((&beside.key, known.remove(&beside.key)?)))
            .map(|(key, spot)| {
                let carried = key.clone();

                spot.shuffled(key, move |shuffle| {
                    Message::Arrange(Arranging::AtTheSide(carried.clone(), shuffle))
                })
            })
            .collect()
    };

    let parts = files.by.side_parts.iter().map(|part| {
        let spots = match part {
            SidePart::Network => of_the_network(files),
            _ => spots_of(*part),
        };

        (name_of_a_part(*part), spots)
    });

    Element::column(
        parts
            .filter(|(_, spots)| !spots.is_empty())
            .flat_map(|(name, spots)| [Element::heading_of_a_side(name)].into_iter().chain(spots))
            .collect(),
    )
}

fn name_of_a_part(part: SidePart) -> &'static str {
    match part {
        SidePart::Places => words::group_places(),
        SidePart::Favourites => words::group_favourites(),
        SidePart::Drives => words::group_drives(),
        SidePart::Network => common::network(),
    }
}

fn of_the_network(files: &Files) -> Vec<Element<Message>> {
    files
        .shares
        .joined
        .iter()
        .map(|joined| joined_of(files, joined))
        .chain(files.shares.nearby().iter().filter_map(neighbour_of))
        .chain([Element::Spot(Spot::of(
            Icon::Plus,
            words::share_connect(),
            Message::Net(Net::Connect),
        ))])
        .collect()
}

fn heading(name: &str) -> Element<Message> {
    const BESIDE: f32 = 11.0;
    const ABOVE: f32 = 2.0;

    Element::around(BESIDE, ABOVE, Element::label(name))
}

fn is_a_part_of_the_computer(files: &Files) -> bool {
    let path = files.shown().path();
    let is_below = |at: &Path| path.starts_with(at);
    let is_a_place = files
        .places
        .own
        .iter()
        .chain(&files.places.favourites)
        .any(|place| is_below(&place.path));
    let is_a_drive = files
        .plugged
        .drives
        .iter()
        .filter_map(|drive| drive.at.as_deref())
        .any(is_below);
    let is_a_share = files.shares.joined.iter().any(|share| is_below(share.at()));

    !is_a_place && !is_a_drive && !is_a_share
}

fn this_computer(files: &Files) -> Element<Message> {
    let root = PathBuf::from(plugged::THIS_COMPUTER);
    let (full, into) = (how_full(files, &root), root.clone());
    let held = Message::OpenWhileCarrying(root.clone());

    Element::Spot(Spot {
        full,
        is_chosen: is_a_part_of_the_computer(files),
        menu: Some(Rc::new(|| {
            menus::of_what_is_beside(
                menus::of_this_computer(),
                side::key_at(Path::new(plugged::THIS_COMPUTER)),
            )
        })),
        ..Spot::of(Icon::Drive, words::place_this_computer(), Message::Go(root))
    })
    .takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
    .opens_when_held(held)
}

fn kept_in(folder: PathBuf) -> impl Fn(Gift) -> Message {
    move |gift| Message::Do(Deed::Keep(Arc::new(gift), folder.clone()))
}

fn how_full(files: &Files, at: &Path) -> Option<f32> {
    files
        .plugged
        .full
        .get(at)
        .copied()
        .filter(|_| files.chooser.is_none())
}

fn drive_of(files: &Files, drive: &Drive) -> Element<Message> {
    let of_the_menu = drive.clone();
    let can_be_let_go = drive.at.is_some() && drive.make != Make::BuiltIn;
    let at = drive.at.as_ref();

    let spot = Element::Spot(Spot {
        tone: if at.is_some() {
            Tone::Plain
        } else {
            Tone::Faint
        },
        full: at.and_then(|at| how_full(files, at)),
        is_chosen: at.is_some_and(|at| files.shown().path().starts_with(at)),
        end: can_be_let_go.then(|| (Icon::Eject, Message::Plug(Plug::LetGo(drive.clone())))),
        menu: Some(Rc::new(move || {
            menus::of_what_is_beside(
                menus::of_a_drive(&of_the_menu),
                side::key_of_a_drive(&of_the_menu),
            )
        })),
        ..Spot::of(
            plugged::sign_of(drive),
            drive.called(),
            Message::Plug(Plug::Open(drive.clone())),
        )
    });

    match drive.at.clone() {
        Some(into) => {
            let held = Message::OpenWhileCarrying(into.clone());

            let keeps = kept_in(into.clone());

            spot.takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
                .keeps(keeps)
                .opens_when_held(held)
        }

        None => spot,
    }
}

fn name_of_a_joined(files: &Files, joined: &Joined) -> String {
    match joined {
        Joined::Share { host, share, .. } => words::share_on(files.shares.called(host), share),
        Joined::Computer { .. } => files.shares.short_name_of(joined).to_owned(),
    }
}

fn joined_of(files: &Files, joined: &Joined) -> Element<Message> {
    let at = joined.at().to_path_buf();
    let (into, of_the_menu) = (at.clone(), joined.clone());
    let held = Message::OpenWhileCarrying(at.clone());
    Element::Spot(Spot {
        is_chosen: files.shown().path().starts_with(&at),
        end: is_let_go_here(joined).then(|| (Icon::Eject, Message::Net(Net::LetGo(at.clone())))),
        menu: Some(Rc::new(move || menus::of_a_share(&of_the_menu))),
        ..Spot::of(
            Icon::Network,
            files.shares.short_name_of(joined),
            Message::Go(at.clone()),
        )
    })
    .takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
    .keeps(kept_in(at))
    .opens_when_held(held)
    .told(name_of_a_joined(files, joined))
}

fn neighbour_of(neighbour: &Neighbour) -> Option<Element<Message>> {
    let means = if neighbour.shares {
        Message::Net(Net::Visit(Address::of_a_host(&neighbour.address)))
    } else if let Some(address) = neighbour.nfs_address() {
        Message::Net(Net::Visit(address))
    } else {
        Message::Net(Net::Reach(neighbour.computer()?))
    };
    let has_menu = (neighbour.shares && neighbour.nfs_port.is_some())
        || ((neighbour.shares || neighbour.nfs_port.is_some()) && neighbour.computer().is_some());
    let menu = has_menu.then(|| {
        let of_the_menu = neighbour.clone();
        let build: Rc<dyn Fn() -> Menu> = Rc::new(move || menus::of_a_neighbour(&of_the_menu));

        build
    });

    Some(Element::Spot(Spot {
        menu,
        ..Spot::of(Icon::Screen, &neighbour.name, means)
    }))
}

pub fn visiting(files: &Files) -> Option<Leaf<Message>> {
    let visit = files.shares.visit.as_ref()?;
    let host = visit.host().map_or("", |host| files.shares.called(host));
    let goes_on = visit.can_go_on().then_some(Message::Net(Net::GoOn));
    let field = |field, text: &str, unless_typed: &str, takes_the_keys| {
        Element::Typing(Typing {
            key: format!("visiting {field:?}"),
            text: text.to_owned(),
            unless_typed: unless_typed.to_owned(),
            icon: Some(match field {
                Field::Address => Icon::Network,
                Field::Name => Icon::Pencil,
            }),
            takes_the_keys,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| Message::Net(Net::Typed(field, text))),
            entered: goes_on.clone(),
        })
    };

    let mut parts = match &visit.stage {
        Stage::Address => [
            Element::heading(words::share_connect()),
            field(
                Field::Address,
                &visit.typed,
                words::share_address_hint(),
                true,
            ),
        ]
        .into_iter()
        .chain(computers_nearby(files))
        .collect(),

        Stage::Asking | Stage::Joining => vec![
            Element::heading(host),
            small(words::share_waiting().to_owned()),
        ],

        Stage::Login => vec![
            Element::heading(words::share_asks_who(host)),
            field(Field::Name, &visit.login.name, common::name(), false),
            password(
                files,
                SHARE_PASSWORD.to_owned(),
                (visit.login.password.clone(), false),
                Rc::new(|password| Message::Net(Net::Password(password))),
                goes_on.clone(),
            ),
            Element::switch(
                words::share_remember().to_owned(),
                visit.remembers,
                Message::Net(Net::Remember(!visit.remembers)),
            ),
        ],

        Stage::Shares(shares) if shares.is_empty() => vec![
            Element::heading(host),
            small(words::share_empty().to_owned()),
        ],

        Stage::Shares(shares) => std::iter::once(Element::heading(host))
            .chain(shares.iter().map(|share| {
                Element::Item(Item {
                    icon: Some(Icon::Folder),
                    picture: icon(&files.pictures, "folder-remote", 20),
                    text: share.name.clone(),
                    tone: Tone::Plain,
                    about: share.about.clone(),
                    is_chosen: false,
                    means: Some(Message::Net(Net::Open(share.kind, share.name.clone()))),
                    menu: None,
                })
            }))
            .collect(),
    };

    if let Some(trouble) = &visit.trouble {
        parts.push(Element::toned(trouble.clone(), Tone::Danger));
    }

    let mut answers = vec![Element::button(
        common::not_now(),
        Message::Do(Deed::NotNow),
    )];

    if matches!(visit.stage, Stage::Address | Stage::Login) {
        answers.push(Element::Button(Button {
            text: common::connect().to_owned(),
            icon: None,
            is_main: true,
            means: goes_on.clone(),
        }));
    }

    parts.push(Element::answers(answers));

    Some(Leaf {
        view: Element::column(parts),
        wide: 420.0,
        tallest: 440.0,
    })
}

fn computers_nearby(files: &Files) -> Option<Element<Message>> {
    const SIX_ROWS: f32 = 6.0 * 34.0;

    let rows: Vec<Element<Message>> = files
        .shares
        .nearby()
        .into_iter()
        .filter(|neighbour| neighbour.shares || neighbour.nfs_port.is_some())
        .map(|neighbour| {
            let about = match (neighbour.shares, neighbour.nfs_port.is_some()) {
                (true, true) => words::share_kind_both().to_owned(),
                (false, true) => words::share_kind_nfs().to_owned(),
                _ => String::new(),
            };
            let visits = if neighbour.shares {
                Message::Net(Net::Visit(Address::of_a_host(&neighbour.address)))
            } else {
                Message::Net(Net::Visit(neighbour.nfs_address().unwrap_or_else(|| {
                    Address::of_nfs_host(&neighbour.address, neighbour.nfs_port)
                })))
            };
            let menu = (neighbour.shares && neighbour.nfs_port.is_some()).then(|| {
                let of_the_menu = neighbour.clone();
                let build: Rc<dyn Fn() -> Menu> =
                    Rc::new(move || menus::of_a_neighbour(&of_the_menu));

                build
            });

            Element::Item(Item {
                icon: Some(Icon::Screen),
                picture: None,
                text: neighbour.name,
                tone: Tone::Plain,
                about,
                is_chosen: false,
                means: Some(visits),
                menu,
            })
        })
        .collect();

    (!rows.is_empty())
        .then(|| Element::no_taller_than(SIX_ROWS, "computers nearby", Element::column(rows)))
}

pub fn password(
    files: &Files,
    key: String,
    (text, is_wrong): (Secret, bool),
    typed: Rc<dyn Fn(Secret) -> Message>,
    entered: Option<Message>,
) -> Element<Message> {
    Quick::Password(Password {
        typing: SecretTyping {
            key,
            text,
            unless_typed: words::share_password().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: !files.shows_passwords,
            typed,
            entered,
        },
        is_wrong,
        is_busy: false,
        show: Some(Message::ShowsPasswords),
    })
    .into()
}

pub fn unlocking(files: &Files) -> Option<Leaf<Message>> {
    let drive = files.plugged.locked.as_ref()?;
    let secret = &files.plugged.secret;
    let done = (!secret.is_empty()).then_some(Message::Plug(Plug::Unlock));

    Some(Leaf {
        view: Element::column(vec![
            Element::heading(words::drive_password_of(drive.called())),
            password(
                files,
                "unlocking".to_owned(),
                (secret.clone(), false),
                Rc::new(|secret| Message::Plug(Plug::Typed(secret))),
                done.clone(),
            ),
            Element::answers(vec![
                Element::button(common::not_now(), Message::Do(Deed::NotNow)),
                Element::Button(Button {
                    text: words::drive_open_it().to_owned(),
                    icon: None,
                    is_main: true,
                    means: done,
                }),
            ]),
        ]),
        wide: 400.0,
        tallest: 240.0,
    })
}

fn usual_width(detail: Detail) -> f32 {
    match detail {
        Detail::Size => 104.0,
        Detail::Kind => 180.0,
        Detail::Changed | Detail::Created => 164.0,
        Detail::Permissions => 124.0,
        Detail::Owner => 108.0,
    }
}

fn columns_shown(by: &config::Files) -> Vec<(Detail, f32)> {
    DETAILS
        .into_iter()
        .filter(|(_, detail, _)| by.columns.contains(detail))
        .map(|(_, detail, _)| {
            let wide = by
                .column_widths
                .get(&detail)
                .map_or_else(|| usual_width(detail), |wide| *wide as f32);

            (detail, wide)
        })
        .collect()
}

fn heads(files: &Files, side: Side) -> Element<Message> {
    let seen = &files.seen[&side.id];
    let by = files.by_for(seen.path());
    let menu = menu_from(files, side, menus::of_the_columns);

    let search = seen.search.as_ref();
    let by_folder = search.and_then(|search| search.by_folder);
    let head = |text: &str, sorted, wide: Option<(Detail, f32)>| Head {
        inset: 0.0,
        total_tone: Tone::Plain,
        text: text.to_owned(),
        wide: wide.map(|(_, wide)| wide),
        is_at_the_end: wide.is_some_and(|(detail, _)| detail == Detail::Size),
        is_falling: (by.sorted == sorted && by_folder.is_none()).then_some(by.is_falling),
        total: None,
        means: side.says(Message::Arrange(Arranging::By(sorted))),
        resized: wide.map(|(detail, _)| -> Rc<dyn Fn(Option<f32>) -> Message> {
            Rc::new(move |wide| Message::Arrange(Arranging::ColumnWide(detail, wide)))
        }),
        menu: Some(Rc::clone(&menu)),
    };
    let (name, by_name) = SORTED[0];
    let details = columns_shown(&by).into_iter().filter_map(|(detail, wide)| {
        let (text, _, sorted) = DETAILS.iter().find(|(_, known, _)| *known == detail)?;

        Some(head(text(), *sorted, Some((detail, wide))))
    });

    let folder = search.map(|_| Head {
        inset: 0.0,
        total_tone: Tone::Plain,
        text: words::column_folder().to_owned(),
        wide: Some(FOLDER_WIDE),
        is_at_the_end: false,
        is_falling: by_folder,
        total: None,
        means: side.says(Message::SortByFolder),
        resized: None,
        menu: Some(Rc::clone(&menu)),
    });

    Element::Heads(
        std::iter::once(head(name(), by_name, None))
            .chain(folder)
            .chain(details)
            .collect(),
    )
}

fn instead_of_files(files: &Files, side: Side) -> Element<Message> {
    let seen = &files.seen[&side.id];
    let folder = &seen.listing.folder;

    let (icon, title, about) = match (&seen.asked, &seen.sought) {
        (Some(_), _) => return Element::Spread,
        (None, Some(_)) => (Icon::Search, none_found(files, side), ""),

        (None, None) if !folder.entries.is_empty() => (
            Icon::Folder,
            words::folder_only_hidden(),
            words::folder_only_hidden_about(),
        ),

        (None, None) if folder.is_a_bin() => {
            (Icon::Trash, words::bin_empty(), words::bin_empty_about())
        }

        (None, None) if files.chooser.is_some() => (Icon::Folder, words::folder_empty(), ""),
        (None, None) => (
            Icon::Folder,
            words::folder_empty(),
            words::folder_empty_about(),
        ),
    };

    Element::Hollow(icon, title.to_owned(), about.to_owned())
}

fn contents(files: &Files, side: Side, (beside, above): (f32, f32)) -> Element<Message> {
    const AROUND_A_ROW: f32 = 16.0;
    const AROUND: f32 = 22.0;
    const TWO_LINES: f32 = 36.0;
    const ABOVE_THE_WORDS: f32 = 50.0;

    let seen = &files.seen[&side.id];
    let into = seen.path().to_path_buf();
    let keeps = kept_in(into.clone());
    let keeps = move |gift| side.says(keeps(gift));
    let drops = move |paths| side.says(Message::Do(Deed::Drop(paths, into.clone())));
    let key = format!(
        "{}{} {}",
        region_of_a_side(side.id),
        seen.path().display(),
        seen.search.is_some()
    );
    let turned = format!("{key} {:?}", files.by.arranged);

    if seen.listing.order.is_empty() {
        let nothing = Element::turning(
            turned,
            Element::close(vec![
                Element::Many(Many {
                    is_a_table: false,
                    count: 0,
                    wide: None,
                    tall: 0.0,
                    made: Rc::new(|_| Element::Spread),
                    picks: Some(Picks {
                        chosen: Rc::default(),
                        has_the_keys: side.is_in_use,
                        said: Rc::new(move |pick| side.says(Message::Picked(pick))),
                        menu: Some(menu_from(files, side, menus::of_the_folder)),
                        gives: None,
                    }),
                    naming: None,
                    named: None,
                })
                .takes(drops)
                .keeps(keeps),
                Element::around(beside, ABOVE_THE_WORDS, instead_of_files(files, side)),
            ]),
        );

        return Element::scrolled(key, nothing);
    }

    let by = files.sized_as_shown();
    let large = sizes::shown(&by);
    let named = files
        .named_in_place()
        .filter(|_| side.is_in_use)
        .and_then(|path| seen.listing.place_of(path));
    let menu = menu_from(files, side, menus::of_what_is_chosen);

    let shown = Rc::new(Shown {
        side,
        listing: seen.listing.clone(),
        pictures: Rc::clone(&files.pictures),
        places: Rc::clone(&files.places),
        by,
        menu,
        now: ZonedDateTime::now(),
        dates: files.dates,
        cut: Rc::clone(&files.doing.cut),
        counts: (!seen.listing.folder.is_far_away).then(|| Rc::clone(&files.counts)),
        columns: columns_shown(&files.by),
        is_found: seen.search.is_some(),
        named,
    });
    let carried = Rc::clone(&shown);
    let listing = seen.listing.clone();
    let text = files.text.max(1.0);

    let (wide, tall) = match files.by.arranged {
        Arranged::Grid => (
            Some((large as f32 * 1.5).max(100.0 * text)),
            large as f32 + AROUND + TWO_LINES * text,
        ),
        Arranged::List => (None, (large as f32 + AROUND_A_ROW) * text),
    };

    let many = Element::Many(Many {
        is_a_table: files.by.arranged == Arranged::List,
        count: seen.listing.order.len(),
        wide,
        tall,
        made: Rc::new(move |place| shown.element(place)),
        picks: Some(Picks {
            chosen: Rc::new((*seen.listing.chosen).clone()),
            has_the_keys: side.is_in_use,
            said: Rc::new(move |pick| side.says(Message::Picked(pick))),
            menu: Some(menu_from(files, side, menus::of_the_folder)),
            gives: Some(Rc::new(move || carried.carried())),
        }),
        naming: named.map(|place| (place, naming_in_place(files))),
        named: Some(Rc::new(move |place| {
            item_of(listing.entry(place).map(|entry| &entry.name))
        })),
    })
    .takes(drops)
    .keeps(keeps);

    let shown = Element::turning(turned, many);

    Element::scrolled(key, Element::around(beside, above, shown))
}

fn none_found(files: &Files, side: Side) -> &'static str {
    let seen = &files.seen[&side.id];

    match &seen.search {
        Some(search) if search.is_going => words::folder_looking(),
        Some(_) if files.scope_in(seen) == Some(Scope::Inside) => words::folder_none_found_inside(),
        Some(_) => words::folder_none_found_below(),
        None => words::folder_none_found(),
    }
}

fn menu_from(files: &Files, side: Side, menu: fn(&Around) -> Menu) -> Menus<Message> {
    let around = Around::of(files, side.id);

    Rc::new(move || menu(&around))
}

impl Side {
    fn of(files: &Files, id: TabId) -> Self {
        Self {
            id,
            is_in_use: files.in_use() == id,
            is_one_of_two: files.the_other().is_some(),
        }
    }

    fn says(self, message: Message) -> Message {
        if self.is_one_of_two {
            Message::In(self.id, Box::new(message))
        } else {
            message
        }
    }
}

impl Shown {
    fn element(&self, place: usize) -> Element<Message> {
        let Some(entry) = self.listing.entry(place) else {
            return Element::Spread;
        };
        let is_chosen = self.listing.chosen.holds(place);
        let tone = if entry.is_broken {
            Tone::Danger
        } else if self.is_cut(entry) {
            Tone::Faint
        } else {
            Tone::Plain
        };
        let bare = if entry.is_folder {
            Icon::Folder
        } else {
            Icon::File
        };
        let side = sizes::shown(&self.by);
        let written = if self.named == Some(place) {
            String::new()
        } else {
            entry.shown.clone()
        };

        let shown = match self.by.arranged {
            Arranged::Grid => Element::Cell(Cell {
                name: written,
                icon: bare,
                picture: self.picture_of(entry, side),
                side: side as f32,
                tone,
                is_chosen,
                means: None,
                menu: Some(Rc::clone(&self.menu)),
            }),

            Arranged::List => Element::Line(Line {
                ends_with: None,
                icon: bare,
                picture: self.picture_of(entry, side),
                side: side as f32,
                text: written,
                tone,
                after: None,
                columns: self.columns_of(entry),
                is_chosen,
                means: None,
                menu: Some(Rc::clone(&self.menu)),
            }),
        };
        let shown = if entry.is_hidden {
            shown.dimmed()
        } else {
            shown
        };
        let shown = match lies_in(&entry.name) {
            folder if self.by.arranged == Arranged::Grid && !folder.is_empty() => {
                shown.told(folder)
            }

            _ => shown,
        };

        if entry.is_folder {
            let into = self.listing.folder.path.join(&entry.name);
            let held = self.side.says(Message::OpenWhileCarrying(into.clone()));
            let side = self.side;
            let keeps = kept_in(into.clone());

            shown
                .takes(move |paths| side.says(Message::Do(Deed::Drop(paths, into.clone()))))
                .keeps(move |gift| side.says(keeps(gift)))
                .opens_when_held(held)
        } else {
            shown
        }
    }

    fn is_cut(&self, entry: &Entry) -> bool {
        !self.cut.is_empty()
            && self
                .cut
                .contains(&self.listing.folder.path.join(&entry.name))
    }

    fn columns_of(&self, entry: &Entry) -> Vec<Column> {
        let folder = self.is_found.then(|| Column {
            tone: Tone::Faint,
            text: lies_in(&entry.name),
            wide: FOLDER_WIDE,
            is_at_the_end: false,
        });

        folder
            .into_iter()
            .chain(self.columns.iter().map(|(detail, wide)| Column {
                tone: Tone::Faint,
                text: self.told_of(entry, *detail),
                wide: *wide,
                is_at_the_end: *detail == Detail::Size,
            }))
            .collect()
    }

    fn told_of(&self, entry: &Entry, detail: Detail) -> String {
        match detail {
            Detail::Changed | Detail::Permissions | Detail::Owner if entry.has_no_details() => {
                String::new()
            }

            Detail::Size if entry.is_broken => String::new(),
            Detail::Size if entry.is_folder => self.count_of(entry),
            Detail::Size => sized(entry.size),

            Detail::Kind => {
                let kind = self.listing.folder.kind_of(entry);

                match (entry.is_broken, entry.is_link) {
                    (true, _) => words::kind_broken_link().to_owned(),
                    (false, true) => words::kind_link_to(mid_sentence(kind)),
                    (false, false) => kind.to_owned(),
                }
            }

            Detail::Changed => when(entry.changed, &self.now, &self.dates),
            Detail::Created => entry
                .created
                .map(|created| when(created, &self.now, &self.dates))
                .unwrap_or_default(),
            Detail::Permissions if entry.is_broken => String::new(),

            Detail::Permissions => {
                let mut told = spelled(entry.mode);

                told.truncate(told.find(',').unwrap_or(told.len()));
                told
            }

            Detail::Owner if entry.is_broken => String::new(),
            Detail::Owner => self.listing.folder.owners.of(entry.owner),
        }
    }

    fn count_of(&self, entry: &Entry) -> String {
        self.counts
            .as_ref()
            .filter(|_| !entry.is_link)
            .and_then(|counts| counts.of(self.listing.folder.path.join(&entry.name), entry.changed))
            .map(|count| count.told(self.by.shows_hidden))
            .unwrap_or_default()
    }

    fn carried(&self) -> Carried {
        const SIDE: u32 = 48;

        Carried {
            paths: self.listing.chosen_paths(),
            seen: self
                .listing
                .chosen_entries()
                .next()
                .and_then(|entry| self.picture_of(entry, sizes::shown(&self.by)))
                .map(|picture| in_a_square(&picture.copied(), (SIDE * FINER) as i32).into()),
        }
    }

    fn picture_of(&self, entry: &Entry, side: u32) -> Option<Picture> {
        const SMALLEST: u32 = 128;

        let source = Source::of(&entry.kind).filter(|_| self.by.shows_previews);
        let preview = source.and_then(|from| {
            self.pictures.of(Wanted::Preview {
                path: self.listing.folder.path.join(&entry.name),
                changed: entry.changed,
                side: (side * FINER).max(SMALLEST),
                from,
            })
        });

        let of_its_own = entry
            .is_folder
            .then(|| {
                self.places
                    .icon_of(&self.listing.folder.path.join(&entry.name))
            })
            .flatten();

        preview.or_else(|| icon(&self.pictures, of_its_own.unwrap_or(&entry.kind), side))
    }
}

pub fn picture_of_a_folder(files: &Files, path: &Path) -> Option<Picture> {
    const SIDE: u32 = 16;
    const PLAIN: &str = "folder";

    let own = files.places.icon_of(path).unwrap_or(PLAIN);

    icon(&files.pictures, own, SIDE)
}

pub fn icon(pictures: &Pictures, name: &str, side: u32) -> Option<Picture> {
    pictures.of(Wanted::Icon {
        name: name.to_owned(),
        side: side * FINER,
    })
}

fn told_below(files: &Files) -> Element<Message> {
    const BESIDE_WHAT_IS_TOLD: f32 = 7.0;

    let seen = files.shown();
    let whole = seen.listing.order.len();
    let chosen: Vec<&Entry> = seen.listing.chosen_entries().collect();

    let told = if chosen.is_empty()
        && let Some(search) = &seen.search
    {
        match search {
            search if search.is_cut_short => words::found_most(whole as u64),
            search if search.is_going => words::found_looking(whole as u64),
            _ => words::found_count(whole as u64),
        }
    } else if chosen.is_empty() {
        if seen.asked.is_some() && seen.listing.folder.entries.is_empty() {
            words::folder_reading().to_owned()
        } else {
            counted(whole)
        }
    } else {
        let files_alone = || chosen.iter().filter(|entry| !entry.is_folder);
        let size = files_alone().map(|entry| entry.size).sum();

        if files_alone().next().is_none() {
            words::status_chosen(chosen.len() as u64, whole as u64)
        } else {
            words::status_chosen_size(chosen.len() as u64, sized(size), whole as u64)
        }
    };
    let lies = chosen_one(seen).and_then(|path| {
        let folder = path.parent()?;
        let below = folder.strip_prefix(seen.path()).ok()?;

        Some(words::found_in(if below.as_os_str().is_empty() {
            seen.title()
        } else {
            below.display().to_string()
        }))
    });
    let free = seen
        .listing
        .folder
        .space
        .filter(|space| space.whole > 0)
        .map(|space| words::status_free(sized(space.free)));

    let at_the_end = lies.or(free).unwrap_or_default();

    let is_all_found =
        chosen.is_empty() && seen.search.as_ref().is_some_and(|search| !search.is_going);
    let summary = if is_all_found {
        small(told.clone()).spoken(told)
    } else {
        small(told)
    };

    let mut parts = vec![summary, Element::Spread, small(at_the_end)];

    let can_be_emptied = files.is_in_the_bin() && !seen.listing.order.is_empty();

    if can_be_emptied {
        parts.push(Element::button(
            words::status_empty_bin(),
            Message::Do(Deed::EmptyTheBin),
        ));
    }

    let room = Room {
        before: BESIDE_WHAT_IS_TOLD,
        after: if can_be_emptied {
            0.0
        } else {
            BESIDE_WHAT_IS_TOLD
        },
        above: 0.0,
        below: 0.0,
    };

    Element::with_room(room, Element::row(parts))
}

fn going(files: &Files, running: &Running) -> Option<Element<Message>> {
    const PICTURE: u32 = 24;

    let told = running
        .told
        .as_ref()
        .filter(|_| running.is_worth_showing())?;
    let called = behind::called(&running.work);

    let (name, picture) = match &running.work {
        Work::Pack { name, how, .. } => (name.to_string_lossy().into_owned(), kind_of(how.format)),
        work @ (Work::Delete(_) | Work::Bin(_)) => (work.going_on(&called), "user-trash"),
        work => (work.going_on(&called), "folder"),
    };
    let below = (!matches!(running.work, Work::Pack { .. })).then(|| {
        let tells = Tells::of(&running.work);
        let how_much = tells.how_much(told);
        let how_fast = tells.how_fast(told.done, running.began.elapsed());

        Below {
            at: if told.name == called {
                String::new()
            } else {
                told.name.clone()
            },
            how_far: [how_much, how_fast]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
        }
    });

    let ongoing = Ongoing {
        name,
        picture: icon(&files.pictures, picture, PICTURE),
        done: told.done,
        whole: told.whole,
        began: running.began,
        below,
    };

    Some(card(&ongoing, Message::Do(Deed::Stop(running.number))))
}

fn naming_in_place(files: &Files) -> Typing<Message> {
    Typing {
        key: "naming in place".to_owned(),
        text: files.doing.typed.clone(),
        unless_typed: String::new(),
        icon: None,
        takes_the_keys: true,
        is_wide: true,
        selects: Some(files.doing.selects),
        typed: Rc::new(|name| Message::Do(Deed::Named(name))),
        entered: Some(Message::Do(Deed::TakeTheName)),
    }
}

pub fn naming(files: &Files) -> Option<Leaf<Message>> {
    let naming = files.doing.naming.as_ref()?;
    let checked = checked_name(&naming.name_for(&files.doing.typed));
    let done = checked.is_ok().then_some(Message::Do(Deed::TakeTheName));

    let mut parts = vec![
        Element::heading(naming.asked()),
        Element::Typing(Typing {
            key: "naming".to_owned(),
            text: files.doing.typed.clone(),
            unless_typed: words::naming_hint().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: Some(files.doing.selects),
            typed: Rc::new(|name| Message::Do(Deed::Named(name))),
            entered: done.clone(),
        }),
    ];

    if matches!(checked, Err(WorkError::TooLong { .. })) {
        parts.push(Element::toned(words::naming_too_long(), Tone::Danger));
    }

    parts.push(Element::answers(vec![
        Element::button(common::not_now(), Message::Do(Deed::NotNow)),
        Element::Button(Button {
            text: words::naming_done().to_owned(),
            icon: None,
            is_main: true,
            means: done,
        }),
    ]));

    Some(Leaf {
        view: Element::column(parts),
        wide: 400.0,
        tallest: 240.0,
    })
}

pub fn troubles(files: &Files) -> Leaf<Message> {
    const MOST: usize = 200;

    let troubles = &files.doing.troubles;
    let count = troubles.len() as u64;
    let mut lines: Vec<Element<Message>> = troubles
        .iter()
        .take(MOST)
        .map(|trouble| Element::prose(as_a_sentence(trouble.clone()), Tone::Plain))
        .collect();

    if troubles.len() > MOST {
        lines.push(small(words::troubles_more((troubles.len() - MOST) as u64)));
    }

    let (heading, answers) = match files.doing.retries {
        Some(_) => (
            words::troubles_not_deleted(count),
            vec![
                Element::button(common::close(), Message::Do(Deed::NotNow)),
                Element::main_button(
                    words::troubles_retry(),
                    Message::Do(Deed::RetryAsAdministrator),
                ),
            ],
        ),
        None => (
            words::troubles_heading(count),
            vec![Element::main_button(
                words::troubles_well(),
                Message::Do(Deed::NotNow),
            )],
        ),
    };

    Leaf {
        view: Element::column(vec![
            Element::heading(heading),
            Element::scrolled("troubles", Element::column(lines)),
            Element::answers(answers),
        ]),
        wide: 520.0,
        tallest: 420.0,
    }
}

pub fn opening(files: &Files) -> Leaf<Message> {
    let opening = &files.opening;
    let item = |program: &Program| {
        Element::Item(Item {
            icon: Some(Icon::Window),
            picture: program
                .icon
                .as_deref()
                .and_then(|name| icon(&files.pictures, name, 20)),
            text: program.name.clone(),
            tone: Tone::Plain,
            about: String::new(),
            is_chosen: false,
            means: Some(Message::OpenWith(program.id.clone(), opening.files.clone())),
            menu: None,
        })
    };
    let able = files.openers.of(&opening.kind, &files.mimes);
    let is_able: HashMap<&str, ()> = able
        .iter()
        .map(|program| (program.id.as_str(), ()))
        .collect();
    let others = files
        .openers
        .programs()
        .iter()
        .filter(|program| !is_able.contains_key(program.id.as_str()));
    let listed = &files.shown().listing.folder.kinds;

    let kind = listed.get(&opening.kind).unwrap_or(&opening.kind);
    let asked = match opening.files.as_slice() {
        [file] => words::opening_one_with(name_of(file)),
        several => words::opening_many_with(several.len() as u64),
    };
    let mut programs = Vec::new();

    if !able.is_empty() {
        programs.push(heading(words::opening_made_for_it()));
        programs.extend(able.iter().map(|program| item(program)));
        programs.push(heading(words::opening_all_programs()));
    }

    programs.extend(others.map(item));

    Leaf {
        view: Element::column(vec![
            Element::heading(asked),
            Element::scrolled("programs", Element::column(programs)),
            Element::Parting,
            Element::switch(
                if opening.kind == FOLDER {
                    words::opening_always_folders().to_owned()
                } else {
                    words::opening_always_kind(mid_sentence(kind))
                },
                opening.is_usual,
                Message::MakeItUsual(!opening.is_usual),
            ),
        ]),
        wide: 400.0,
        tallest: 480.0,
    }
}

fn in_a_square(picture: &Pixels, side: i32) -> Pixels {
    let longest = picture.size.width.max(picture.size.height).max(1);
    let fitting = |length: i32| (length * side / longest).max(1);
    let small = vde_core::scaled(
        picture,
        Extent {
            width: fitting(picture.size.width),
            height: fitting(picture.size.height),
        },
    );
    let mut square = Pixels::clear(Extent {
        width: side,
        height: side,
    });
    let row = small.size.width as usize * Pixels::BYTES_OF_ONE;
    let whole = side as usize * Pixels::BYTES_OF_ONE;
    let left = (side - small.size.width) as usize / 2 * Pixels::BYTES_OF_ONE;
    let above = (side - small.size.height) as usize / 2;

    for (line, bytes) in small.bytes.chunks(row).enumerate() {
        let start = (above + line) * whole + left;

        square.bytes[start..start + row].copy_from_slice(bytes);
    }

    square
}

fn small(text: String) -> Element<Message> {
    Element::Text(Text {
        text,
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use vde_core::{Pixels, Size};

    use super::{Files, crumbs, in_a_square};

    #[test]
    fn what_is_carried_stands_in_the_middle_of_a_square() {
        let wide = Pixels {
            size: Size {
                width: 8,
                height: 4,
            },
            bytes: vec![255; 8 * 4 * Pixels::BYTES_OF_ONE],
        };
        let square = in_a_square(&wide, 4);
        let row = |at: usize| square.bytes[at * 16..(at + 1) * 16].to_vec();

        assert_eq!(row(0), [0; 16]);
        assert_eq!(row(1), [255; 16]);
        assert_eq!(row(2), [255; 16]);
        assert_eq!(row(3), [0; 16]);
    }

    #[test]
    fn a_path_is_told_from_where_it_begins() {
        let told: Vec<String> = crumbs(
            Path::new("/usr/share"),
            &Files::new(PathBuf::from("/usr/share")),
        )
        .into_iter()
        .map(|crumb| crumb.text)
        .collect();

        assert_eq!(told, ["This computer", "usr", "share"]);
    }
}
