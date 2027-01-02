use std::{path::PathBuf, rc::Rc, sync::Arc};

use vde_programs::{DrawnIcons, Kinds, WantedIcon};
use vde_toolkit::{
    Area, Button, Dialog, Element, Many, Tick, Ticked, Tone, Typing, Way,
    widgets::{Icon, named},
};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{
    files,
    parts::{View, fill, fixed, main_button, pictured, small},
};
use crate::{
    app::{Adding, FetchApp, Looked, LookedUp, Message, kind_of},
    fetches::{NotFound, name_in},
    tree::wanted_in,
    words,
};

const AS_TALL_AS_WHAT_IT_HOLDS: f32 = 0.0;
const LINK: &str = "link";
const LINKS: &str = "links";
const PICTURE: u32 = 20;
const TALLEST: f32 = 260.0;
const TALL: f32 = 34.0;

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
            of_a_torrent(app, adding, torrent),
        )
    } else if adding.written.is_some() {
        (words::add_downloads(), 700.0, of_several(app, adding))
    } else {
        (words::add_download(), 480.0, of_one(app, adding))
    };

    Dialog {
        title: title.to_owned(),
        icon: Icon::Fetch,
        view: Element::column(vec![body, saved_to(app, adding), answers(adding)]),
        wide: wide * app.grown(),
        tall: AS_TALL_AS_WHAT_IT_HOLDS,
        closed: Message::PutsAway,
    }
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
            .map(|looked| found(&Pictures::of(app), looked, None, None)),
    );
    Element::column(all)
}

fn of_several(app: &FetchApp, adding: &Adding) -> View {
    const LINKS_WIDE: f32 = 280.0;
    const LINKS_TALL: f32 = 148.0;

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
        editor.is_written_as_the_interface = true;
        editor.takes_the_keys = true;
        editor.wraps = false;
    }

    let pictures = Pictures::of(app);
    let (made, known) = (Rc::clone(&adding.looked), Rc::clone(&adding.looked));

    let folders = Rc::new(
        folders_of_each(app, adding)
            .iter()
            .map(|folder| name_of(folder))
            .collect::<Vec<_>>(),
    );

    let all = Element::Many(Many {
        count: adding.looked.len(),
        wide: None,
        tall: TALL,
        is_a_table: false,
        made: Rc::new(move |at| {
            made.get(at).map_or(Element::Spread, |looked| {
                found(&pictures, looked, Some(at), folders.get(at).cloned())
            })
        }),
        picks: None,
        naming: None,
        named: Some(Rc::new(move |at| {
            known
                .get(at)
                .map_or(0, |looked| named(("found", &looked.link)))
        })),
    });

    Element::Several(
        Way::Beside,
        vec![
            fixed("links of the dialog", LINKS_WIDE * app.grown(), editor),
            fill(
                "found of the dialog",
                Element::no_taller_than(TALLEST, "found", all),
            ),
        ],
    )
}

fn of_a_torrent(app: &FetchApp, adding: &Adding, torrent: &Looked) -> View {
    const LEFT: f32 = 168.0;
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
                Element::no_taller_than(TALLEST, "files", rows),
            ),
        ],
    )
}

fn found(pictures: &Pictures, looked: &Looked, at: Option<usize>, folder: Option<String>) -> View {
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
    row.extend([
        pictured(picture, PICTURE as f32),
        fill(format!("found {}", looked.link), Element::text(name)),
        small(told, tone),
    ]);
    row.extend(folder.map(|folder| small(folder, Tone::Faint)));

    Area {
        least: TALL,
        told: Some(looked.link.clone()),
        ..Area::of(format!("link {}", looked.link), Element::row(row))
    }
    .into()
}

fn folders_of_each(app: &FetchApp, adding: &Adding) -> Vec<PathBuf> {
    if app.prefs.folders.is_empty() || adding.chosen.is_some() {
        return Vec::new();
    }

    let usual = app.prefs.folder();
    let all: Vec<PathBuf> = adding
        .looked
        .iter()
        .map(|looked| app.goes_to_folder(adding, looked, &usual).folder)
        .collect();

    if all.windows(2).all(|pair| pair[0] == pair[1]) {
        Vec::new()
    } else {
        all
    }
}

fn saved_to(app: &FetchApp, adding: &Adding) -> View {
    let (name, told) = if !folders_of_each(app, adding).is_empty() {
        (words::by_kind().to_owned(), words::by_kind().to_owned())
    } else {
        let folder = app.shown_folder();

        (name_of(&folder), folder.display().to_string())
    };
    let folder = Element::Button(Button {
        text: name,
        icon: Some(Icon::Folder),
        is_main: false,
        means: Some(Message::ChoosesWhereTo),
    });

    Element::row(vec![
        small(words::save_to(), Tone::Faint),
        folder.told(told),
    ])
}

fn answers(adding: &Adding) -> View {
    let count = adding.count();
    let text = if adding.written.is_some() && count > 0 {
        words::download_count(count as u64)
    } else {
        words::download().to_owned()
    };

    Element::answers(vec![
        Element::button(common::cancel(), Message::PutsAway),
        main_button(text, None, (count > 0).then_some(Message::AddsNow)),
    ])
}
