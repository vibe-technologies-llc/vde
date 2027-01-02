use std::rc::Rc;

use vde_toolkit::{
    Area, BarButton, Drawn, Element, FieldEnd, Ground, Leads, Menus, OwnAsked, Room, Sign, Text,
    Tone, Typing, Way, Wide,
    config::{PageColours, PageFit, PageLayout},
    widgets::{Entry, Icon, Rect, Size},
};
use vde_words::common;

use crate::{
    app::{Message, Reader},
    paper::{Paper, Zoom},
    view::{CONTENTS, format_number, offered, tally_of},
    words,
};

pub const HEIGHT: f32 = 46.0;
const BUTTON_HEIGHT: f32 = 28.0;
const CARET: f32 = 10.0;
const FIELD_WIDE: f32 = 300.0;
const NARROW_FIELD_WIDE: f32 = 180.0;
const PAGE_FIELD_WIDE: f32 = 112.0;

pub fn bar(reader: &Reader, paper: &Paper) -> Element<Message> {
    if paper.finding.is_open {
        search_bar(reader, paper)
    } else {
        title_bar(reader, paper)
    }
}

fn title_bar(reader: &Reader, paper: &Paper) -> Element<Message> {
    let left_pad = 8.0;
    let right_pad = if reader.is_narrow { 6.0 } else { 8.0 };

    let title = place_button(reader, paper);
    let page = page_indicator(reader, paper);

    let search = icon_button(
        Icon::Search,
        &format!("{}\tCtrl+F", words::find()),
        Some(Message::Find),
        None,
    );
    let more = icon_button(
        Icon::More,
        words::more(),
        None,
        Some(more_menu(reader, paper)),
    );

    let mut items = vec![
        title,
        Element::blank(2.0, 1.0),
        page,
        Element::Spread,
        search,
    ];

    if !reader.is_narrow {
        items.push(view_button(reader, paper));
    }

    items.push(more);

    Element::from(Area {
        key: "pdf-head".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: HEIGHT,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::with_room(
            Room {
                before: left_pad,
                after: right_pad,
                above: 0.0,
                below: 0.0,
            },
            Element::Several(Way::Apart(2), items),
        ),
    })
}

fn place_button(reader: &Reader, paper: &Paper) -> Element<Message> {
    let (parent, section) = paper.heading();
    let parent = (!reader.is_narrow).then_some(parent).flatten();
    let is_open = reader.open_leaf == Some(CONTENTS);
    let title_label = section.clone();

    let text_scale = (reader.own.share_of_the_text() as f32).max(1.0);
    let max_wide = if reader.is_narrow {
        (reader.window_width - 130.0 * text_scale).max(120.0)
    } else if paper.two_pages_shown().is_some() {
        (reader.window_width - 360.0 * text_scale).max(180.0)
    } else {
        (reader.window_width - 320.0 * text_scale).max(180.0)
    };

    let mut parts = Vec::new();

    if let Some(parent_text) = parent {
        parts.push(Element::Text(Text {
            text: parent_text,
            size: Size::Plain,
            tone: Tone::Faint,
            is_bold: false,
        }));
        parts.push(Element::Alone(Icon::Right, CARET));
    }

    parts.push(Element::Text(Text {
        text: section,
        size: Size::Title,
        tone: Tone::Plain,
        is_bold: true,
    }));
    parts.push(Element::Alone(Icon::Down, CARET));

    let area = Element::from(Area {
        key: "pdf-place".to_owned(),
        ground: if is_open {
            Ground::Button
        } else {
            Ground::Clear
        },
        wide: Wide::Snug,
        least: BUTTON_HEIGHT,
        around: (8.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(Message::ShowContents),
        menu: None,
        told: Some(words::contents().to_owned()),
        inner: Element::Several(Way::Fitted, parts),
    });

    Element::at_most(max_wide, area)
        .called(title_label)
        .raises(CONTENTS)
}

fn page_indicator(reader: &Reader, paper: &Paper) -> Element<Message> {
    if reader.is_editing_page {
        let typing = Typing {
            key: format!("page-{}", reader.page_edit_number),
            text: reader.typed_page.clone(),
            unless_typed: (paper.page() + 1).to_string(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: Some(reader.typed_page.len()),
            typed: Rc::new(Message::PageTyped),
            entered: Some(Message::GoThere),
        };
        let end = FieldEnd::Told(format!("/ {}", format_number(paper.pages())));

        let text_scale = (reader.own.share_of_the_text() as f32).max(1.0);

        return Element::from(Area {
            key: "page-edit-box".to_owned(),
            wide: Wide::Fixed((PAGE_FIELD_WIDE * text_scale).ceil()),
            ..Area::of("page-edit-box", Element::Typing(typing).ended(end))
        });
    }

    let label = if reader.is_narrow {
        format_number(paper.page() + 1)
    } else if let Some((first, second)) = paper.two_pages_shown() {
        words::pages_and_of(
            format_number(first + 1),
            format_number(second + 1),
            format_number(paper.pages()),
        )
    } else {
        words::page_of(
            format_number(paper.page() + 1),
            format_number(paper.pages()),
        )
    };

    Element::from(Area {
        key: "page-indicator".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Snug,
        least: BUTTON_HEIGHT,
        around: (6.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(Message::GoTo),
        menu: None,
        told: Some(format!("{}\tCtrl+L", words::go_to_a_page())),
        inner: Element::Text(Text {
            text: label,
            size: Size::Plain,
            tone: Tone::Faint,
            is_bold: false,
        }),
    })
}

fn search_bar(reader: &Reader, paper: &Paper) -> Element<Message> {
    let needle = &paper.finding.needle;
    let tally = tally_of(paper);
    let field_wide = if reader.is_narrow {
        NARROW_FIELD_WIDE
    } else {
        FIELD_WIDE
    };

    let typing = Typing {
        key: format!("find-{}", reader.finding_number),
        text: needle.text.clone(),
        unless_typed: words::find().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: true,
        is_wide: true,
        selects: Some(needle.text.len()),
        typed: Rc::new(Message::Seek),
        entered: Some(Message::FindNext),
    };
    let field = Element::from(Area {
        key: "find-field-box".to_owned(),
        wide: Wide::Fixed(field_wide),
        ..Area::of(
            "find-field-box",
            Element::Typing(typing)
                .ended(FieldEnd::Told(tally.clone()))
                .spoken(tally),
        )
    });

    let prev = icon_button(
        Icon::Up,
        words::the_one_before(),
        Some(Message::FindPrevious),
        None,
    );
    let next = icon_button(
        Icon::Down,
        words::the_next_one(),
        Some(Message::FindNext),
        None,
    );
    let close = icon_button(
        Icon::Close,
        &format!("{}\tEsc", words::close_the_bar()),
        Some(Message::Dismiss),
        None,
    );

    let mut items = vec![field, prev, next];

    if !reader.is_narrow {
        items.push(separator());
        items.push(search_toggle(
            "match-case",
            words::match_case(),
            needle.minds_case,
            Message::MatchCase(!needle.minds_case),
        ));
        items.push(search_toggle(
            "whole-words",
            words::whole_words(),
            needle.is_a_whole_word,
            Message::WholeWords(!needle.is_a_whole_word),
        ));
    }

    items.push(Element::Spread);
    items.push(close);

    Element::from(Area {
        key: "pdf-search-head".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: HEIGHT,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::with_room(
            Room {
                before: 10.0,
                after: 8.0,
                above: 0.0,
                below: 0.0,
            },
            Element::Several(Way::Apart(2), items),
        ),
    })
}

fn search_toggle(key: &str, label: &str, is_on: bool, means: Message) -> Element<Message> {
    Element::from(Area {
        key: key.to_owned(),
        ground: Ground::Clear,
        wide: Wide::Snug,
        least: BUTTON_HEIGHT,
        around: (10.0, 0.0),
        is_chosen: is_on,
        is_from_the_top: false,
        means: Some(means),
        menu: None,
        told: None,
        inner: Element::Text(Text {
            text: label.to_owned(),
            size: Size::Plain,
            tone: if is_on { Tone::Accent } else { Tone::Faint },
            is_bold: false,
        }),
    })
}

fn separator() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(13.0),
        tall: BUTTON_HEIGHT,
        draw: Rc::new(|rect, on| {
            let line = Rect::new(
                (rect.x + rect.width / 2.0).round(),
                (rect.y + (rect.height - on.of(18.0)) / 2.0).round(),
                on.thin(),
                on.of(18.0),
            );

            on.fill(line, on.wear.line, 0.0);
        }),
    })
}

fn icon_button(
    icon: Icon,
    told: &str,
    means: Option<Message>,
    menu: Option<Menus<Message>>,
) -> Element<Message> {
    Element::Sign(Sign {
        means,
        menu,
        ..Sign::of(icon)
    })
    .told(told)
}

fn view_button(reader: &Reader, paper: &Paper) -> Element<Message> {
    let label = match paper.zoom {
        Zoom::Fit(PageFit::Width) => words::fit_width().to_owned(),
        Zoom::Fit(PageFit::Page) => words::fit_page().to_owned(),
        Zoom::Fit(PageFit::ActualSize) => words::actual_size().to_owned(),
        Zoom::At(share) => words::percent((share * 100.0).round() as u32),
    };

    Element::BarButton(BarButton {
        icon: None,
        swatch: None,
        text: label,
        is_chosen: false,
        is_main: false,
        is_small: false,
        leads: Leads::ToAList,
        means: None,
        menu: Some(view_menu(reader, paper)),
    })
    .told(words::view())
}

pub fn view_menu(reader: &Reader, paper: &Paper) -> Menus<Message> {
    let zoom = paper.zoom;
    let percent = (paper.share() * 100.0).round() as u32;
    let pdf = reader.own.now().pdf;

    Rc::new(move || {
        let pick = |text: &str, is_chosen: bool, key: &str, means: Message| {
            let icon = if is_chosen { Icon::Check } else { Icon::Blank };

            offered(icon, text, key, means)
        };

        let mut zoom_group = vec![
            pick(
                words::fit_width(),
                zoom == Zoom::Fit(PageFit::Width),
                "ctrl+2",
                Message::Zoom(Zoom::Fit(PageFit::Width)),
            ),
            pick(
                words::fit_page(),
                zoom == Zoom::Fit(PageFit::Page),
                "ctrl+1",
                Message::Zoom(Zoom::Fit(PageFit::Page)),
            ),
            pick(
                words::actual_size(),
                zoom == Zoom::Fit(PageFit::ActualSize),
                "ctrl+0",
                Message::Zoom(Zoom::Fit(PageFit::ActualSize)),
            ),
        ];

        if matches!(zoom, Zoom::At(_)) {
            zoom_group.push(pick(
                &words::percent(percent),
                true,
                "",
                Message::Zoom(zoom),
            ));
        }

        let stepping = vec![
            offered(
                Icon::Plus,
                words::zoom_in(),
                "ctrl++",
                Message::Closer(true),
            ),
            offered(
                Icon::Minus,
                words::zoom_out(),
                "ctrl+-",
                Message::Closer(false),
            ),
        ];

        let layout_group = vec![
            pick(
                words::one_page(),
                pdf.layout == PageLayout::One,
                "",
                Message::Layout(PageLayout::One),
            ),
            pick(
                words::two_pages(),
                pdf.layout == PageLayout::Two,
                "",
                Message::Layout(PageLayout::Two),
            ),
            pick(
                words::two_pages_cover_first(),
                pdf.layout == PageLayout::TwoAfterTheCover,
                "",
                Message::Layout(PageLayout::TwoAfterTheCover),
            ),
        ];

        let colour_group = vec![
            pick(
                words::original_page_colors(),
                pdf.colours == PageColours::Original,
                "",
                Message::Colours(PageColours::Original),
            ),
            pick(
                words::dark_pages(),
                pdf.colours == PageColours::Dark,
                "",
                Message::Colours(PageColours::Dark),
            ),
            pick(
                words::same_as_system(),
                pdf.colours == PageColours::LikeTheDesktop,
                "",
                Message::Colours(PageColours::LikeTheDesktop),
            ),
        ];

        vec![zoom_group, stepping, layout_group, colour_group]
    })
}

fn more_menu(reader: &Reader, paper: &Paper) -> Menus<Message> {
    let has_chosen = paper.has_chosen();
    let is_narrow = reader.is_narrow;
    let narrow_view = is_narrow.then(|| view_menu(reader, paper));

    Rc::new(move || {
        let files = vec![
            offered(
                Icon::FolderOpen,
                words::open_a_document_more(),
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

        let mut edit = Vec::new();

        if has_chosen {
            edit.push(offered(Icon::Copy, common::copy(), "ctrl+c", Message::Copy));
        }

        edit.push(offered(
            Icon::Letters,
            common::select_all(),
            "ctrl+a",
            Message::SelectAll,
        ));
        edit.push(offered(
            Icon::Bend,
            words::go_to_a_page(),
            "ctrl+l",
            Message::GoTo,
        ));

        let program = vec![
            offered(
                Icon::Settings,
                common::settings(),
                "ctrl+,",
                OwnAsked::Open.into(),
            ),
            offered(Icon::Info, words::about_pdf_reader(), "", Message::About),
        ];

        let mut groups = vec![files, edit];

        if let Some(view) = &narrow_view {
            groups.extend(view());
        }

        groups.push(program);
        groups
    })
}
