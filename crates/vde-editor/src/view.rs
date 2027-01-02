use std::rc::Rc;

use vde_toolkit::{
    Answer, Answered, Dialog, Element, Emblem, Leaf, Margin, OnTheFoot, Rows, Tone, config,
    sheet::{Change, POINTS, Reach, Sheet as Page},
    widgets::{Icon, TabId},
};
use vde_words::common;

use crate::{
    app::{Bar, Editor, Message, Sheet, State},
    words,
};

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
        return recent::page(editor);
    }

    let sheet = editor.sheet();
    let mut parts = Vec::new();

    parts.extend(
        sheet
            .warning
            .as_ref()
            .map(|warning| warning::strip(sheet, warning)),
    );

    match &sheet.state {
        State::Reading => parts.push(said("reading", words::reading().to_owned(), None)),

        State::Asking { foreign, chosen } => {
            parts.push(encoding::page(editor, foreign, *chosen));
        }

        State::Refused(why) => parts.push(said(
            "refused",
            words::cannot_be_opened(sheet.name(), why),
            Some(Element::button(common::close(), Message::CloseTheTab)),
        )),

        State::Ready => {
            if let Bar::Find { replaces } = editor.bar {
                parts.push(find::strip(editor, replaces));
            }

            parts.push(text(editor, sheet));
            parts.push(foot::of(editor, sheet));
        }
    }

    Element::stacked(parts)
}

pub fn asks_to_save(editor: &Editor) -> Option<Dialog<Message>> {
    let sheet = editor
        .closing
        .filter(|closing| *closing == editor.focused())
        .map(|_| editor.sheet())?;

    let body = Element::asked(
        editor
            .picture_of(sheet)
            .map_or(Emblem::Sign(Icon::Page), Emblem::Picture),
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

fn said(key: &str, text: String, offer: Option<Element<Message>>) -> Element<Message> {
    let mut parts = vec![Element::prose(text, Tone::Faint)];

    parts.extend(offer.map(|offer| Element::row(vec![offer, Element::Spread])));
    Element::scrolled(
        key,
        Element::around(24.0, 24.0, Element::page(Element::column(parts))),
    )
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

fn text(editor: &Editor, sheet: &Sheet) -> Element<Message> {
    let tab = editor.focused();
    let snapshot = sheet.document.snapshot();
    let menu = menus::of_the_page(&snapshot, sheet);
    let key = format!("text-{tab:?}");

    let mut element = Element::editor(key.clone(), snapshot, move |action| {
        Message::Edit(tab, action)
    });

    if let Element::Editor(shown) = &mut element {
        shown.wraps = editor.choice.wraps;
        shown.is_numbered = editor.choice.is_numbered;
        shown.share = editor.choice.zoomed() as f32 / 100.0;
        shown.marked = editor.needle();
        shown.colouring = sheet.colouring.clone();
        shown.zoomed = Some(Rc::new(|notches: i32| Message::Zoom(-notches)));
        shown.menu = Some(menu);
        shown.margin = Rc::new(margin(editor, sheet, tab));
    }

    Element::gliding(key, element.called(sheet.name()).takes(Message::Dropped))
}

fn margin(editor: &Editor, sheet: &Sheet, tab: TabId) -> Margin<Message> {
    let beside = sheet.watched.beside();
    let edges = [sheet.watched.edges(), editor.finding.edges.clone()]
        .into_iter()
        .flatten()
        .collect();
    let becomes = matches!(editor.bar, Bar::Find { replaces: true })
        .then(|| editor.finding.with.clone())
        .filter(|with| !with.is_empty());

    Margin {
        has_room_for_notes: true,
        notes: sheet.watched.notes(),
        noted: Some(Rc::new(move |line| Message::ShowChange(tab, line))),
        edges,
        tints: beside
            .map(|beside| beside.tints.clone())
            .unwrap_or_default(),
        tints_named: words::mine().to_owned(),
        between: beside.map(|beside| beside.between.clone()),
        becomes,
        hung: change::hung(editor, sheet),
        shows_at_most: None,
    }
}

pub fn leaf(editor: &Editor, name: &str) -> Option<Leaf<Message>> {
    (name == GO_TO).then(|| Leaf {
        view: foot::leaf(editor),
        wide: 244.0,
        tallest: 420.0,
    })
}

mod change;
mod encoding;
mod find;
mod foot;
pub mod menus;
mod recent;
mod told;
mod warning;
