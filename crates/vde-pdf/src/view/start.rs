use std::rc::Rc;

use vde_toolkit::{
    Afloat, Area, Button, Drawn, Element, Ground, Menus, Room, Sign, Slab, SlabGround, Text, Tone,
    Way, Wide,
    widgets::{Icon, Ink, Rect, Size},
};
use vde_words::common;

use crate::{
    app::{Message, Reader},
    paint::rounded_picture,
    places::Lately,
    view::{format_number, offered},
    words,
};

const PAD_X: f32 = 32.0;
const PAD_Y: f32 = 28.0;
const NARROW_PAD_X: f32 = 16.0;
const NARROW_PAD_Y: f32 = 20.0;
const GRID_GAP: f32 = 20.0;
const COVER_RATIO: f32 = 1018.0 / 720.0;

pub fn page(reader: &Reader) -> Element<Message> {
    let (pad_x, pad_y) = if reader.is_narrow {
        (NARROW_PAD_X, NARROW_PAD_Y)
    } else {
        (PAD_X, PAD_Y)
    };

    let open_button = Element::Button(Button {
        text: words::open_a_document().to_owned(),
        icon: Some(Icon::FolderOpen),
        is_main: true,
        means: Some(Message::Open),
    });
    let header = Element::row(vec![
        Element::Text(Text {
            text: words::pdf_reader().to_owned(),
            size: Size::Large,
            tone: Tone::Plain,
            is_bold: true,
        }),
        Element::Spread,
        open_button,
    ]);

    let text_scale = (reader.own.share_of_the_text() as f32).max(1.0);
    let details_tall = (26.0 + 34.0 * text_scale).ceil();

    let body = if reader.lately.is_empty() {
        empty_state(reader, header, (pad_x, pad_y))
    } else {
        let cols = if reader.is_narrow { 2 } else { 4 };
        let card_width = ((reader.window_width - 2.0 * pad_x - (cols - 1) as f32 * GRID_GAP)
            / cols as f32)
            .max(120.0);
        let cover_height = (card_width * COVER_RATIO).round();

        let heading = Element::Text(Text {
            text: words::recent().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: true,
        });

        let mut rows = Vec::new();

        for chunk in reader.lately.chunks(cols) {
            let mut cells: Vec<Element<Message>> = chunk
                .iter()
                .map(|file| recent_card(file, cover_height, details_tall))
                .collect();

            while cells.len() < cols {
                cells.push(Element::Spread);
            }

            rows.push(Element::Several(Way::Apart(GRID_GAP as u16), cells));
        }

        let content = Element::with_room(
            Room {
                before: pad_x,
                after: pad_x,
                above: pad_y,
                below: pad_y,
            },
            Element::stacked(vec![
                header,
                Element::gap(22.0),
                heading,
                Element::gap(10.0),
                Element::Several(Way::Down, rows),
            ]),
        );

        Element::scrolled("start", content)
    };

    let mut page = Element::stacked(vec![body]).takes(Message::ToOpen);

    if let Some(banner) = undo_banner(reader) {
        page = page.under(vec![banner]);
    }

    page
}

fn empty_state(
    reader: &Reader,
    header: Element<Message>,
    (pad_x, pad_y): (f32, f32),
) -> Element<Message> {
    const PICTURE: f32 = 56.0;
    const ABOVE_THE_MIDDLE: f32 = 40.0;

    let mut middle = vec![Element::Spread];

    if let Some(picture) = reader.big_icon.clone() {
        middle.push(Element::middle(Element::Picture(picture, PICTURE)));
        middle.push(Element::gap(12.0));
    } else {
        middle.push(Element::middle(Element::Alone(Icon::Page, 32.0)));
        middle.push(Element::gap(12.0));
    }

    middle.extend([
        Element::middle(Element::Text(Text {
            text: words::nothing_open().to_owned(),
            size: Size::Plain,
            tone: Tone::Plain,
            is_bold: true,
        })),
        Element::gap(4.0),
        Element::middle(Element::toned(words::open_or_drop(), Tone::Faint)),
        Element::gap(ABOVE_THE_MIDDLE),
        Element::Spread,
    ]);

    Element::with_room(
        Room {
            before: pad_x,
            after: pad_x,
            above: pad_y,
            below: pad_y,
        },
        Element::stacked(vec![header, Element::stacked(middle)]),
    )
}

fn recent_card(file: &Lately, cover_height: f32, details_tall: f32) -> Element<Message> {
    let cover = file.cover.clone();
    let title = file.title.clone();
    let subtitle = if file.pages > 0 {
        words::page_of(format_number(file.page + 1), format_number(file.pages))
    } else {
        file.when.clone()
    };
    let share = if file.pages > 0 {
        ((file.page + 1) as f32 / file.pages as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let picture = Element::Drawn(Drawn {
        wide: None,
        tall: cover_height,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let radius = on.of(5.0);
            let thin = on.thin();

            on.fill(rect, wear.raised, radius);

            if let Some(picture) = &cover {
                rounded_picture((rect, picture), (radius, wear.ground), on);
            } else {
                on.icon_within(rect, 28.0, Icon::Page, wear.faint, wear.raised);
            }

            on.border(rect, wear.line, radius, thin);
        }),
    });

    let details = Element::Drawn(Drawn {
        wide: None,
        tall: details_tall,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let top = rect.y + on.of(10.0);
            let plain_h = on.measure.letters(Size::Plain).height;
            let small_h = on.measure.letters(Size::Small).height;

            let title_rect = Rect::new(rect.x, top, rect.width, plain_h);
            let fitted_title = on.measure.fitted_as(Size::Plain, true, &title, rect.width);

            on.left(
                title_rect,
                &fitted_title,
                Ink::of(wear.text, wear.ground).bold(),
            );

            let sub_rect = Rect::new(rect.x, top + plain_h + on.of(2.0), rect.width, small_h);
            let fitted_sub = on.measure.fitted_in(Size::Small, &subtitle, rect.width);

            on.left(
                sub_rect,
                &fitted_sub,
                Ink::of(wear.faint, wear.ground).small(),
            );

            let bar_h = on.of(3.0).max(2.0);
            let bar_y = (sub_rect.bottom() + on.of(7.0)).round();

            let bar = Rect::new(rect.x, bar_y, rect.width, bar_h);
            let radius = bar_h / 2.0;

            on.fill(bar, wear.lifted, radius);

            if share > 0.0 {
                let filled_w = (rect.width * share).round().max(bar_h);

                on.fill(
                    Rect {
                        width: filled_w.min(rect.width),
                        ..bar
                    },
                    wear.accent,
                    radius,
                );
            }
        }),
    });

    Element::from(Area {
        key: format!("recent-{}", file.path.display()),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 0.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: true,
        means: Some(Message::OpenLately(file.path.clone())),
        menu: Some(recent_menu(file.path.clone())),
        told: None,
        inner: Element::stacked(vec![picture, details]),
    })
}

fn recent_menu(path: std::path::PathBuf) -> Menus<Message> {
    Rc::new(move || {
        vec![
            vec![
                offered(
                    Icon::FolderOpen,
                    common::open(),
                    "",
                    Message::OpenLately(path.clone()),
                ),
                offered(
                    Icon::Folder,
                    words::show_in_files(),
                    "",
                    Message::ShowInFiles(path.clone()),
                ),
            ],
            vec![offered(
                Icon::Trash,
                words::remove_from_recent(),
                "",
                Message::RemoveLately(path.clone()),
            )],
        ]
    })
}

fn undo_banner(reader: &Reader) -> Option<Afloat<Message>> {
    let removed = reader.removed_lately.as_ref()?;
    let label = words::removed_from_recent(removed.title.clone());

    let inner = Element::from(Slab {
        ground: SlabGround::Raised,
        corner: 10.0,
        around: Room {
            before: 14.0,
            after: 6.0,
            above: 6.0,
            below: 6.0,
        },
        inner: Element::from(Area {
            wide: Wide::Snug,
            ..Area::of(
                "undo-recent-bar",
                Element::apart(
                    10,
                    vec![
                        Element::text(label),
                        Element::button(common::undo(), Message::UndoRemoveLately),
                        Element::Sign(Sign {
                            means: Some(Message::DismissUndo),
                            ..Sign::of(Icon::Close)
                        })
                        .told(common::close()),
                    ],
                ),
            )
        }),
    });

    Some(Afloat {
        inner,
        place: Rc::new(|over, size, measure| {
            let x = over.x + (over.width - size.0) / 2.0;
            let y = over.bottom() - size.1 - measure.of(14.0);

            (x, y)
        }),
    })
}
