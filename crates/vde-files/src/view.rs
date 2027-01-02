use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use jiff::ZonedDateTime;
use vde_core::{Picture, Pixels, Secret, Size as Extent};
use vde_dates::Dates;
use vde_programs::{Entry as Program, FOLDER};
use vde_shares::Address;
use vde_toolkit::{
    Album, Aside, Branch, Button, Carried, Cell, Column, Drawn, Element, Frame, Halves, Head, Item,
    Leaf, Line, Many, Menus, Password, Photo, Picks, Quick, Rows, SecretTyping, Setting,
    TableCells, Text, Tone, Typing,
    config::{self, Arranged, Detail, InTheMenu, Settings, SidePart},
    sheet::{Change, Reach, Row, Sheet},
    widgets::{Icon, Size, TabId, named as item_of},
};
use vde_words::{common, mid_sentence, sized};
use vde_work::{Entry, Error as WorkError, checked_name, name_of, spelled};

use crate::{
    admin::Asking,
    beside::Siding,
    choosing,
    counts::Counts,
    doing::Deed,
    files::{Arranging, Files, Message},
    finding::{Scope, lies_in},
    going, head,
    menus::{self, Around, DETAILS, Menu, SORTED},
    pictures::{FINER, Pictures, Wanted},
    places::Places,
    plugged::Plug,
    previews::Source,
    seen::{Listing, Seen},
    shares::{Field, Net, Stage},
    side::Beside,
    sidebar::{self, kept_in, name_of_a_part},
    sizes,
    telling::{briefly, when},
    words,
};

pub const OPENING: &str = "opening";
pub const NAMING: &str = "naming";
pub const RENAMING: &str = "renaming";
pub const CLASHING: &str = "clashing";
pub const UNLOCKING: &str = "unlocking";
pub const VISITING: &str = "visiting";
pub const SHARE_PASSWORD: &str = "visiting Password";
pub const LOCKED: &str = "locked";

const FOLDER_WIDE: f32 = 220.0;
const FOLDER_IN_BRIEF: f32 = 168.0;
const BESIDE: f32 = 8.0;
const ABOVE: f32 = 8.0;
const BELOW_THE_HEADS: f32 = 3.0;
const INSET_OF_A_FOLDER: f32 = 19.0;

#[derive(Clone, Copy)]
pub struct Side {
    pub id: TabId,
    pub is_in_use: bool,
    pub is_one_of_two: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    WhereItLies,
    For(Detail),
}

struct Shown {
    side: Side,
    listing: Listing,
    pictures: Rc<Pictures>,
    places: Rc<Places>,
    by: config::Files,
    menu: Menus<Message>,
    now: ZonedDateTime,
    today: Range<i64>,
    dates: Dates,
    cut: Rc<HashSet<PathBuf>>,
    counts: Option<Rc<Counts>>,
    columns: Vec<(Stands, f32)>,
    is_brief: bool,
    unfolds: bool,
    just_unfolded: Option<PathBuf>,
    album: Option<Rc<Album>>,
    named: Option<usize>,
}

pub fn of(files: &Files) -> Element<Message> {
    let is_a_rail = files.is_narrow();
    let (stands, body) = match (&files.chooser, files.own.is_in_front(), files.going_shown()) {
        (None, true, _) => (
            (usize::MAX, "settings".to_owned()),
            files
                .own
                .page(|rows| settings(rows, &files.kept_off_the_side())),
        ),

        (None, false, Some(shown)) => (
            (usize::MAX - 1, "what is going on".to_owned()),
            going::page(files, shown),
        ),

        _ => (
            (
                files.tabs.focused_place(),
                format!("{:?}", files.tabs.focused().id),
            ),
            folders(files),
        ),
    };

    let body = Element::tab_of("tabs of the window", stands, body)
        .zooms(|zoom| Message::Arrange(Arranging::Zoom(zoom)));

    Element::framed(Frame {
        aside: Some(Aside {
            view: sidebar::of(files),
            foot: going::at_the_side(files),
            is_a_rail,
            wide: files.by.sidebar.map(|wide| wide as f32),
            resized: Rc::new(|wide| Message::Arrange(Arranging::Sidebar(wide))),
        }),
        head: None,
        body: body.spoken(files.shown().title()),
        foot: files
            .chooser
            .as_ref()
            .map(|chooser| Element::column(choosing::foot(files, chooser))),
    })
}

fn folders(files: &Files) -> Element<Message> {
    match *files.sides() {
        [first, second] => Element::halves(Halves {
            first: half(files, first),
            second: half(files, second),
            share: files.share,
            is_stacked: false,
            shared: Rc::new(|share| Message::Side(Siding::Share(share))),
        }),
        _ => half(files, files.in_use()),
    }
}

fn half(files: &Files, id: TabId) -> Element<Message> {
    let side = Side::of(files, id);
    let note = if files.admin.helper().is_some() {
        Some(as_an_administrator())
    } else {
        files
            .shares
            .nfs_read_only_note(&files.seen[&id].listing.folder)
            .map(told_below_the_name)
    };

    Element::stacked(
        [head::of(files, side)]
            .into_iter()
            .chain(note)
            .chain([folder(files, side)])
            .collect(),
    )
}

fn as_an_administrator() -> Element<Message> {
    below_the_name(vec![
        Element::toned(words::admin_banner(), Tone::Warning),
        Element::Spread,
        Element::button(common::stop(), Message::Admin(Asking::Stop)),
    ])
}

fn told_below_the_name(note: impl Into<String>) -> Element<Message> {
    below_the_name(vec![
        Element::toned(note.into(), Tone::Warning),
        Element::Spread,
    ])
}

fn below_the_name(parts: Vec<Element<Message>>) -> Element<Message> {
    const BESIDE_THE_WORDS: f32 = 16.0;
    const AROUND: f32 = 4.0;

    Element::around(BESIDE_THE_WORDS, AROUND, Element::row(parts))
}

pub fn region_of_a_side(side: TabId) -> String {
    format!("{side:?} ")
}

fn folder(files: &Files, side: Side) -> Element<Message> {
    if files.by.arranged == Arranged::List {
        Element::stacked(vec![
            Element::around(BESIDE, 0.0, heads(files, side).framed_by_what_holds_it()),
            line_below_the_heads(),
            contents(files, side, (BESIDE, BELOW_THE_HEADS)),
        ])
    } else {
        contents(files, side, (BESIDE, ABOVE))
    }
}

fn line_below_the_heads() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.raised;

            on.fill(rect, line, 0.0);
        }),
    })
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
        sheet.switch(
            words::settings_photos_by_day(),
            words::settings_photos_by_day_about(),
            |settings| &mut settings.files.groups_photos_by_day,
        ),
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

const fn usual_width(detail: Detail, is_brief: bool) -> f32 {
    match detail {
        Detail::Size => 92.0,
        Detail::Kind => 148.0,
        Detail::Changed | Detail::Created if is_brief => 104.0,
        Detail::Changed | Detail::Created => 136.0,
        Detail::Permissions => 124.0,
        Detail::Owner => 108.0,
    }
}

fn seconds_of_today(now: &ZonedDateTime) -> Range<i64> {
    let begins = now.start_of_day();
    let ends = now.tomorrow().and_then(|then| then.start_of_day());

    match (begins, ends) {
        (Ok(begins), Ok(ends)) => begins.timestamp().as_second()..ends.timestamp().as_second(),
        _ => 0..0,
    }
}

const fn is_at_the_end(detail: Detail) -> bool {
    matches!(detail, Detail::Size | Detail::Changed | Detail::Created)
}

fn is_brief(files: &Files) -> bool {
    files.is_narrow() || files.the_other().is_some()
}

fn columns_shown(files: &Files, side: Side) -> Vec<(Stands, f32)> {
    const LEAST_OF_A_NAME: f32 = 220.0;
    const GIVES_WAY: [Detail; 5] = [
        Detail::Kind,
        Detail::Created,
        Detail::Permissions,
        Detail::Owner,
        Detail::Changed,
    ];

    let by = &files.by;
    let is_brief = is_brief(files);
    let text = files.text.max(1.0);
    let is_found = files.seen[&side.id].search.is_some();

    let mut columns: Vec<(Stands, f32)> = DETAILS
        .into_iter()
        .filter(|(_, detail, _)| by.columns.contains(detail))
        .filter(|(_, detail, _)| !is_found || *detail != Detail::Kind)
        .map(|(_, detail, _)| {
            let wide = by
                .column_widths
                .get(&detail)
                .map_or_else(|| usual_width(detail, is_brief) * text, |wide| *wide as f32);

            (Stands::For(detail), wide)
        })
        .collect();

    if is_found {
        let after = columns
            .iter()
            .position(|(stands, _)| *stands == Stands::For(Detail::Size))
            .map_or(0, |at| at + 1);

        let wide = if is_brief {
            FOLDER_IN_BRIEF
        } else {
            FOLDER_WIDE
        };

        columns.insert(after, (Stands::WhereItLies, wide * text));
    }

    let room = files.room_of_a_page() / if side.is_one_of_two { 2.0 } else { 1.0 };
    let fits = |columns: &[(Stands, f32)]| {
        columns.iter().map(|(_, wide)| wide).sum::<f32>() + LEAST_OF_A_NAME * text <= room
    };

    for detail in GIVES_WAY {
        if fits(&columns) {
            break;
        }

        columns.retain(|(stands, _)| *stands != Stands::For(detail));
    }

    columns
}

fn heads(files: &Files, side: Side) -> Element<Message> {
    let seen = &files.seen[&side.id];
    let by = files.by_for(seen.path());
    let menu = menu_from(files, side, menus::of_the_columns);

    let search = seen.search.as_ref();
    let by_folder = search.and_then(|search| search.by_folder);
    let (total, total_tone) = total_of(seen);
    let (name, by_name) = SORTED[0];

    let plain = |text: &str| Head {
        text: text.to_owned(),
        wide: None,
        is_at_the_end: false,
        is_falling: None,
        inset: 0.0,
        total: None,
        total_tone: Tone::Plain,
        means: side.says(Message::SortByFolder),
        resized: None,
        menu: Some(Rc::clone(&menu)),
    };
    let falls = |sorted| (by.sorted == sorted && by_folder.is_none()).then_some(by.is_falling);
    let sorts = |sorted| side.says(Message::Arrange(Arranging::By(sorted)));

    let details = columns_shown(files, side)
        .into_iter()
        .filter_map(|(stands, wide)| {
            let Stands::For(detail) = stands else {
                return Some(Head {
                    wide: Some(wide),
                    is_falling: by_folder,
                    ..plain(words::column_folder())
                });
            };
            let (text, _, sorted) = DETAILS.iter().find(|(_, known, _)| *known == detail)?;

            Some(Head {
                wide: Some(wide),
                is_at_the_end: is_at_the_end(detail),
                is_falling: falls(*sorted),
                total: (detail == Detail::Size && !side.is_one_of_two).then(|| total.clone()),
                total_tone,
                means: sorts(*sorted),
                resized: Some(Rc::new(move |wide| {
                    Message::Arrange(Arranging::ColumnWide(detail, wide))
                })),
                ..plain(text())
            })
        });

    Element::Heads(
        std::iter::once(Head {
            is_falling: falls(by_name),
            inset: if seen.unfolds() {
                INSET_OF_A_FOLDER
            } else {
                0.0
            },
            means: sorts(by_name),
            ..plain(name())
        })
        .chain(details)
        .collect(),
    )
}

fn total_of(seen: &Seen) -> (String, Tone) {
    let of_files: Vec<u64> = seen
        .listing
        .chosen_entries()
        .filter(|entry| !entry.is_folder)
        .map(|entry| entry.size)
        .collect();

    if of_files.is_empty() {
        let told = match seen.listing.size {
            0 => String::new(),
            whole => sized(whole),
        };

        (told, Tone::Plain)
    } else {
        (sized(of_files.iter().sum()), Tone::Accent)
    }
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
    const AROUND_A_ROW: f32 = 14.0;
    const AROUND: f32 = 22.0;
    const TWO_LINES: f32 = 36.0;
    const ABOVE_THE_WORDS: f32 = 50.0;
    const TALLER_THAN_AN_ICON: f32 = 1.8;
    const BESIDE_AN_ALBUM: f32 = 16.0;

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
    let album = seen
        .listing
        .days
        .as_ref()
        .map(|days| files.album_of(days, (large as f32 * TALLER_THAN_AN_ICON).round()));

    let text = files.text.max(1.0);
    let (wide, tall) = match files.by.arranged {
        Arranged::Grid => (
            Some((large as f32 * 1.5).max(100.0 * text)),
            large as f32 + AROUND + TWO_LINES * text,
        ),
        Arranged::List => (None, (large as f32 + AROUND_A_ROW) * text),
    };

    let now = ZonedDateTime::now();
    let shown = Rc::new(Shown {
        side,
        listing: seen.listing.clone(),
        pictures: Rc::clone(&files.pictures),
        places: Rc::clone(&files.places),
        by,
        menu,
        today: seconds_of_today(&now),
        now,
        dates: files.dates,
        cut: Rc::clone(&files.doing.cut),
        counts: (!seen.listing.folder.is_far_away).then(|| Rc::clone(&files.counts)),
        columns: columns_shown(files, side),
        is_brief: is_brief(files),
        unfolds: seen.unfolds(),
        just_unfolded: seen.just_unfolded(),
        album: album.clone(),
        named,
    });
    let carried = Rc::clone(&shown);
    let listing = seen.listing.clone();
    let cells = (files.by.arranged == Arranged::List).then(|| {
        Arc::new(FileCells {
            listing: seen.listing.clone(),
            columns: shown.columns.iter().map(|(stands, _)| *stands).collect(),
            dates: files.dates,
            now: shown.now.clone(),
            is_brief: shown.is_brief,
            unfolds: shown.unfolds,
        }) as Arc<dyn TableCells>
    });

    let many = Many {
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
    };
    let (beside, above) = if album.is_some() {
        (BESIDE_AN_ALBUM, 0.0)
    } else {
        (beside, above)
    };
    let many = match album {
        Some(album) => Element::Album(album, many),
        None => Element::Many(many),
    };
    let many = match cells {
        Some(cells) => many.with_cells(cells),
        None => many,
    }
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
    pub fn of(files: &Files, id: TabId) -> Self {
        Self {
            id,
            is_in_use: files.in_use() == id,
            is_one_of_two: files.the_other().is_some(),
        }
    }

    pub fn says(self, message: Message) -> Message {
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
            Arranged::Grid if self.album.is_some() => self.photo_of(place, entry, tone),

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
                icon: bare,
                picture: self.picture_of(entry, side),
                side: side as f32,
                text: written,
                tone,
                after: None,
                ends_with: None,
                columns: self.columns_of(place, entry),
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
        let shown = if self.unfolds {
            Element::branching(self.branch_of(place, entry), shown)
        } else {
            shown
        };
        let shown = if self.unfolds && self.listing.is_inside(place) {
            let key = format!("unfolded {}", entry.name.display());

            if self.has_just_come(entry) {
                Element::uncovered(key, shown)
            } else {
                Element::turning(key, shown)
            }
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

    fn has_just_come(&self, entry: &Entry) -> bool {
        self.just_unfolded.as_ref().is_some_and(|folder| {
            Path::new(&entry.name)
                .ancestors()
                .skip(1)
                .any(|above| above == folder)
        })
    }

    fn branch_of(&self, place: usize, entry: &Entry) -> Branch<Message> {
        let is_unfolded = entry.is_folder && self.listing.inside.holds(&entry.name);

        Branch {
            name: entry.shown.clone(),
            depth: self.listing.depth_of(place),
            parent: self.listing.parent_of(place),
            unfolds: entry.is_folder.then(|| {
                let name = entry.name.clone();
                let means = if is_unfolded {
                    Message::Fold(name)
                } else {
                    Message::Unfold(name)
                };

                (is_unfolded, self.side.says(means))
            }),
            tick: None,
        }
    }

    fn photo_of(&self, place: usize, entry: &Entry, tone: Tone) -> Element<Message> {
        const LARGEST_SIDE: u32 = 128;
        const SIDE_OF_A_SIGN: u32 = 48;

        let days = self.listing.days.as_ref();
        let shape = days
            .and_then(|days| days.shapes.get(place))
            .copied()
            .unwrap_or(1.0);
        let taken = days.and_then(|days| days.moments.get(place));

        let tall = self.album.as_ref().map_or(1.0, |album| album.tall);
        let longest = (tall * 1.2 * shape.max(1.0)).ceil() as u32;
        let picture = self.preview_of(entry, longest.next_multiple_of(LARGEST_SIDE));
        let is_awaited = picture.is_none() && Source::of(&entry.kind) == Some(Source::Itself);

        Element::Photo(Box::new(Photo {
            name: entry.shown.clone(),
            about: taken
                .filter(|_| !entry.is_folder)
                .map(|taken| self.dates.time(taken.time()))
                .unwrap_or_default(),
            picture,
            stands_for: (!is_awaited)
                .then(|| self.sign_of(entry, SIDE_OF_A_SIGN))
                .flatten(),
            icon: if entry.is_folder {
                Icon::Folder
            } else if is_awaited {
                Icon::Image
            } else {
                Icon::File
            },
            tone,
            is_chosen: self.listing.chosen.holds(place),
            is_always_named: false,
            menu: Some(Rc::clone(&self.menu)),
            flies: None,
        }))
    }

    fn columns_of(&self, place: usize, entry: &Entry) -> Vec<Column> {
        self.columns
            .iter()
            .map(|(stands, wide)| match stands {
                Stands::WhereItLies => Column {
                    text: self.lies_below(entry),
                    tone: Tone::Faint,
                    wide: *wide,
                    is_at_the_end: false,
                },

                Stands::For(detail) => Column {
                    text: self.told_of(place, entry, *detail),
                    tone: self.tone_of(entry, *detail),
                    wide: *wide,
                    is_at_the_end: is_at_the_end(*detail),
                },
            })
            .collect()
    }

    fn lies_below(&self, entry: &Entry) -> String {
        const BETWEEN: &str = " \u{203a} ";

        let parts = Path::new(&entry.name)
            .parent()
            .into_iter()
            .flat_map(Path::components)
            .map(|part| part.as_os_str().to_string_lossy().into_owned());

        std::iter::once(self.listing.folder.title())
            .chain(parts)
            .collect::<Vec<_>>()
            .join(BETWEEN)
    }

    fn tone_of(&self, entry: &Entry, detail: Detail) -> Tone {
        let second = match detail {
            Detail::Size if !entry.is_folder => return Tone::Plain,
            Detail::Changed => Some(entry.changed),
            Detail::Created => entry.created,
            _ => None,
        };

        if second.is_some_and(|second| self.today.contains(&second)) {
            Tone::Plain
        } else {
            Tone::Faint
        }
    }

    fn told_of(&self, place: usize, entry: &Entry, detail: Detail) -> String {
        let home = self
            .listing
            .home_of(place)
            .map_or(&*self.listing.folder, |(home, _)| home);
        let dated = if self.is_brief { briefly } else { when };

        match detail {
            Detail::Changed | Detail::Permissions | Detail::Owner if entry.has_no_details() => {
                String::new()
            }

            Detail::Size if entry.is_broken => String::new(),
            Detail::Size if entry.is_folder => self.count_of(entry),
            Detail::Size => sized(entry.size),

            Detail::Kind => {
                let kind = home.kind_of(entry);

                match (entry.is_broken, entry.is_link) {
                    (true, _) => words::kind_broken_link().to_owned(),
                    (false, true) => words::kind_link_to(mid_sentence(kind)),
                    (false, false) => kind.to_owned(),
                }
            }

            Detail::Changed => dated(entry.changed, &self.now, &self.dates),
            Detail::Created => entry
                .created
                .map(|created| dated(created, &self.now, &self.dates))
                .unwrap_or_default(),
            Detail::Permissions if entry.is_broken => String::new(),

            Detail::Permissions => {
                let mut told = spelled(entry.mode);

                told.truncate(told.find(',').unwrap_or(told.len()));
                told
            }

            Detail::Owner if entry.is_broken => String::new(),
            Detail::Owner => home.owners.of(entry.owner),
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
        self.preview_of(entry, side)
            .or_else(|| self.sign_of(entry, side))
    }

    fn preview_of(&self, entry: &Entry, side: u32) -> Option<Picture> {
        const SMALLEST: u32 = 128;

        let from = Source::of(&entry.kind).filter(|_| self.by.shows_previews)?;

        self.pictures.of(Wanted::Preview {
            path: self.listing.folder.path.join(&entry.name),
            changed: entry.changed,
            side: (side * FINER).max(SMALLEST),
            from,
        })
    }

    fn sign_of(&self, entry: &Entry, side: u32) -> Option<Picture> {
        let of_its_own = entry
            .is_folder
            .then(|| {
                self.places
                    .icon_of(&self.listing.folder.path.join(&entry.name))
            })
            .flatten();

        icon(&self.pictures, of_its_own.unwrap_or(&entry.kind), side)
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

fn heading(name: &str) -> Element<Message> {
    const BESIDE: f32 = 11.0;
    const ABOVE: f32 = 2.0;

    Element::around(BESIDE, ABOVE, Element::label(name))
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

#[derive(Debug)]
struct FileCells {
    listing: Listing,
    columns: Vec<Stands>,
    dates: Dates,
    now: ZonedDateTime,
    is_brief: bool,
    unfolds: bool,
}

impl TableCells for FileCells {
    fn cell_text(&self, row: usize, column: usize) -> Option<String> {
        let entry = self.listing.entry(row)?;

        if column == 0 {
            return Some(entry.shown.clone());
        }

        let stands = *self.columns.get(column - 1)?;

        Some(match stands {
            Stands::WhereItLies => {
                const BETWEEN: &str = " \u{203a} ";

                let parts = Path::new(&entry.name)
                    .parent()
                    .into_iter()
                    .flat_map(Path::components)
                    .map(|part| part.as_os_str().to_string_lossy().into_owned());

                std::iter::once(self.listing.folder.title())
                    .chain(parts)
                    .collect::<Vec<_>>()
                    .join(BETWEEN)
            }

            Stands::For(detail) => {
                let home = self
                    .listing
                    .home_of(row)
                    .map_or(&*self.listing.folder, |(home, _)| home);
                let dated = if self.is_brief { briefly } else { when };

                match detail {
                    Detail::Changed | Detail::Permissions | Detail::Owner
                        if entry.has_no_details() =>
                    {
                        String::new()
                    }

                    Detail::Size if entry.is_broken || entry.is_folder => String::new(),
                    Detail::Size => sized(entry.size),

                    Detail::Kind => {
                        let kind = home.kind_of(entry);

                        match (entry.is_broken, entry.is_link) {
                            (true, _) => words::kind_broken_link().to_owned(),
                            (false, true) => words::kind_link_to(mid_sentence(kind)),
                            (false, false) => kind.to_owned(),
                        }
                    }

                    Detail::Changed => dated(entry.changed, &self.now, &self.dates),
                    Detail::Created => entry
                        .created
                        .map(|created| dated(created, &self.now, &self.dates))
                        .unwrap_or_default(),
                    Detail::Permissions if entry.is_broken => String::new(),

                    Detail::Permissions => {
                        let mut told = spelled(entry.mode);

                        told.truncate(told.find(',').unwrap_or(told.len()));
                        told
                    }

                    Detail::Owner if entry.is_broken => String::new(),
                    Detail::Owner => home.owners.of(entry.owner),
                }
            }
        })
    }

    fn row_is_expandable(&self, row: usize) -> bool {
        self.unfolds && self.listing.entry(row).is_some_and(|entry| entry.is_folder)
    }

    fn row_is_expanded(&self, row: usize) -> bool {
        self.unfolds
            && self
                .listing
                .entry(row)
                .is_some_and(|entry| entry.is_folder && self.listing.inside.holds(&entry.name))
    }

    fn row_level(&self, row: usize) -> Option<u8> {
        self.unfolds
            .then(|| u8::try_from(self.listing.depth_of(row) + 1).ok())
            .flatten()
    }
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
    use vde_core::{Pixels, Size};

    use super::in_a_square;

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
}
