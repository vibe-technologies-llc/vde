use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use vde_core::Chord;
use vde_phones_client::{Device, DeviceKey, DeviceKind};
use vde_programs::{FOLDER, Kinds, Openers};
use vde_shares::{Joined, Neighbour};
use vde_status::{Drive, Make};
use vde_toolkit::{
    OwnAsked, Pick,
    config::{self, Arranged, Detail, InTheMenu, Sorted},
    widgets::{Entry, Icon, TabId},
};
use vde_words::common;
use vde_work::{Way, Work, is_a_first_part};

use crate::{
    beside::Siding,
    doing::{Deed, Naming},
    drive::{Said, Subject},
    files::{Arranging, Files, Message},
    keys,
    packing::{Packs, is_an_archive},
    places::Places,
    plugged::{self, Plug},
    renaming::Renames,
    seen::Listing,
    shares::{Net, is_let_go_here},
    words,
};

pub type Menu = Vec<Vec<Entry<Message>>>;

#[derive(Clone)]
pub struct Around {
    listing: Listing,
    by: config::Files,
    openers: Arc<Openers>,
    mimes: Arc<Kinds>,
    places: Rc<Places>,
    devices: Arc<Vec<Device>>,
    is_on_its_own: bool,
    is_found: bool,
    has_another: bool,
}

type Label = fn() -> &'static str;

pub const SORTED: [(Label, Sorted); 5] = [
    (words::sort_name, Sorted::Name),
    (words::sort_size, Sorted::Size),
    (words::sort_kind, Sorted::Kind),
    (words::sort_changed, Sorted::Changed),
    (words::sort_created, Sorted::Created),
];

pub const DETAILS: [(Label, Detail, Sorted); 6] = [
    (words::sort_size, Detail::Size, Sorted::Size),
    (words::sort_kind, Detail::Kind, Sorted::Kind),
    (words::sort_changed, Detail::Changed, Sorted::Changed),
    (words::sort_created, Detail::Created, Sorted::Created),
    (
        words::detail_permissions,
        Detail::Permissions,
        Sorted::Permissions,
    ),
    (words::detail_owner, Detail::Owner, Sorted::Owner),
];

trait Keyed {
    fn on(self, chord: Chord) -> Self;
}

impl Around {
    pub fn of(files: &Files, side: TabId) -> Self {
        let seen = &files.seen[&side];

        Self {
            listing: seen.listing.clone(),
            by: files.by_for(seen.path()),
            is_on_its_own: files.orders.of(seen.path()).is_some(),
            is_found: seen.search.is_some(),
            has_another: files.the_other().is_some(),
            openers: Arc::clone(&files.openers),
            mimes: Arc::clone(&files.mimes),
            places: Rc::clone(&files.places),
            devices: Arc::clone(&files.devices),
        }
    }

    fn offers(&self, part: InTheMenu) -> bool {
        self.by.menu.contains(&part)
    }
}

impl Keyed for Entry<Message> {
    fn on(self, chord: Chord) -> Self {
        Self {
            chords: vec![chord.to_string()],
            ..self
        }
    }
}

pub fn of_what_is_chosen(files: &Around) -> Menu {
    let paths = files.listing.chosen_paths();
    let folder = match paths.as_slice() {
        [path] if files.listing.kind_of(path, &files.mimes) == FOLDER => Some(path.clone()),
        _ => None,
    };
    let first = files.listing.chosen.items().next().unwrap_or_default();
    let mut opened = vec![
        entry(
            Icon::Open,
            common::open(),
            Message::Picked(Pick::Open(first)),
        )
        .on(keys::OPEN),
    ];

    if let Some(folder) = &folder {
        opened.push(entry(
            Icon::Plus,
            words::menu_open_in_new_tab(),
            Message::GoInATab(folder.clone()),
        ));
        opened.extend(
            files
                .offers(InTheMenu::OpenBeside)
                .then(|| beside(folder.clone())),
        );
        opened.extend(
            files
                .offers(InTheMenu::Terminal)
                .then(|| terminal_in(folder.clone())),
        );
        opened.extend(
            files
                .offers(InTheMenu::WhatFillsIt)
                .then(|| what_fills_it(folder.clone())),
        );
    }

    let is_known_by_a_program = paths.first().is_some_and(|first| {
        let kind = files.listing.kind_of(first, &files.mimes);

        !files.openers.of(&kind, &files.mimes).is_empty()
    });
    let (sign, others) = if is_known_by_a_program {
        (Icon::Right, Message::OfferPrograms)
    } else {
        (Icon::Search, Message::ChooseAProgram(paths.clone()))
    };

    opened.push(entry(sign, words::menu_open_with_more(), others));

    let does = |icon, text: &str, deed| entry(icon, text, Message::Do(deed));

    if let [path] = paths.as_slice()
        && files.is_found
    {
        opened.push(entry(
            Icon::Folder,
            words::menu_show_in_folder(),
            Message::ShowInItsFolder(path.clone()),
        ));
    }

    if files.listing.folder.is_a_bin() {
        return vec![
            vec![does(
                Icon::Undo,
                words::menu_put_back(),
                Deed::Start(Work::PutBack(paths)),
            )],
            vec![
                does(
                    Icon::Trash,
                    words::menu_delete_for_good_more(),
                    Deed::Delete,
                )
                .on(keys::DELETE),
            ],
        ];
    }

    let mut changed = vec![
        does(Icon::Scissors, common::cut(), Deed::Take(true)).on(keys::CUT),
        does(Icon::Copy, common::copy(), Deed::Take(false)).on(keys::COPY),
    ];

    let renamed = match paths.as_slice() {
        [path] => does(
            Icon::Pencil,
            words::menu_rename_more(),
            Deed::Name(Naming::Anew(path.clone())),
        ),
        _ => does(
            Icon::Pencil,
            words::menu_rename_all_more(),
            Deed::NameAll(Renames::Begin),
        ),
    };

    changed.extend([
        renamed.on(keys::RENAME),
        does(Icon::Trash, words::menu_move_to_bin(), Deed::ThrowAway).on(keys::THROW_AWAY),
    ]);

    if files.has_another {
        let brings = |icon, text: &str, way| entry(icon, text, Message::Side(Siding::Bring(way)));

        changed.extend([
            brings(Icon::Copy, words::side_copy(), Way::Copy),
            brings(Icon::Arrow, words::side_move(), Way::Move),
        ]);
    }

    let mut packed = Vec::new();

    if files.listing.chosen_entries().all(|entry| {
        let is_one = is_an_archive(&entry.kind) || is_a_first_part(&entry.name);

        !entry.is_folder && is_one
    }) {
        if let [archive] = paths.as_slice() {
            packed.push(entry(
                Icon::Eye,
                words::menu_look_inside(),
                Message::Packs(Packs::LookInside(archive.clone())),
            ));
        }

        packed.extend([
            entry(
                Icon::FolderOpen,
                words::menu_unpack_here(),
                Message::Packs(Packs::Unpack(paths.clone())),
            ),
            entry(
                Icon::Folder,
                words::menu_unpack_to_more(),
                Message::Packs(Packs::UnpackTo(paths.clone())),
            ),
        ]);
    }

    packed.extend(files.offers(InTheMenu::Pack).then(|| {
        entry(
            Icon::File,
            words::menu_pack_more(),
            Message::Packs(Packs::Begin(paths.clone())),
        )
    }));

    let send_to = send_to_entries(files, &paths);

    let told_about = paths.clone();
    let copy_paths = words::menu_copy_paths(paths.len() as u64);
    let mut kept: Vec<Entry<Message>> = files
        .offers(InTheMenu::CopyThePath)
        .then(|| entry(Icon::Copy, &copy_paths, Message::CopyThePaths(paths)))
        .into_iter()
        .collect();

    let about = does(
        Icon::Info,
        words::menu_properties(),
        Deed::TellAbout(told_about),
    )
    .on(keys::PROPERTIES);

    kept.extend(
        folder
            .filter(|_| files.offers(InTheMenu::Favourite))
            .map(|folder| favourite(files, folder)),
    );

    with_something_in_each([opened, changed, packed, send_to, kept, vec![about]])
}

pub fn of_the_folder(files: &Around) -> Menu {
    let by = &files.by;
    let path = files.listing.folder.path.clone();

    let made = if files.listing.folder.is_a_bin() {
        vec![entry(
            Icon::Trash,
            words::menu_empty_bin_more(),
            Message::Do(Deed::EmptyTheBin),
        )]
    } else {
        let named = [
            (
                InTheMenu::NewFolder,
                Icon::Folder,
                words::menu_new_folder_more(),
                Naming::AFolder,
            ),
            (
                InTheMenu::NewFile,
                Icon::File,
                words::menu_new_file_more(),
                Naming::AFile,
            ),
        ];

        named
            .into_iter()
            .filter(|(part, ..)| files.offers(*part))
            .map(|(_, icon, text, naming)| entry(icon, text, Message::Do(Deed::Name(naming))))
            .chain([entry(Icon::Paste, common::paste(), Message::Do(Deed::Paste)).on(keys::PASTE)])
            .collect()
    };

    let has_a_terminal =
        !files.listing.folder.is_a_bin() && path != Path::new(plugged::THIS_COMPUTER);
    let copied = entry(
        Icon::Copy,
        words::menu_copy_folder_path(),
        Message::CopyThePaths(vec![path.clone()]),
    );

    let about_the_folder = [
        (
            InTheMenu::NewTab,
            entry(Icon::Plus, words::menu_new_tab(), Message::NewTab).on(keys::NEW_TAB),
        ),
        (InTheMenu::Terminal, terminal_in(path.clone())),
        (InTheMenu::WhatFillsIt, what_fills_it(path.clone())),
        (InTheMenu::CopyThePath, copied),
        (InTheMenu::Favourite, favourite(files, path.clone())),
    ]
    .into_iter()
    .filter(|(part, _)| files.offers(*part))
    .filter(|(part, _)| {
        has_a_terminal || !matches!(part, InTheMenu::Terminal | InTheMenu::WhatFillsIt)
    })
    .map(|(_, entry)| entry)
    .collect();

    let sorting = [
        (
            InTheMenu::Sorting,
            entry(
                Icon::Right,
                words::menu_sort_by_more(),
                Message::OfferSorting,
            ),
        ),
        (
            InTheMenu::Hidden,
            checked(
                by.shows_hidden,
                words::menu_show_hidden(),
                Arranging::Hidden(!by.shows_hidden),
            )
            .on(keys::HIDDEN),
        ),
    ]
    .into_iter()
    .filter(|(part, _)| files.offers(*part))
    .map(|(_, entry)| entry)
    .collect();
    let look = if files.offers(InTheMenu::Look) {
        vec![
            checked(
                by.arranged == Arranged::Grid,
                words::menu_icons(),
                Arranging::As(Arranged::Grid),
            )
            .on(keys::ICONS),
            checked(
                by.arranged == Arranged::List,
                words::menu_list(),
                Arranging::As(Arranged::List),
            )
            .on(keys::LIST),
        ]
    } else {
        Vec::new()
    };
    let about = entry(
        Icon::Info,
        words::menu_properties(),
        Message::Do(Deed::TellAbout(vec![path])),
    );

    with_something_in_each([made, about_the_folder, sorting, look, vec![about]])
}

pub fn of_everything_else(files: &Around) -> Menu {
    let by = &files.by;
    let made = if files.listing.folder.is_a_bin() || files.is_found {
        Vec::new()
    } else {
        vec![
            entry(
                Icon::File,
                words::menu_new_file_more(),
                Message::Do(Deed::Name(Naming::AFile)),
            ),
            entry(Icon::Paste, common::paste(), Message::Do(Deed::Paste)).on(keys::PASTE),
        ]
    };
    let goes_up = files
        .listing
        .folder
        .path
        .parent()
        .map(|_| entry(Icon::Above, words::command_go_above(), Message::Up).on(keys::ABOVE))
        .into_iter()
        .collect();
    let shown = vec![
        entry(
            Icon::Right,
            words::menu_sort_by_more(),
            Message::OfferSorting,
        ),
        checked(
            by.shows_hidden,
            words::menu_show_hidden(),
            Arranging::Hidden(!by.shows_hidden),
        )
        .on(keys::HIDDEN),
        checked(
            by.arranged == Arranged::Grid && by.groups_photos_by_day,
            words::settings_photos_by_day(),
            Arranging::PhotosByDay(!by.groups_photos_by_day),
        ),
    ];

    with_something_in_each([
        goes_up,
        made,
        shown,
        vec![entry(
            Icon::Settings,
            common::settings(),
            OwnAsked::Open.into(),
        )],
    ])
}

pub fn of_what_is_beside(menu: Menu, key: String) -> Menu {
    let edits = vec![
        entry(
            Icon::EyeShut,
            words::side_hide(),
            Message::Arrange(Arranging::OffTheSide(key)),
        ),
        entry(Icon::Edit, words::side_edit_more(), OwnAsked::Open.into()),
    ];

    menu.into_iter().chain([edits]).collect()
}

pub fn of_programs(files: &Around) -> Menu {
    const PROGRAMS: usize = 8;

    let paths = files.listing.chosen_paths();
    let Some(first) = paths.first() else {
        return Vec::new();
    };
    let kind = files.listing.kind_of(first, &files.mimes);

    let programs = files
        .openers
        .of(&kind, &files.mimes)
        .iter()
        .take(PROGRAMS)
        .map(|program| {
            entry(
                Icon::Arrow,
                &program.name,
                Message::OpenWith(program.id.clone(), paths.clone()),
            )
        })
        .collect();
    let another = entry(
        Icon::Search,
        words::menu_another_program_more(),
        Message::ChooseAProgram(paths.clone()),
    );

    vec![programs, vec![another]]
}

pub fn of_sorting(files: &Around) -> Menu {
    let by = &files.by;

    vec![
        SORTED
            .into_iter()
            .map(|(name, sorted)| checked(by.sorted == sorted, name(), Arranging::By(sorted)))
            .collect(),
        vec![
            checked(
                by.is_falling,
                words::menu_other_way_around(),
                Arranging::Falling(!by.is_falling),
            ),
            checked(
                by.puts_folders_first,
                words::menu_folders_first(),
                Arranging::FoldersFirst(!by.puts_folders_first),
            ),
            checked(
                by.puts_hidden_last,
                words::menu_hidden_last(),
                Arranging::HiddenLast(!by.puts_hidden_last),
            ),
            checked(
                files.is_on_its_own,
                words::menu_sort_own(),
                Arranging::OnItsOwn(!files.is_on_its_own),
            ),
        ],
    ]
}

pub fn of_the_columns(files: &Around) -> Menu {
    let columns = DETAILS
        .into_iter()
        .map(|(name, detail, _)| {
            let is_shown = files.by.columns.contains(&detail);

            checked(is_shown, name(), Arranging::Column(detail, !is_shown))
        })
        .collect();

    vec![columns]
}

pub fn of_this_computer() -> Menu {
    let mut menu = of_a_place(PathBuf::from(plugged::THIS_COMPUTER), false);

    menu.push(vec![properties_of(Subject::ThisComputer)]);
    menu
}

pub fn of_a_place(path: PathBuf, is_a_favourite: bool) -> Menu {
    let opened = vec![
        entry(Icon::Open, common::open(), Message::Go(path.clone())),
        entry(
            Icon::Plus,
            words::menu_open_in_new_tab(),
            Message::GoInATab(path.clone()),
        ),
        beside(path.clone()),
    ];
    let kept = is_a_favourite.then(|| {
        vec![entry(
            Icon::Close,
            words::menu_remove_favourite(),
            Message::Keep(path, false),
        )]
    });

    std::iter::once(opened).chain(kept).collect()
}

pub fn of_the_bin(path: PathBuf, is_full: bool) -> Menu {
    let emptied = is_full.then(|| {
        vec![entry(
            Icon::Trash,
            words::menu_empty_bin_more(),
            Message::Do(Deed::EmptyTheBin),
        )]
    });

    of_a_place(path, false).into_iter().chain(emptied).collect()
}

pub fn of_a_drive(drive: &Drive) -> Menu {
    let plug = |icon, text: &str, plug| entry(icon, text, Message::Plug(plug));
    let mut opened = vec![plug(Icon::Open, common::open(), Plug::Open(drive.clone()))];

    if let Some(at) = &drive.at {
        opened.extend([
            entry(
                Icon::Plus,
                words::menu_open_in_new_tab(),
                Message::GoInATab(at.clone()),
            ),
            beside(at.clone()),
            what_fills_it(at.clone()),
        ]);
    }

    let let_go = drive.can_be_let_go().then(|| {
        vec![plug(
            Icon::Eject,
            if drive.make == Make::BuiltIn {
                words::drive_let_it_go()
            } else {
                words::drive_take_out_safely()
            },
            Plug::LetGo(drive.clone()),
        )]
    });

    std::iter::once(opened)
        .chain(let_go)
        .chain([vec![properties_of(Subject::Drive(Box::new(drive.clone())))]])
        .collect()
}

pub fn of_a_neighbour(neighbour: &Neighbour) -> Menu {
    let mut entries = Vec::new();

    if neighbour.shares
        && let Some(address) = neighbour.nfs_address()
    {
        entries.push(entry(
            Icon::Network,
            words::share_over_nfs(),
            Message::Net(Net::Visit(address)),
        ));
    }

    if let Some(computer) = neighbour.computer() {
        entries.push(entry(
            Icon::Network,
            words::computer_over_ssh(),
            Message::Net(Net::Reach(computer)),
        ));
    }

    if entries.is_empty() {
        Vec::new()
    } else {
        vec![entries]
    }
}

pub fn of_a_share(share: &Joined) -> Menu {
    let at = share.at().to_path_buf();
    let opened = vec![
        entry(Icon::Open, common::open(), Message::Go(at.clone())),
        entry(
            Icon::Plus,
            words::menu_open_in_new_tab(),
            Message::GoInATab(at.clone()),
        ),
        beside(at.clone()),
    ];
    let let_go = is_let_go_here(share).then(|| {
        vec![entry(
            Icon::Eject,
            words::drive_let_it_go(),
            Message::Net(Net::LetGo(at)),
        )]
    });

    std::iter::once(opened).chain(let_go).collect()
}

pub fn of_a_phone(device: DeviceKey, mounted_at: Option<PathBuf>) -> Menu {
    match mounted_at {
        Some(at) => vec![
            vec![
                entry(Icon::Open, common::open(), Message::Go(at.clone())),
                entry(
                    Icon::Plus,
                    words::menu_open_in_new_tab(),
                    Message::GoInATab(at.clone()),
                ),
                beside(at.clone()),
            ],
            vec![entry(
                Icon::Eject,
                words::drive_let_it_go(),
                Message::Net(Net::LetGo(at)),
            )],
        ],

        None => vec![vec![entry(
            Icon::Open,
            common::open(),
            Message::Net(Net::ReachPhone(device)),
        )]],
    }
}

fn with_something_in_each(groups: impl IntoIterator<Item = Vec<Entry<Message>>>) -> Menu {
    groups
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
}

fn checked(is_so: bool, text: &str, arranging: Arranging) -> Entry<Message> {
    let icon = if is_so { Icon::Check } else { Icon::Blank };

    entry(icon, text, Message::Arrange(arranging))
}

fn properties_of(subject: Subject) -> Entry<Message> {
    entry(
        Icon::Info,
        words::menu_properties(),
        Message::Drive(Said::About(subject)),
    )
}

fn beside(folder: PathBuf) -> Entry<Message> {
    entry(
        Icon::Halves,
        words::side_open_here(),
        Message::Side(Siding::Open(folder)),
    )
}

fn terminal_in(folder: PathBuf) -> Entry<Message> {
    entry(
        Icon::Terminal,
        words::menu_open_a_terminal(),
        Message::OpenATerminal(folder),
    )
}

fn what_fills_it(folder: PathBuf) -> Entry<Message> {
    entry(
        Icon::Look,
        words::menu_what_fills_it(),
        Message::OpenSpace(folder),
    )
}

fn favourite(files: &Around, folder: PathBuf) -> Entry<Message> {
    let is_kept = files.places.is_a_favourite(&folder);
    let (icon, text) = if is_kept {
        (Icon::Close, words::menu_remove_favourite())
    } else {
        (Icon::Heart, words::menu_add_favourite())
    };

    entry(icon, text, Message::Keep(folder, !is_kept))
}

fn send_to_entries(files: &Around, paths: &[PathBuf]) -> Vec<Entry<Message>> {
    if paths.is_empty() || files.devices.is_empty() {
        return Vec::new();
    }

    let mut ordered: Vec<&Device> = files.devices.iter().collect();

    ordered.sort_by(|left, right| {
        right
            .is_near
            .cmp(&left.is_near)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.key.cmp(&right.key))
    });

    ordered
        .into_iter()
        .map(|device| {
            let name = clean_device_name(&device.name);
            let label = if device.is_near {
                words::menu_send_to(&name)
            } else {
                words::menu_send_to_away(&name)
            };
            let icon = match device.kind {
                DeviceKind::Computer | DeviceKind::Laptop => Icon::Screen,
                DeviceKind::Phone | DeviceKind::Tablet | DeviceKind::Unknown => Icon::Phone,
            };

            entry(
                icon,
                &label,
                Message::SendToDevice(device.key, paths.to_vec()),
            )
        })
        .collect()
}

pub(crate) fn clean_device_name(raw: &str) -> String {
    const LONGEST: usize = 40;

    let mut out = String::new();
    let mut was_space = true;

    for letter in raw.chars() {
        if matches!(
            letter,
            '\u{061c}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
        ) {
            continue;
        }

        if letter.is_whitespace() {
            if !was_space {
                out.push(' ');
                was_space = true;
            }

            continue;
        }

        if letter.is_control() {
            continue;
        }

        out.push(letter);
        was_space = false;
    }

    let trimmed = out.trim();

    match trimmed.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", trimmed[..end].trim_end()),
        None => trimmed.to_owned(),
    }
}

fn entry(icon: Icon, text: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, sync::Arc};

    use vde_toolkit::{
        config::{Detail, InTheMenu},
        widgets::Icon,
    };

    use super::{Around, Menu, of_sorting, of_the_columns, of_the_folder, of_this_computer};
    use crate::files::Files;

    #[test]
    fn a_folder_offers_a_terminal_and_the_computer_itself_does_not() {
        let offers_a_terminal = |path: &str| {
            let files = Files::new(PathBuf::from(path));
            let mut around = Around::of(&files, files.in_use());

            Arc::make_mut(&mut around.listing.folder).path = PathBuf::from(path);

            of_the_folder(&around)
                .iter()
                .flatten()
                .any(|entry| entry.icon == Icon::Terminal)
        };

        assert!(offers_a_terminal("/tmp"));
        assert!(!offers_a_terminal(crate::plugged::THIS_COMPUTER));
    }

    fn told(menu: &Menu) -> Vec<(&str, bool)> {
        menu.iter()
            .flatten()
            .map(|entry| (entry.text.as_str(), entry.icon == Icon::Check))
            .collect()
    }

    fn with_everything(files: &Files) -> Around {
        let mut around = Around::of(files, files.in_use());

        around.by.menu = InTheMenu::ALL.to_vec();
        around
    }

    #[test]
    fn the_menu_of_a_folder_is_short_until_more_is_wished_for() {
        let files = Files::new(PathBuf::from("/"));
        let mut around = Around::of(&files, files.in_use());

        let usual = of_the_folder(&around);

        for left_out in ["Sort by…", "Show hidden files", "Icons", "New tab"] {
            assert!(!told(&usual).iter().any(|(text, _)| *text == left_out));
        }

        around.by.menu.clear();

        let least = of_the_folder(&around);

        assert_eq!(told(&least), [("Paste", false), ("Properties", false)]);
        assert_eq!(least.len(), 2);
    }

    #[test]
    fn the_folder_offers_sorting_hidden_files_and_how_they_are_shown() {
        let files = Files::new(PathBuf::from("/"));
        let around = with_everything(&files);
        let menu = of_the_folder(&around);
        let told = told(&menu);

        for wanted in [
            ("Sort by…", false),
            ("Show hidden files", false),
            ("Icons", true),
            ("List", false),
        ] {
            assert!(told.contains(&wanted), "{wanted:?} in {told:?}");
        }

        assert!(told_of(&of_sorting(&around), "Name"));
        assert!(!told_of(&of_sorting(&around), "Created"));
    }

    #[test]
    fn a_menu_says_by_which_keys_the_same_is_done() {
        let files = Files::new(PathBuf::from("/"));
        let menu = of_the_folder(&with_everything(&files));
        let keys: Vec<(&str, String)> = menu
            .iter()
            .flatten()
            .filter(|entry| !entry.chords.is_empty())
            .map(|entry| (entry.text.as_str(), entry.chords.join(" ")))
            .collect();

        assert_eq!(
            keys,
            [
                ("Paste", "ctrl+v".to_owned()),
                ("New tab", "ctrl+t".to_owned()),
                ("Show hidden files", "ctrl+h".to_owned()),
                ("Icons", "ctrl+1".to_owned()),
                ("List", "ctrl+2".to_owned()),
            ]
        );
    }

    fn told_of(menu: &Menu, text: &str) -> bool {
        told(menu)
            .iter()
            .any(|(known, is_checked)| *known == text && *is_checked)
    }

    #[test]
    fn the_columns_that_are_shown_are_marked_in_the_menu_of_the_heads() {
        let mut files = Files::new(PathBuf::from("/"));

        files.by.columns = vec![Detail::Owner];

        let menu = of_the_columns(&Around::of(&files, files.in_use()));

        assert!(told_of(&menu, "Owner"));
        assert!(!told_of(&menu, "Size"));
        assert_eq!(told(&menu).len(), 6);
    }

    #[test]
    fn this_computer_has_properties() {
        assert_eq!(
            told(&of_this_computer()).last(),
            Some(&("Properties", false))
        );
    }

    #[test]
    fn send_to_appears_only_when_devices_are_paired_with_near_first_and_away_marked() {
        use std::{env, fs, process, time::Duration};

        use vde_phones_client::{Device, DeviceKey, DeviceKind, Powers};
        use vde_toolkit::{App, Desk};
        use vde_work::Orders;

        use super::of_what_is_chosen;
        use crate::files::Message;

        let make_device = |byte: u8, name: &str, kind: DeviceKind, is_near: bool| Device {
            key: DeviceKey([byte; 32]),
            name: name.to_owned(),
            remote_name: name.to_owned(),
            kind,
            system: String::new(),
            version: String::new(),
            is_near,
            has_introduced: true,
            battery: None,
            may: Powers::DEFAULT_MAY,
            can: Powers::ALL,
            allows: Powers::ALL,
            sends_clipboard: false,
            last_used_secs: 0,
        };

        let scratch = env::temp_dir().join(format!("vde-files-send-menu-{}", process::id()));
        let photo = scratch.join("photo.jpg");

        let _ = fs::remove_dir_all(&scratch);

        fs::create_dir_all(&scratch).unwrap();
        fs::write(&photo, b"jpeg").unwrap();

        let mut files = Files::showing(&[photo], false);
        let mut desk = Desk::default();

        files.update(Message::Begun(Orders::default()), &mut desk);

        while files.shown().asked.is_some() {
            let message = desk.next_posted(Duration::from_secs(5)).unwrap();

            files.update(message, &mut desk);
        }

        let none_menu = of_what_is_chosen(&Around::of(&files, files.in_use()));

        assert!(
            none_menu
                .iter()
                .flatten()
                .all(|entry| !entry.text.starts_with("Send to "))
        );

        files.devices = Arc::new(vec![make_device(1, "Fairphone 5", DeviceKind::Phone, true)]);

        let one_menu = of_what_is_chosen(&Around::of(&files, files.in_use()));
        let one_send: Vec<(&str, Icon)> = one_menu
            .iter()
            .flatten()
            .filter(|entry| entry.text.starts_with("Send to "))
            .map(|entry| (entry.text.as_str(), entry.icon))
            .collect();

        assert_eq!(one_send, [("Send to Fairphone 5", Icon::Phone)]);

        files.devices = Arc::new(vec![
            make_device(2, "Travel Laptop", DeviceKind::Laptop, false),
            make_device(3, "Studio PC", DeviceKind::Computer, true),
            make_device(1, "Fairphone 5", DeviceKind::Phone, true),
        ]);

        let many_menu = of_what_is_chosen(&Around::of(&files, files.in_use()));
        let many_send: Vec<(&str, Icon)> = many_menu
            .iter()
            .flatten()
            .filter(|entry| entry.text.starts_with("Send to "))
            .map(|entry| (entry.text.as_str(), entry.icon))
            .collect();

        assert_eq!(
            many_send,
            [
                ("Send to Fairphone 5", Icon::Phone),
                ("Send to Studio PC", Icon::Screen),
                ("Send to Travel Laptop (away)", Icon::Screen),
            ]
        );

        let _ = fs::remove_dir_all(&scratch);
    }
}
