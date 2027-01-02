use std::{rc::Rc, sync::Arc};

use vde_toolkit::{
    Branch, Chosen, Drawn, Element, Leaf, Many, Picks, Way,
    widgets::{Icon, Ink, Rect, mixed},
};

use crate::{
    app::{Message, Reader},
    contents::Contents,
    paper::Paper,
    view::format_number,
    words,
};

pub const LEAF: &str = "contents";
const WIDE: f32 = 340.0;
const TALLEST: f32 = 460.0;
const ROW: f32 = 32.0;

pub fn leaf(reader: &Reader, paper: &Paper) -> Leaf<Message> {
    let wide = if reader.is_narrow {
        (reader.window_width - 16.0).clamp(240.0, WIDE)
    } else {
        WIDE
    };

    let Some(contents) = &paper.contents else {
        return empty_leaf(wide);
    };

    if contents.is_empty() {
        return empty_leaf(wide);
    }

    let chosen_chapter = paper.chapter();
    let chosen_row = chosen_chapter.and_then(|chapter| contents.row_that_shows(chapter));
    let progress = chosen_chapter.map(|chapter| {
        let (start, end) = contents.section_range(chapter, paper.pages());

        paper.section_progress(start, end)
    });

    let text_scale = (reader.own.share_of_the_text() as f32).max(1.0);
    let row_tall = (ROW * text_scale).ceil();
    let rows = Arc::clone(&contents.rows);
    let listed = Rc::new(contents.clone());
    let tall = (contents.rows.len() as f32 * row_tall).min(TALLEST);

    let many = Element::Many(Many {
        count: contents.rows.len(),
        wide: None,
        tall: row_tall,
        is_a_table: true,
        made: Rc::new(move |row| {
            let is_chosen = chosen_row == Some(row);

            chapter_row(
                &listed,
                row,
                row_tall,
                is_chosen,
                progress.filter(|_| is_chosen),
            )
        }),
        picks: Some(Picks {
            chosen: Rc::new(chosen_row.map(Chosen::only).unwrap_or_default()),
            has_the_keys: true,
            said: Rc::new(Message::PickedChapter),
            menu: None,
            gives: None,
        }),
        naming: None,
        named: Some(Rc::new(move |row| rows.get(row).map_or(0, |at| *at as u64))),
    });

    Leaf {
        view: Element::as_tall_as(tall, Element::scrolled("contents", many)),
        wide,
        tallest: TALLEST,
    }
}

fn empty_leaf(wide: f32) -> Leaf<Message> {
    const EMPTY_TALL: f32 = 160.0;

    let view = Element::as_tall_as(
        EMPTY_TALL,
        Element::stacked(vec![
            Element::Spread,
            Element::Hollow(
                Icon::List,
                words::no_contents().to_owned(),
                words::no_contents_about().to_owned(),
            ),
            Element::Spread,
        ]),
    );

    Leaf {
        view,
        wide,
        tallest: EMPTY_TALL,
    }
}

fn chapter_row(
    contents: &Contents,
    row: usize,
    row_tall: f32,
    is_chosen: bool,
    progress: Option<f32>,
) -> Element<Message> {
    const LEFT_PAD: f32 = 8.0;
    const CARET_WIDE: f32 = 12.0;
    const AFTER_CARET: f32 = 8.0;
    const CHILD_STEP: f32 = 20.0;

    let Some(at) = contents.rows.get(row).copied() else {
        return Element::Spread;
    };
    let chapter = &contents.chapters[at];
    let has_parts = contents.has_parts(at);
    let is_unfolded = contents.is_unfolded(at);
    let depth = usize::from(chapter.depth);

    let branch = Branch {
        name: chapter.title.clone(),
        depth,
        parent: contents.parent_of(row),
        unfolds: has_parts.then(|| (is_unfolded, Message::Unfolds(at))),
        tick: None,
    };

    let title = chapter.title.clone();
    let page = chapter
        .page
        .map(|page| format_number(page + 1))
        .unwrap_or_default();
    let is_bold = has_parts && is_unfolded;

    let content = Element::Drawn(Drawn {
        wide: None,
        tall: row_tall,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let right_pad = on.of(9.0);
            let gap = on.of(8.0);
            let behind = if is_chosen {
                mixed(wear.raised, wear.accent, 0.19)
            } else {
                wear.raised
            };
            let title_colour = if is_chosen {
                wear.accent_ink
            } else {
                wear.text
            };
            let page_colour = if is_chosen {
                wear.accent_ink
            } else {
                wear.faint
            };

            let page_w = if page.is_empty() {
                0.0
            } else {
                on.measure.width_of(&page).ceil()
            };
            let title_w =
                (rect.width - right_pad - if page.is_empty() { 0.0 } else { page_w + gap })
                    .max(0.0);

            let title_ink = Ink::of(title_colour, behind).bold_if(is_bold);
            let fitted = on
                .measure
                .fitted_as(title_ink.size, is_bold, &title, title_w);

            on.left(
                Rect {
                    width: title_w,
                    ..rect
                },
                &fitted,
                title_ink,
            );

            if !page.is_empty() {
                on.right(
                    Rect {
                        x: rect.right() - right_pad - page_w,
                        width: page_w,
                        ..rect
                    },
                    &page,
                    Ink::of(page_colour, behind),
                );
            }

            if let Some(share) = progress {
                let bar_h = on.of(2.0).max(1.0);
                let bar_w = (rect.width - right_pad).max(0.0);
                let bar_y = (rect.bottom() - on.of(2.0) - bar_h).round();

                let track = Rect::new(rect.x, bar_y, bar_w, bar_h);
                let radius = bar_h / 2.0;

                on.fill(track, mixed(behind, wear.accent, 0.26), radius);

                let filled_w = (bar_w * share.clamp(0.0, 1.0)).round();

                if filled_w > 0.0 {
                    on.fill(
                        Rect {
                            width: filled_w.max(bar_h),
                            ..track
                        },
                        wear.accent,
                        radius,
                    );
                }
            }
        }),
    });

    let mut parts = Vec::new();

    if depth == 0 {
        parts.push(Element::blank(LEFT_PAD, 1.0));

        if has_parts {
            parts.push(Element::Unfolds(is_unfolded, Message::Unfolds(at)));
        } else {
            parts.push(Element::blank(CARET_WIDE, 1.0));
        }

        parts.push(Element::blank(AFTER_CARET, 1.0));
    } else if has_parts {
        let lead = LEFT_PAD + depth as f32 * CHILD_STEP - CARET_WIDE;

        parts.push(Element::blank(lead.max(LEFT_PAD), 1.0));
        parts.push(Element::Unfolds(is_unfolded, Message::Unfolds(at)));
        parts.push(Element::blank(AFTER_CARET, 1.0));
    } else {
        let indent = LEFT_PAD + CARET_WIDE + AFTER_CARET + (depth - 1) as f32 * CHILD_STEP;

        parts.push(Element::blank(indent, 1.0));
    }

    parts.push(content);

    Element::Branch(
        Box::new(branch),
        Box::new(Element::Several(Way::Joined, parts)),
    )
}
