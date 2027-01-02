use std::{path::PathBuf, rc::Rc, sync::Arc};

use vde_programs::{DrawnIcons, Kinds, WantedIcon};
use vde_toolkit::{
    Answer, Answered, Area, BarButton, Button, Dialog, Element, Leads, Many, Menus, OnTheFoot,
    Picks, Room, Tick, Ticked, Tone, Typing, Way,
    widgets::{Entry, Icon, named},
};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{
    files,
    parts::{View, entry, fill, fixed, pictured, pictured_as, small},
};
use crate::{
    app::{Adding, FetchApp, Looked, LookedUp, Message, With, kind_of},
    fetches::{NotFound, name_in},
    tree::wanted_in,
    words,
};

const AS_TALL_AS_WHAT_IT_HOLDS: f32 = 0.0;
const LINK: &str = "link";
const LINKS: &str = "links";
const PICTURE: u32 = 20;
const TALLEST: f32 = 260.0;
const TALL: f32 = 32.0;
const BESIDE_A_ROW: f32 = 8.0;

struct Pictures {
    icons: Rc<DrawnIcons>,
    kinds: Arc<Kinds>,
}

impl Pictures {
    fn of(app: &FetchApp) -> Self {
        Self {
            icons: Rc::clone(&app.icons),
            kinds: Arc::clone(&app.kinds),
        }
    }
}

pub fn dialog(app: &FetchApp, adding: &Adding) -> Dialog<Message> {
    let (title, wide, body) = if let Some(torrent) = adding.only_torrent() {
        (
            words::add_torrent(),
            560.0,
            Element::column(vec![
                of_a_torrent(app, adding, torrent),
                saved_to(app, adding),
            ]),
        )
    } else if adding.written.is_some() {
        (words::add_downloads(), 540.0, of_several(app, adding))
    } else {
        (
            words::add_download(),
            480.0,
            Element::column(vec![of_one(app, adding), saved_to(app, adding)]),
        )
    };

    Dialog {
        title: title.to_owned(),
        icon: Icon::Fetch,
        view: Answered::by(body, answers(adding))
            .with_aside(summed_up(adding).map(OnTheFoot::Said))
            .into(),
        wide: wide * app.grown(),
        tall: AS_TALL_AS_WHAT_IT_HOLDS,
        closed: Message::PutsAway,
    }
}

fn summed_up(adding: &Adding) -> Option<String> {
    let count = adding.count();

    if adding.written.is_none() || count == 0 {
        return None;
    }

    let files = words::files_count(count as u64);

    Some(match adding.size() {
        0 => files,
        size => format!("{files} \u{b7} {}", sized(size)),
    })
}

fn of_one(app: &FetchApp, adding: &Adding) -> View {
    let field = Element::Typing(Typing {
        key: LINK.to_owned(),
        text: adding.text.clone(),
        unless_typed: words::paste_a_link().to_owned(),
        icon: Some(Icon::Link),
        takes_the_keys: true,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::LinkTyped),
        entered: (adding.count() > 0).then_some(Message::AddsNow),
    });
    let mut all = vec![field];

    all.extend(
        adding
            .looked
            .first()
            .map(|looked| found(&Pictures::of(app), looked, None)),
    );
    Element::column(all)
}

fn of_several(app: &FetchApp, adding: &Adding) -> View {
    const LINKS_TALL: f32 = 92.0;
    const OF_A_LINK: f32 = 0.9;

    let Some(document) = &adding.written else {
        return Element::Spread;
    };

    let mut editor = Element::lines(
        LINKS,
        document.snapshot(),
        LINKS_TALL,
        Message::LinksWritten,
    );

    if let Element::Editor(editor) = &mut editor {
        editor.takes_the_keys = true;
        editor.wraps = false;
        editor.share = OF_A_LINK;
    }

    let pictures = Pictures::of(app);
    let (made, known) = (Rc::clone(&adding.looked), Rc::clone(&adding.looked));

    let usual = app.prefs.folder();
    let offered = Rc::new(folders_offered(app));
    let folders: Rc<Vec<String>> = Rc::new(
        adding
            .looked
            .iter()
            .map(|looked| name_of(&app.goes_to_folder(adding, looked, &usual).folder))
            .collect(),
    );

    let all = Element::Many(Many {
        count: adding.looked.len(),
        wide: None,
        tall: TALL,
        is_a_table: true,
        made: Rc::new(move |at| {
            made.get(at).map_or(Element::Spread, |looked| {
                let folder = folders
                    .get(at)
                    .filter(|_| looked.can_be_added())
                    .map(|folder| (folder.clone(), Rc::clone(&offered)));

                found(&pictures, looked, Some((at, folder)))
            })
        }),
        picks: Some(Picks {
            chosen: Rc::new(adding.picked.clone()),
            has_the_keys: !adding.picked.is_empty(),
            said: Rc::new(Message::PicksToAdd),
            menu: None,
            gives: None,
        }),
        naming: None,
        named: Some(Rc::new(move |at| {
            known
                .get(at)
                .map_or(0, |looked| named(("found", &looked.link)))
        })),
    });

    Element::column(
        [
            editor,
            Element::stacked(vec![
                select_all(adding.all_ticked()),
                Element::no_taller_than(TALLEST, "found", all),
            ]),
        ]
        .into_iter()
        .chain(downloaded_with(app, adding))
        .collect(),
    )
}

fn select_all(ticked: Ticked) -> View {
    Area {
        least: TALL,
        around: (BESIDE_A_ROW, 0.0),
        ..Area::of(
            "select all",
            Element::row(vec![
                Element::Tick(Tick {
                    ticked,
                    text: common::select_all().to_owned(),
                    means: Some(Message::TicksAll),
                }),
                Element::Spread,
            ]),
        )
    }
    .into()
}

fn folders_offered(app: &FetchApp) -> Vec<PathBuf> {
    let mut all = vec![app.prefs.folder()];

    for folder in app.prefs.folders.values() {
        if !all.contains(folder) {
            all.push(folder.clone());
        }
    }

    all
}

fn another_folder(at: usize, folders: &[PathBuf]) -> Vec<Vec<Entry<Message>>> {
    vec![
        folders
            .iter()
            .map(|folder| {
                entry(
                    Icon::Folder,
                    name_of(folder),
                    Message::SavesOneTo(at, folder.clone()),
                )
            })
            .collect(),
        vec![entry(
            Icon::FolderOpen,
            words::choose_folder(),
            Message::ChoosesWhereFor(at),
        )],
    ]
}

fn of_a_torrent(app: &FetchApp, adding: &Adding, torrent: &Looked) -> View {
    const LEFT: f32 = 168.0;
    const WITHIN_A_ROW: f32 = 8.0;
    const SIDE: u32 = 40;
    const KIND: &str = "application/x-bittorrent";

    let LookedUp::Found(found) = &torrent.stand else {
        return Element::Spread;
    };
    let whole = torrent.files.iter().map(|file| file.size).sum();

    let mut told = vec![
        pictured(app.icon_at(KIND, SIDE), SIDE as f32),
        Element::gap(10.0),
        Element::Prose(vde_toolkit::Text {
            text: found.name.clone(),
            is_bold: true,
            ..vde_toolkit::Text::default()
        }),
        Element::gap(4.0),
        small(
            words::size_selected(sized(wanted_in(&torrent.files)), sized(whole)),
            Tone::Faint,
        ),
    ];

    if found.people > 0 {
        told.push(Element::gap(2.0));
        told.push(small(
            words::people_sharing(u64::from(found.people)),
            Tone::Faint,
        ));
    }

    let tree = Rc::new((*adding.tree).clone());
    let rows = files::rows(app, tree, Arc::from(torrent.files.as_slice()));

    Element::Several(
        Way::Beside,
        vec![
            fixed(
                "told of the torrent",
                LEFT * app.grown(),
                Element::stacked(told),
            ),
            fill(
                "files of the torrent",
                Element::with_room(
                    Room {
                        after: -WITHIN_A_ROW,
                        ..Room::default()
                    },
                    Element::stacked(vec![
                        select_all(adding.all_files_ticked()),
                        Element::no_taller_than(TALLEST, "files", rows),
                    ]),
                ),
            ),
        ],
    )
}

type Listed = (usize, Option<(String, Rc<Vec<PathBuf>>)>);

fn found(pictures: &Pictures, looked: &Looked, listed: Option<Listed>) -> View {
    const FOLDER: f32 = 132.0;

    let ending = name_in(&looked.link);

    let (name, told, tone, has_files) = match &looked.stand {
        LookedUp::Looking => (
            ending.as_str(),
            words::looking().to_owned(),
            Tone::Faint,
            false,
        ),

        LookedUp::Found(found) => (
            found.name.as_str(),
            found.size.map(sized).unwrap_or_default(),
            Tone::Faint,
            found.files.len() > 1,
        ),

        LookedUp::Not(_) if looked.is_taken => (ending.as_str(), String::new(), Tone::Faint, false),

        LookedUp::Not(NotFound::NeedsSignIn { .. }) => (
            ending.as_str(),
            words::sign_in_needed().to_owned(),
            Tone::Danger,
            false,
        ),

        LookedUp::Not(NotFound::Failed(why)) => {
            (ending.as_str(), why.short.clone(), Tone::Danger, false)
        }
    };

    let kind = kind_of(&pictures.kinds, name, has_files);
    let picture = pictures.icons.of(WantedIcon::at(kind, PICTURE));
    let mut row = Vec::new();

    let (at, folder) = listed.unzip();

    row.extend(at.map(|at| {
        Element::Tick(Tick {
            ticked: if looked.is_ticked && looked.can_be_added() {
                Ticked::Yes
            } else {
                Ticked::No
            },
            text: String::new(),
            means: looked.can_be_added().then_some(Message::Ticks(at)),
        })
        .called(name)
    }));

    let is_left_out = at.is_some() && !looked.is_ticked;
    let (seen, name_tone) = if is_left_out {
        (0.5, Tone::Faint)
    } else {
        (1.0, Tone::Plain)
    };

    row.extend([
        pictured_as(picture, PICTURE as f32, seen),
        fill(
            format!("found {}", looked.link),
            Element::toned(name, name_tone),
        ),
        small(told, tone),
    ]);

    if let (Some(at), Some((folder, offered))) = (at, folder.flatten()) {
        row.push(fixed(
            format!("folder of {}", looked.link),
            FOLDER,
            Element::row(vec![
                Element::Spread,
                Element::BarButton(BarButton {
                    icon: None,
                    swatch: None,
                    text: folder,
                    is_chosen: false,
                    is_main: false,
                    is_small: true,
                    leads: Leads::ToAList,
                    means: None,
                    menu: Some(Rc::new(move || another_folder(at, &offered))),
                }),
            ]),
        ));
    }

    Area {
        least: TALL,
        told: Some(looked.link.clone()),
        around: (BESIDE_A_ROW, 0.0),
        ..Area::of(format!("link {}", looked.link), Element::row(row))
    }
    .into()
}

fn saved_to(app: &FetchApp, adding: &Adding) -> View {
    let folder = app.shown_folder();
    let (name, told) = (name_of(&folder), folder.display().to_string());

    let folder = Element::Button(Button {
        text: name,
        icon: Some(Icon::Folder),
        is_main: false,
        means: Some(Message::ChoosesWhereTo),
    });
    let mut row = vec![small(words::save_to(), Tone::Faint), folder.told(told)];

    if let Some(with) = downloaded_with(app, adding) {
        row.extend([Element::Spread, with]);
    }

    Element::row(row)
}

fn downloaded_with(app: &FetchApp, adding: &Adding) -> Option<View> {
    let offered = app.providers_for(adding);

    if offered.is_empty() {
        return None;
    }

    let chosen = app.provider_chosen(adding).map(|known| known.id.clone());
    let all: Vec<(String, Option<String>)> = [(words::direct().to_owned(), None)]
        .into_iter()
        .chain(
            offered
                .iter()
                .map(|known| (known.provider.name.clone(), Some(known.id.clone()))),
        )
        .collect();

    let text = all
        .iter()
        .find(|(_, id)| *id == chosen)
        .map(|(name, _)| name.clone())
        .unwrap_or_default();

    let menu: Menus<Message> = Rc::new(move || {
        vec![
            all.iter()
                .map(|(name, id)| {
                    let sign = if *id == chosen {
                        Icon::Check
                    } else {
                        Icon::Blank
                    };
                    let with = id.clone().map_or(With::Direct, With::Provider);

                    entry(sign, name.clone(), Message::DownloadsWith(with))
                })
                .collect(),
        ]
    });

    Some(Element::row(vec![
        small(words::download_with(), Tone::Faint),
        Element::BarButton(BarButton {
            icon: None,
            swatch: None,
            text,
            is_chosen: false,
            is_main: false,
            is_small: false,
            leads: Leads::ToAList,
            means: None,
            menu: Some(menu),
        })
        .called(words::download_with()),
    ]))
}

fn answers(adding: &Adding) -> Vec<Answer<Message>> {
    let count = adding.count();
    let text = if adding.written.is_some() && count > 0 {
        words::download_count(count as u64)
    } else {
        words::download().to_owned()
    };

    vec![
        Answer::quiet(common::cancel(), Message::PutsAway),
        Answer::main(text, (count > 0).then_some(Message::AddsNow)),
    ]
}
