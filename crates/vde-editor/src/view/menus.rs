use std::rc::Rc;

use vde_toolkit::{
    Menus, OwnAsked,
    document::{Encoding, Ending, Indentation, OneByte, Snapshot, TabStop},
    syntax::Language,
    widgets::{Entry, Icon},
};
use vde_words::common;

use super::told::{encoding_named, encoding_told, ending_told, indentation_told};
use crate::{
    app::{Editor, Message, Sheet, Submenu},
    recent::Lately,
    words,
};

type Groups = Vec<Vec<Entry<Message>>>;

#[derive(Clone, Copy)]
pub(super) struct Written {
    language: Language,
    indentation: Indentation,
    ending: Ending,
    encoding: Encoding,
    zoomed: u32,
}

impl Written {
    pub(super) fn of(editor: &Editor, sheet: &Sheet) -> Self {
        Self {
            language: sheet.language(),
            indentation: sheet.document.indentation(),
            ending: sheet.document.ending(),
            encoding: sheet.format.encoding,
            zoomed: editor.choice.zoomed(),
        }
    }
}

pub fn more(editor: &Editor) -> Groups {
    let files = vec![
        offered(Icon::Plus, words::new_text(), "ctrl+n", Message::New),
        offered(
            Icon::FolderOpen,
            words::open_a_file_more(),
            "ctrl+o",
            Message::Open,
        ),
        offered(
            Icon::Clock,
            words::open_recent(),
            Entry::<Message>::LEADS_ON,
            Message::ShowLately,
        ),
    ];
    let program = vec![
        offered(
            Icon::Settings,
            common::settings(),
            "ctrl+,",
            OwnAsked::Open.into(),
        ),
        offered(Icon::Info, words::about_text_editor(), "", Message::About),
    ];

    if editor.is_at_the_start() {
        return vec![files, program];
    }

    let saves = [
        offered(Icon::Save, common::save(), "ctrl+s", Message::Save),
        offered(
            Icon::SaveAs,
            words::save_under_another_name_more(),
            "ctrl+shift+s",
            Message::SaveAs,
        ),
    ];

    vec![
        files.into_iter().chain(saves).collect(),
        vec![
            offered(Icon::Undo, common::undo(), "ctrl+z", Message::Undo),
            offered(Icon::Redo, common::redo(), "ctrl+shift+z", Message::Redo),
        ],
        vec![
            offered(
                Icon::Search,
                words::find_and_replace(),
                "ctrl+h",
                Message::Replace,
            ),
            offered(Icon::Bend, words::go_to_a_line(), "ctrl+l", Message::GoTo),
        ],
        program,
    ]
}

pub fn submenu(editor: &Editor, submenu: Submenu) -> Groups {
    let sheet = editor.sheet();

    match submenu {
        Submenu::Languages => languages(sheet),
        Submenu::Indentation => indentations(sheet),
        Submenu::Endings => endings(sheet.document.ending()),
        Submenu::Encodings => encodings(sheet.format.encoding),
        Submenu::Zoom => zooms(),
    }
}

pub fn lately(files: &[Lately]) -> Groups {
    if files.is_empty() {
        return vec![vec![Entry {
            about: words::nothing_opened_lately().to_owned(),
            ..offered(Icon::Blank, "", "", Message::ShowLately)
        }]];
    }

    let is_named_twice = |name: &str| files.iter().filter(|file| file.name == name).count() > 1;

    vec![
        files
            .iter()
            .map(|file| {
                let text = if is_named_twice(&file.name) {
                    format!("{} ({})", file.name, file.folder)
                } else {
                    file.name.clone()
                };

                Entry {
                    about: file.folder.clone(),
                    ..offered(
                        Icon::Page,
                        &text,
                        "",
                        Message::OpenLately(file.path.clone()),
                    )
                }
            })
            .collect(),
    ]
}

pub(super) fn of_the_text(written: Written) -> Groups {
    let leads = |text: &str, value: String, submenu| Entry {
        chords: vec![value, Entry::<Message>::LEADS_ON.to_owned()],
        ..offered(Icon::Blank, text, "", Message::Offer(submenu))
    };

    vec![
        vec![
            leads(
                words::language(),
                written.language.shown().to_owned(),
                Submenu::Languages,
            ),
            leads(
                words::indentation(),
                indentation_told(written.indentation),
                Submenu::Indentation,
            ),
            leads(
                words::line_endings(),
                ending_told(written.ending).to_owned(),
                Submenu::Endings,
            ),
            leads(
                words::encoding(),
                encoding_named(written.encoding).to_owned(),
                Submenu::Encodings,
            ),
        ],
        vec![leads(
            words::zoom(),
            words::percent(written.zoomed),
            Submenu::Zoom,
        )],
    ]
}

fn languages(sheet: &Sheet) -> Groups {
    let of = |language: Language| {
        choice(
            language.shown(),
            sheet.chosen == Some(language),
            Message::Choose(Some(language)),
        )
    };
    let automatic = choice(
        words::automatic(sheet.guessed.shown()),
        sheet.chosen.is_none(),
        Message::Choose(None),
    );

    vec![
        vec![automatic],
        [Language::Plain]
            .into_iter()
            .chain(Language::ALL)
            .map(of)
            .collect(),
    ]
}

fn indentations(sheet: &Sheet) -> Groups {
    let now = sheet.document.indentation();
    let kinds = [(words::spaces(), true), (words::tabs(), false)].map(|(name, uses_spaces)| {
        choice(
            name,
            now.uses_spaces == uses_spaces,
            Message::IndentBy(Indentation { uses_spaces, ..now }),
        )
    });
    let widths = TabStop::ALL.map(|stop| {
        choice(
            words::width_of(stop.columns()),
            now.stop == stop,
            Message::IndentBy(Indentation { stop, ..now }),
        )
    });

    vec![kinds.into(), widths.into()]
}

pub(super) fn endings(now: Ending) -> Groups {
    vec![
        [Ending::Lf, Ending::CrLf]
            .map(|ending| {
                choice(
                    ending_told(ending),
                    now == ending,
                    Message::EndLines(ending),
                )
            })
            .into(),
    ]
}

pub(super) fn encodings(now: Encoding) -> Groups {
    let unicode = [
        Encoding::Utf8 { has_a_mark: false },
        Encoding::Utf8 { has_a_mark: true },
        Encoding::Utf16 { is_big: false },
        Encoding::Utf16 { is_big: true },
    ]
    .map(|encoding| {
        choice(
            encoding_named(encoding),
            now == encoding,
            Message::EncodeAs(encoding),
        )
    });
    let one_byte = OneByte::ALL
        .into_iter()
        .map(|encoding| {
            let named = Encoding::OneByte(encoding);

            choice(
                encoding_told(encoding),
                now == named,
                Message::EncodeAs(named),
            )
        })
        .collect();

    vec![unicode.into(), one_byte]
}

fn zooms() -> Groups {
    vec![vec![
        offered(Icon::Plus, words::larger_text(), "ctrl++", Message::Zoom(1)),
        offered(
            Icon::Minus,
            words::smaller_text(),
            "ctrl+-",
            Message::Zoom(-1),
        ),
        offered(
            Icon::Blank,
            words::text_of_usual_size(),
            "ctrl+0",
            Message::UsualZoom,
        ),
    ]]
}

fn choice(text: impl Into<String>, is_chosen: bool, means: Message) -> Entry<Message> {
    let icon = if is_chosen { Icon::Check } else { Icon::Blank };

    Entry {
        text: text.into(),
        ..offered(icon, "", "", means)
    }
}

pub(super) fn of_the_page(snapshot: &Snapshot, sheet: &Sheet) -> Menus<Message> {
    let is_chosen = !snapshot.selection.is_empty();
    let (can_undo, can_redo) = (sheet.document.can_undo(), sheet.document.can_redo());

    Rc::new(move || {
        let entry = |icon, text: &str, keys: &str, means| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: vec![keys.to_owned()],
            marked: None,
        };
        let mut history = Vec::new();
        let mut clipboard = Vec::new();

        if can_undo {
            history.push(entry(Icon::Undo, common::undo(), "ctrl+z", Message::Undo));
        }

        if can_redo {
            history.push(entry(
                Icon::Redo,
                common::redo(),
                "ctrl+shift+z",
                Message::Redo,
            ));
        }

        if is_chosen {
            clipboard.push(entry(Icon::Scissors, common::cut(), "ctrl+x", Message::Cut));
            clipboard.push(entry(Icon::Copy, common::copy(), "ctrl+c", Message::Copy));
        }

        clipboard.push(entry(
            Icon::Paste,
            common::paste(),
            "ctrl+v",
            Message::Paste,
        ));

        let find = is_chosen.then(|| {
            entry(
                Icon::Search,
                words::find_what_is_chosen(),
                "ctrl+f",
                Message::Find,
            )
        });
        let select = entry(
            Icon::List,
            common::select_all(),
            "ctrl+a",
            Message::SelectAll,
        );

        vec![
            history,
            clipboard,
            find.into_iter().chain([select]).collect::<Vec<_>>(),
        ]
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
    })
}

fn offered(icon: Icon, text: &str, key: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: (!key.is_empty())
            .then(|| key.to_owned())
            .into_iter()
            .collect(),
        marked: None,
    }
}
