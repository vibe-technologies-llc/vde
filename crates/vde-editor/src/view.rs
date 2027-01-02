use std::{path::PathBuf, rc::Rc};

use vde_toolkit::{
    Afloat, Answer, Answered, Button, Dialog, Drawn, Element, Emblem, End, Leaf, Menus, OnTheFoot,
    OwnAsked, Plate, Rows, Sign, Text, Toggle, Tone, Typing, config,
    document::{Encoding, Ending, Indentation, OneByte, Snapshot, TabStop},
    sheet::{Change, POINTS, Reach, Sheet as Page},
    syntax::Language,
    widgets::{Entry, Icon, Ink, Size},
};
use vde_words::common;

use crate::{
    app::{Bar, Editor, Message, Sheet, State, Warning},
    disk::Foreign,
    recent::Lately,
    words,
};

pub const LANGUAGES: &str = "language";
pub const INDENTATION: &str = "indentation";
pub const ENDINGS: &str = "endings";
pub const GO_TO: &str = "go to a line";

pub fn of(editor: &Editor) -> Element<Message> {
    if editor.own.is_in_front() {
        return editor.own.view(words::text_editor(), settings);
    }

    let tab = (
        editor.tabs.focused_place(),
        format!("{:?}", editor.tabs.focused().id),
    );

    Element::tab_of("tabs of the window", tab, page_of_the_tab(editor))
}

fn page_of_the_tab(editor: &Editor) -> Element<Message> {
    if editor.is_at_the_start() {
        return start(editor);
    }

    let sheet = editor.sheet();
    let mut parts = Vec::new();

    parts.extend(sheet.warning.as_ref().map(warns));

    match &sheet.state {
        State::Reading => parts.push(said("reading", words::reading().to_owned(), None)),

        State::Asking { foreign, chosen } => {
            parts.push(asks_the_encoding(sheet, foreign, *chosen));
        }

        State::Refused(why) => parts.push(said(
            "refused",
            words::cannot_be_opened(sheet.name(), why),
            Some(Element::button(common::close(), Message::CloseTheTab)),
        )),

        State::Ready => {
            parts.push(written(editor, sheet));
            parts.push(line());
            parts.push(status(editor, sheet));
        }
    }

    Element::stacked(parts)
}

fn settings(rows: &mut Rows<'_, Message>) {
    const WIDTHS: [(&str, u32); 3] = [("2", 2), ("4", 4), ("8", 8)];

    let kinds = [(words::spaces(), true), (words::tabs(), false)];

    let zoom = rows.sheet.now(|settings| &mut settings.editor).zoomed();
    let zoomed = |points: f64| {
        let zoom = (points / POINTS * f64::from(config::Editor::USUAL)).round() as u32;

        Change::by(move |settings| settings.editor.zoom = zoom)
    };
    let points = |zoom: u32| f64::from(zoom) / f64::from(config::Editor::USUAL) * POINTS;
    let reach = Reach {
        least: points(config::Editor::SMALLEST),
        most: points(config::Editor::LARGEST),
        ..Reach::OF_LETTERS
    };

    let undo = (zoom != config::Editor::USUAL).then(|| zoomed(POINTS));
    let text = vec![
        rows.fixed_font(words::font()),
        Page::slid((words::size(), ""), (points(zoom), reach), undo, zoomed),
        rows.sheet.switch(words::wrap_long_lines(), "", |settings| {
            &mut settings.editor.wraps
        }),
        rows.sheet.switch(words::line_numbers(), "", |settings| {
            &mut settings.editor.is_numbered
        }),
    ];
    let indentation = vec![
        rows.sheet.choice(
            words::indent_new_files(),
            words::files_keep_their_own(),
            &kinds,
            |settings| &mut settings.editor.uses_spaces,
        ),
        rows.sheet
            .choice(words::tab_width(), "", &WIDTHS, |settings| {
                &mut settings.editor.tab_width
            }),
    ];
    let around = vec![rows.font(), rows.text_size()];

    rows.sheet.group(words::text_you_write(), text);
    rows.sheet.group(words::indentation(), indentation);
    rows.sheet.group(words::menus_and_buttons(), around);
}

fn line() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let colour = on.wear.line;

            on.fill(rect, colour, 0.0);
        }),
    })
}

fn space(wide: f32) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(wide),
        tall: 1.0,
        draw: Rc::new(|_, _| {}),
    })
}

fn quiet(text: impl Into<String>, means: Option<Message>) -> Element<Message> {
    Element::Quiet {
        text: text.into(),
        means,
        is_small: true,
    }
}

fn bare(text: &str, means: Message) -> Element<Message> {
    Element::Quiet {
        text: text.to_owned(),
        means: Some(means),
        is_small: false,
    }
}

fn sign(icon: Icon, about: &str, means: Message) -> Element<Message> {
    let sign = Element::Sign(Sign {
        means: Some(means),
        ..Sign::of(icon)
    });

    if about.is_empty() {
        sign
    } else {
        sign.told(about)
    }
}

fn strip(row: Vec<Element<Message>>) -> Element<Message> {
    Element::Strip(Box::new(Element::row(row)))
}

pub fn asks_to_save(editor: &Editor) -> Option<Dialog<Message>> {
    let sheet = editor
        .closing
        .filter(|closing| *closing == editor.focused())
        .map(|_| editor.sheet())?;

    let body = Element::asked(
        Emblem::Sign(Icon::Page),
        words::save_changes_in(sheet.name()),
        vec![words::changes_are_lost().to_owned()],
    );
    let leaves = Answer::quiet(words::close_without_saving(), Message::CloseWithoutSaving);
    let answers = vec![
        Answer::quiet(common::cancel(), Message::DoNotClose),
        Answer::main(common::save(), Some(Message::SaveAndClose)),
    ];

    Some(Dialog {
        title: words::unsaved_changes().to_owned(),
        icon: Icon::Edit,
        view: Answered::asking(body, answers)
            .with_aside(Some(OnTheFoot::Answer(leaves)))
            .into(),
        wide: 440.0,
        tall: 0.0,
        closed: Message::DoNotClose,
    })
}

fn asks_the_encoding(sheet: &Sheet, foreign: &Foreign, chosen: OneByte) -> Element<Message> {
    let others = OneByte::ALL
        .into_iter()
        .filter(|encoding| *encoding != foreign.guessed);
    let choices = [foreign.guessed]
        .into_iter()
        .chain(others)
        .map(|encoding| {
            let icon = if encoding == chosen {
                Icon::Check
            } else {
                Icon::Blank
            };
            let guess = (encoding == foreign.guessed).then(|| words::guessed().to_owned());

            Element::Entry(Entry {
                means: Message::ChooseEncoding(encoding),
                icon,
                text: encoding_told(encoding),
                about: String::new(),
                chords: guess.into_iter().collect(),
                marked: None,
            })
        })
        .collect();
    let asked = Element::column(vec![
        Element::prose(words::what_is_it_written_in(sheet.name()), Tone::Plain),
        Element::prose(words::not_utf8_or_utf16_choose(), Tone::Faint),
        Element::stacked(choices),
        Element::label(words::how_it_would_read()),
        Element::prose(foreign.would_read(chosen), Tone::Plain),
    ]);
    let answers = Element::answers(vec![
        bare(common::close(), Message::CloseTheTab),
        Element::main_button(common::open(), Message::OpenInTheChosen),
    ]);

    Element::stacked(vec![
        Element::scrolled("encoding", Element::around(24.0, 18.0, asked)),
        line(),
        Element::around(12.0, 8.0, answers),
    ])
}

fn encoding_told(encoding: OneByte) -> String {
    match encoding {
        OneByte::Windows1252 | OneByte::Latin1 => words::western_european(encoding.name()),
        OneByte::Windows1250 | OneByte::Latin2 => words::central_european(encoding.name()),
        OneByte::Windows1256 => words::arabic(encoding.name()),
    }
}

fn warns(warning: &Warning) -> Element<Message> {
    let button = |text: &str, means| Element::button(text, means);
    let (told, offers) = match warning {
        Warning::Changed(_) => (
            words::changed_by_another().to_owned(),
            vec![
                bare(words::keep_what_is_here(), Message::KeepWhatIsHere),
                button(words::read_it_again(), Message::Reload),
            ],
        ),
        Warning::Gone => (
            words::file_gone().to_owned(),
            vec![button(words::understood(), Message::KeepWhatIsHere)],
        ),
        Warning::NoSuchLetter {
            letter, encoding, ..
        } => (
            words::not_saved_no_letter(encoding.name(), letter),
            vec![
                bare(words::show_it(), Message::ShowTheLetter),
                button(words::save_as_utf8(), Message::SaveAsUtf8),
            ],
        ),
        Warning::Overwrite => (
            words::not_saved_changed().to_owned(),
            vec![
                bare(words::save_over_it(), Message::SaveOver),
                button(words::read_it_again(), Message::Reload),
            ],
        ),
        Warning::NotSaved(why) => (
            words::not_saved_because(why),
            vec![
                bare(words::save_elsewhere(), Message::SaveAs),
                button(words::try_again(), Message::Save),
            ],
        ),
    };
    let sign = Element::Drawn(Drawn {
        wide: Some(16.0),
        tall: 16.0,
        draw: Rc::new(|rect, on| {
            let (colour, behind) = (on.wear.warning, on.wear.bar);

            on.icon_within(rect, 16.0, Icon::Warning, colour, behind);
        }),
    });

    let mut row = vec![sign, Element::text(told), Element::Spread];

    row.extend(offers);
    strip(row)
}

fn said(key: &str, text: String, offer: Option<Element<Message>>) -> Element<Message> {
    let mut parts = vec![Element::prose(text, Tone::Faint)];

    parts.extend(offer.map(|offer| Element::row(vec![offer, Element::Spread])));
    Element::scrolled(
        key,
        Element::around(24.0, 24.0, Element::page(Element::column(parts))),
    )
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

fn context_menu(snapshot: &Snapshot, sheet: &Sheet) -> Menus<Message> {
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

        vec![
            history,
            clipboard,
            vec![entry(
                Icon::List,
                common::select_all(),
                "ctrl+a",
                Message::SelectAll,
            )],
        ]
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
    })
}

fn text(editor: &Editor, sheet: &Sheet) -> Element<Message> {
    let tab = editor.focused();
    let snapshot = sheet.document.snapshot();
    let menu = context_menu(&snapshot, sheet);
    let key = format!("text-{tab:?}");

    let mut element = Element::editor(key, snapshot, move |action| Message::Edit(tab, action));

    if let Element::Editor(shown) = &mut element {
        shown.wraps = editor.choice.wraps;
        shown.is_numbered = editor.choice.is_numbered;
        shown.share = editor.choice.zoomed() as f32 / 100.0;
        shown.marked = editor.needle();
        shown.colouring = sheet.colouring.clone();
        shown.zoomed = Some(Rc::new(|notches: i32| Message::Zoom(-notches)));
        shown.menu = Some(menu);
    }

    element.takes(Message::Dropped)
}

fn written(editor: &Editor, sheet: &Sheet) -> Element<Message> {
    const FROM_THE_RIGHT: f32 = 16.0;
    const FROM_ABOVE: f32 = 8.0;

    let text = text(editor, sheet);
    let Bar::Find { replaces } = editor.bar else {
        return text;
    };

    text.under(vec![Afloat {
        place: Rc::new(|over, (width, _), measure| {
            (
                over.right() - width - measure.of(FROM_THE_RIGHT),
                over.y + measure.of(FROM_ABOVE),
            )
        }),
        inner: find_card(editor, replaces),
    }])
}

fn typing(
    key: String,
    text: &str,
    unless_typed: &str,
    takes_the_keys: bool,
    typed: fn(String) -> Message,
    entered: Message,
) -> Typing<Message> {
    Typing {
        key,
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: None,
        takes_the_keys,
        is_wide: true,
        selects: Some(text.len()),
        typed: Rc::new(typed),
        entered: Some(entered),
    }
}

fn tally_of(editor: &Editor) -> String {
    let finding = &editor.finding;

    match finding.tally {
        _ if finding.sought.is_empty() => String::new(),
        None => "…".to_owned(),
        Some(tally) if tally.count == 0 => words::not_found().to_owned(),
        Some(tally) => match tally.place {
            Some(place) => words::place_of(tally.count, place),
            None => words::found(tally.count),
        },
    }
}

fn find_card(editor: &Editor, replaces: bool) -> Element<Message> {
    const WIDE: f32 = 432.0;
    const FIELD: f32 = 208.0;
    const TALLY: f32 = 58.0;
    const TURN: f32 = 28.0;

    let finding = &editor.finding;
    let tally = tally_of(editor);
    let said = tally.clone();
    let toggles = vec![
        Toggle {
            text: "Aa".to_owned(),
            is_underlined: false,
            is_on: finding.matches_case,
            told: words::match_case().to_owned(),
            means: Message::MatchCase(!finding.matches_case),
        },
        Toggle {
            text: "ab".to_owned(),
            is_underlined: true,
            is_on: finding.whole_words,
            told: words::whole_words().to_owned(),
            means: Message::WholeWords(!finding.whole_words),
        },
    ];
    let turn = if replaces { Icon::Down } else { Icon::Right };
    let sought = typing(
        format!("find-{}", finding.number),
        &finding.sought,
        words::find(),
        true,
        Message::Seek,
        Message::FindNext,
    );
    let counted = Element::Drawn(Drawn {
        wide: Some(TALLY),
        tall: 20.0,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.raised).sized(Size::Small);

            on.middle(rect, &tally, ink);
        }),
    });

    let mut rows = vec![Element::around(
        0.0,
        1.0,
        Element::row(vec![
            sign(turn, words::replace(), Message::Replaces(!replaces)),
            Element::at_most(FIELD, Element::Toggled(sought, toggles)),
            counted.spoken(said),
            sign(Icon::Above, words::the_one_before(), Message::FindPrevious),
            sign(Icon::Below, words::the_next_one(), Message::FindNext),
            sign(Icon::Close, common::close(), Message::Dismiss),
        ]),
    )];

    if replaces {
        let with = typing(
            format!("with-{}", finding.number),
            &finding.with,
            words::replace_with(),
            false,
            Message::With,
            Message::ReplaceOne,
        );

        rows.push(Element::around(
            0.0,
            1.0,
            Element::row(vec![
                space(TURN),
                Element::at_most(FIELD, Element::Typing(with)),
                Element::button(words::replace(), Message::ReplaceOne),
                Element::button(words::all(), Message::ReplaceEverywhere)
                    .told(words::replace_all()),
            ]),
        ));
    }

    Element::Floating(WIDE, Box::new(Element::close(rows)))
}

fn indentation_told(indentation: Indentation) -> String {
    if indentation.uses_spaces {
        words::spaces_of(indentation.stop.columns())
    } else {
        words::tabs_of(indentation.stop.columns())
    }
}

const fn ending_told(ending: Ending) -> &'static str {
    match ending {
        Ending::Lf => "LF",
        Ending::CrLf => "CRLF",
        Ending::Cr => "CR",
    }
}

fn status(editor: &Editor, sheet: &Sheet) -> Element<Message> {
    const BESIDE: f32 = 6.0;
    const ABOVE: f32 = 2.0;

    let document = &sheet.document;
    let text = document.text();
    let head = document.selection().head;

    let place = words::line_column(text.column_of(head) + 1, text.line_of(head) + 1);
    let encoding = match sheet.format.encoding {
        Encoding::Utf8 { has_a_mark: false } => "UTF-8",
        Encoding::Utf8 { has_a_mark: true } => words::utf8_with_bom(),
        Encoding::Utf16 { is_big: false } => "UTF-16 LE",
        Encoding::Utf16 { is_big: true } => "UTF-16 BE",
        Encoding::OneByte(encoding) => encoding.name(),
    };
    let raising = |text: String, about: &str, leaf| quiet(text, None).raises(leaf).told(about);

    Element::around(
        BESIDE,
        ABOVE,
        Element::row(vec![
            raising(place, words::go_to_a_line(), GO_TO),
            Element::Spread,
            quiet(encoding, None),
            raising(
                indentation_told(document.indentation()),
                words::tabs_or_spaces(),
                INDENTATION,
            ),
            raising(
                ending_told(document.ending()).to_owned(),
                words::line_endings(),
                ENDINGS,
            ),
            raising(
                sheet.language().shown().to_owned(),
                words::language(),
                LANGUAGES,
            ),
            quiet(
                words::percent(editor.choice.zoomed()),
                Some(Message::UsualZoom),
            )
            .told(words::text_of_usual_size()),
        ]),
    )
}

fn start(editor: &Editor) -> Element<Message> {
    const PICTURE: f32 = 56.0;
    const LIST: f32 = 420.0;

    let centred = Element::middle;
    let keyed = |icon, text: &str, key: &str, is_main, means| {
        Element::Keyed(
            key.to_owned(),
            Box::new(Element::Button(Button {
                text: text.to_owned(),
                icon: Some(icon),
                is_main,
                means: Some(means),
            })),
        )
    };
    let mut parts = vec![Element::Spread];

    if let Some(picture) = editor.big_icon.clone() {
        parts.push(centred(Element::Picture(picture, PICTURE)));
        parts.push(Element::gap(12.0));
    }

    parts.extend([
        centred(Element::Text(Text {
            text: words::nothing_open().to_owned(),
            size: Size::Large,
            is_bold: true,
            tone: Tone::Plain,
        })),
        Element::gap(2.0),
        centred(Element::toned(words::open_start_or_drop(), Tone::Faint)),
        Element::gap(16.0),
        centred(Element::row(vec![
            keyed(
                Icon::FolderOpen,
                words::open_a_file(),
                "Ctrl+O",
                true,
                Message::Open,
            ),
            keyed(Icon::Plus, words::new_text(), "Ctrl+N", false, Message::New),
        ])),
    ]);

    if !editor.lately.is_empty() {
        let mut lately = vec![Element::around(12.0, 0.0, Element::label(words::recent()))];

        lately.extend(
            editor
                .lately
                .iter()
                .map(|file| lately_row(file, Message::OpenLately)),
        );
        parts.extend([
            Element::gap(22.0),
            Element::row(vec![
                Element::Spread,
                Element::at_most(LIST, Element::stacked(lately)),
                Element::Spread,
            ]),
        ]);
    }

    parts.push(Element::Spread);

    Element::stacked(vec![Element::scrolled("start", Element::stacked(parts))])
        .takes(Message::Dropped)
}

fn lately_row(file: &Lately, means: impl Fn(PathBuf) -> Message) -> Element<Message> {
    Element::Plate(Plate {
        picture: file.picture.clone(),
        about: file.folder.clone(),
        end: End::Told(file.when.clone()),
        means: Some(means(file.path.clone())),
        ..Plate::of(Icon::Page, file.name.clone())
    })
}

pub fn more(editor: &Editor) -> Vec<Vec<Entry<Message>>> {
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

pub fn lately(files: &[Lately]) -> Vec<Vec<Entry<Message>>> {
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

fn go_to(editor: &Editor) -> Element<Message> {
    const FIELD: f32 = 180.0;

    let line = typing(
        format!("line-{}", editor.finding.number),
        &editor.typed_line,
        words::line(),
        true,
        Message::Line,
        Message::GoThere,
    );

    Element::around(
        2.0,
        2.0,
        Element::close(vec![
            Element::row(vec![
                Element::at_most(FIELD, Element::Typing(line)),
                Element::main_button(words::go(), Message::GoThere),
            ]),
            Element::around(
                6.0,
                3.0,
                Element::Text(Text {
                    text: words::line_or_column().to_owned(),
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
            ),
        ]),
    )
}

fn choice(text: impl Into<String>, is_chosen: bool, means: Message) -> Element<Message> {
    let icon = if is_chosen { Icon::Check } else { Icon::Blank };

    Element::Entry(Entry {
        means,
        icon,
        text: text.into(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    })
}

pub fn languages_found(sought: &str) -> Vec<(&'static str, Option<Language>)> {
    let sought = sought.trim().to_lowercase();
    let all = [
        (words::automatic(), None),
        (Language::Plain.shown(), Some(Language::Plain)),
    ]
    .into_iter()
    .chain(Language::ALL.map(|language| (language.shown(), Some(language))));

    let (first, then): (Vec<_>, Vec<_>) = all
        .filter(|(name, _)| name.to_lowercase().contains(&sought))
        .partition(|(name, _)| name.to_lowercase().starts_with(&sought));

    first.into_iter().chain(then).collect()
}

fn language_list(editor: &Editor) -> Element<Message> {
    let sheet = editor.sheet();
    let chosen = sheet.chosen;
    let search = Element::Typing(Typing {
        key: "sought language".to_owned(),
        text: editor.sought_language.clone(),
        unless_typed: words::search_languages(Language::ALL.len() + 1),
        icon: Some(Icon::Search),
        takes_the_keys: true,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::SeekLanguage),
        entered: Some(Message::ChooseTheFirstFound),
    });
    let mut found = Vec::new();

    for (name, language) in languages_found(&editor.sought_language) {
        let means = Message::Choose(language);

        if language.is_some() {
            found.push(choice(name, chosen == language, means));
        } else {
            let icon = if chosen.is_none() {
                Icon::Check
            } else {
                Icon::Blank
            };

            found.push(Element::Entry(offered(
                icon,
                name,
                sheet.guessed.shown(),
                means,
            )));
            found.push(Element::Rule);
        }
    }

    Element::column(vec![
        search,
        Element::scrolled("languages", Element::stacked(found)),
    ])
}

fn indentation_list(sheet: &Sheet) -> Element<Message> {
    let now = sheet.document.indentation();
    let kinds = [(words::tabs(), false), (words::spaces(), true)].map(|(name, uses_spaces)| {
        let means = Message::IndentBy(Indentation { uses_spaces, ..now });

        choice(name, now.uses_spaces == uses_spaces, means)
    });
    let widths = TabStop::ALL.map(|stop| {
        let means = Message::IndentBy(Indentation { stop, ..now });

        choice(words::width_of(stop.columns()), now.stop == stop, means)
    });

    Element::column(
        kinds
            .into_iter()
            .chain([Element::Rule])
            .chain(widths)
            .collect(),
    )
}

fn ending_list(sheet: &Sheet) -> Element<Message> {
    let now = sheet.document.ending();
    let endings = [
        (words::lf_as_on_linux(), Ending::Lf),
        (words::crlf_as_on_windows(), Ending::CrLf),
    ];

    Element::column(
        endings
            .map(|(name, ending)| choice(name, now == ending, Message::EndLines(ending)))
            .into(),
    )
}

pub fn leaf(editor: &Editor, name: &str) -> Option<Leaf<Message>> {
    const TALLEST: f32 = 420.0;
    const TALLEST_LANGUAGES: f32 = 336.0;

    let (view, wide, tallest) = match name {
        LANGUAGES => (language_list(editor), 220.0, TALLEST_LANGUAGES),
        INDENTATION => (indentation_list(editor.sheet()), 210.0, TALLEST),
        ENDINGS => (ending_list(editor.sheet()), 210.0, TALLEST),
        GO_TO => (go_to(editor), 244.0, TALLEST),
        _ => return None,
    };

    Some(Leaf {
        view,
        wide,
        tallest,
    })
}
