use std::{rc::Rc, sync::Arc};

use vde_toolkit::{
    Afloat, Area, Drawn, Element, Ground, Room, Slab, SlabGround, Text, Tone, Wide,
    widgets::{Rect, Size, mixed},
};

use crate::{
    app::{Message, Reader},
    contents::TopChapter,
    paint,
    paper::Paper,
    view::format_number,
    words,
};

pub const WIDTH: f32 = 40.0;
pub const MARGIN: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChapterStroke {
    pub top: i32,
    pub height: i32,
    pub is_current: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitStroke {
    pub top: i32,
    pub is_current: bool,
}

pub fn chapter_strokes(
    chapters: &[TopChapter],
    total_pages: u32,
    current_top: Option<usize>,
    track_pixels: i32,
) -> Vec<ChapterStroke> {
    if track_pixels <= 0 {
        return Vec::new();
    }

    if chapters.is_empty() || total_pages == 0 {
        return vec![ChapterStroke {
            top: 0,
            height: track_pixels,
            is_current: false,
        }];
    }

    let pages = total_pages as f32;
    let height_f = track_pixels as f32;
    let mut strokes: Vec<ChapterStroke> =
        Vec::with_capacity(chapters.len().min(track_pixels as usize));

    for chapter in chapters {
        let end_page = chapter
            .end_page
            .min(total_pages)
            .max(chapter.start_page + 1)
            .min(total_pages);
        let start = ((chapter.start_page as f32 / pages) * height_f).round() as i32;
        let end = ((end_page as f32 / pages) * height_f).round() as i32;
        let top = (start + 1).clamp(0, track_pixels.saturating_sub(1));

        let bottom = (end - 2).clamp(top + 1, track_pixels);
        let is_current = current_top == Some(chapter.index);

        if let Some(last) = strokes.last_mut() {
            let last_bottom = last.top + last.height;

            if top <= last_bottom {
                if last.is_current == is_current {
                    last.height = (bottom - last.top).max(last.height);
                    continue;
                }

                if is_current {
                    if last.top < top {
                        last.height = (top - last.top).max(1);
                    } else {
                        strokes.pop();
                    }
                } else {
                    let shifted = last_bottom + 1;

                    if shifted >= bottom || shifted >= track_pixels {
                        continue;
                    }

                    strokes.push(ChapterStroke {
                        top: shifted,
                        height: (bottom - shifted).max(1),
                        is_current,
                    });
                    continue;
                }
            }
        }

        strokes.push(ChapterStroke {
            top,
            height: (bottom - top).max(1),
            is_current,
        });
    }

    strokes
}

pub fn hit_strokes(
    hit_pages: impl Iterator<Item = u32>,
    total_pages: u32,
    current_page: Option<u32>,
    track_pixels: i32,
) -> Vec<HitStroke> {
    if track_pixels <= 0 || total_pages == 0 {
        return Vec::new();
    }

    let pages = total_pages as f32;
    let height_f = track_pixels as f32;
    let mut strokes: Vec<HitStroke> = Vec::new();

    for page in hit_pages {
        let top = ((page as f32 / pages) * height_f)
            .round()
            .clamp(0.0, (track_pixels - 1) as f32) as i32;
        let is_current = current_page == Some(page);

        if let Some(last) = strokes.last_mut()
            && top <= last.top + 1
        {
            if is_current {
                last.top = top;
                last.is_current = true;
            }

            continue;
        }

        strokes.push(HitStroke { top, is_current });
    }

    strokes
}

pub fn bar(reader: &Reader, paper: &Paper) -> Element<Message> {
    let total_pages = paper.pages();
    let chapters = paper
        .contents
        .as_ref()
        .map(|contents| Arc::clone(&contents.top));
    let current_top = paper
        .chapter()
        .and_then(|chapter| Some(paper.contents.as_ref()?.top_chapter_of(chapter)));
    let progress = paper.scroll_fraction();
    let hits: Vec<u32> = if paper.finding.is_open {
        paper.finding.hit_pages().collect()
    } else {
        Vec::new()
    };
    let current_hit_page = paper
        .finding
        .is_open
        .then(|| paper.finding.current_page())
        .flatten();
    let edge_rect = Rc::clone(&reader.edge_rect);

    let filling = Element::Filling(Rc::new(move |rect, on| {
        edge_rect.set(rect);

        let wear = *on.wear;

        on.fill(rect, wear.ground, 0.0);

        let margin = on.of(MARGIN).round();
        let track_top = rect.y + margin;
        let track_height = (rect.height - 2.0 * margin).max(1.0);
        let track_pixels = track_height.round() as i32;

        let track_width = on.of(3.0).max(2.0);
        let track_x = (rect.right() - on.of(14.0) - track_width).round();
        let track_radius = track_width / 2.0;

        let strokes = chapter_strokes(
            chapters.as_deref().map_or(&[], Vec::as_slice),
            total_pages,
            current_top,
            track_pixels,
        );
        let active_chapter = mixed(wear.ground, wear.accent, 0.45);

        for stroke in strokes {
            let colour = if stroke.is_current {
                active_chapter
            } else {
                wear.lifted
            };

            on.fill(
                Rect::new(
                    track_x,
                    track_top + stroke.top as f32,
                    track_width,
                    stroke.height as f32,
                ),
                colour,
                track_radius,
            );
        }

        if !hits.is_empty() {
            let hit_w = on.of(9.0);
            let hit_h = on.of(2.0).max(1.0);
            let hit_x = (rect.right() - on.of(21.0) - hit_w).round();
            let hit_radius = hit_h / 2.0;
            let quiet_hit = mixed(wear.ground, wear.warning, 0.8);
            let bright_hit = mixed(wear.warning, wear.text, 0.28);

            for hit in hit_strokes(
                hits.iter().copied(),
                total_pages,
                current_hit_page,
                track_pixels,
            ) {
                let colour = if hit.is_current {
                    bright_hit
                } else {
                    quiet_hit
                };

                on.fill(
                    Rect::new(hit_x, track_top + hit.top as f32, hit_w, hit_h),
                    colour,
                    hit_radius,
                );
            }
        }

        let mark_w = on.of(11.0);
        let mark_h = on.of(3.0).max(2.0);
        let mark_x = (rect.right() - on.of(10.0) - mark_w).round();
        let mark_y = (track_top + progress * (track_height - mark_h)).round();

        on.fill(
            Rect::new(mark_x, mark_y, mark_w, mark_h),
            wear.accent,
            mark_h / 2.0,
        );
    }));

    let area = Element::from(Area {
        key: "pdf-edge".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Fixed(WIDTH),
        least: 0.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: filling,
    });

    Element::LookedAt(
        Rc::new(Message::EdgeLookedAt),
        Box::new(Element::Stroked(
            Rc::new(Message::EdgeStroked),
            Box::new(area),
        )),
    )
}

pub fn preview_card(reader: &Reader, paper: &Paper) -> Option<Afloat<Message>> {
    const CARD_WIDE: f32 = 150.0;
    const PAD: f32 = 10.0;
    const THUMB_WIDE: f32 = CARD_WIDE - 2.0 * PAD;
    const GAP_FROM_EDGE: f32 = 2.0;

    let fraction = reader.edge_hover?;
    let page = paper.page_of_fraction(fraction);
    let page_size = paper.page_size(page);
    let thumb_tall = (THUMB_WIDE * page_size.1 / page_size.0.max(1.0)).clamp(60.0, 210.0);
    let picture = paper.small_picture(page);
    let dark = reader.dark_paper();

    let chapter_title = paper.chapter_of_page(page).and_then(|chapter| {
        let contents = paper.contents.as_ref()?;
        let top = contents.top_chapter_of(chapter);

        Some(contents.chapters.get(top)?.title.clone())
    });

    let mut parts = vec![Element::Drawn(Drawn {
        wide: Some(THUMB_WIDE),
        tall: thumb_tall,
        draw: paint::page_preview(page_size, picture, dark, 3.0),
    })];

    parts.push(Element::gap(8.0));

    if let Some(title) = chapter_title {
        parts.push(Element::CloseProse(Text {
            text: title,
            size: Size::Plain,
            tone: Tone::Plain,
            is_bold: true,
        }));
    }

    parts.push(Element::Text(Text {
        text: words::page_number(format_number(page + 1)),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    }));

    let card = Element::from(Slab {
        ground: SlabGround::Raised,
        corner: 10.0,
        around: Room {
            before: PAD,
            after: PAD,
            above: PAD,
            below: PAD,
        },
        inner: Element::from(Area {
            wide: Wide::Fixed(THUMB_WIDE),
            ..Area::of("edge-preview-inner", Element::stacked(parts))
        }),
    });

    let edge_rect = Rc::clone(&reader.edge_rect);

    Some(Afloat {
        place: Rc::new(move |over, (width, height), measure| {
            let edge = edge_rect.get();
            let track_top = if edge.height > 0.0 {
                edge.y + measure.of(MARGIN)
            } else {
                over.y + measure.of(MARGIN)
            };
            let track_height = if edge.height > 0.0 {
                (edge.height - 2.0 * measure.of(MARGIN)).max(1.0)
            } else {
                (over.height - 2.0 * measure.of(MARGIN)).max(1.0)
            };

            let anchor_y = track_top + fraction * track_height;
            let pad = measure.of(8.0);
            let x = over.right() - measure.of(WIDTH + GAP_FROM_EDGE) - width;

            let y = (anchor_y - height * 0.42)
                .clamp(over.y + pad, (over.bottom() - height - pad).max(over.y));

            (x, y)
        }),
        inner: card,
    })
}

#[cfg(test)]
mod tests {
    use super::{chapter_strokes, hit_strokes};
    use crate::contents::TopChapter;

    #[test]
    fn very_many_chapters_and_results_draw_no_more_strokes_than_the_edge_has_pixels() {
        const PAGES: u32 = 2000;
        const CHAPTERS: usize = 500;
        const RESULTS: usize = 5000;
        const EDGE_PIXELS: i32 = 680;

        let chapters: Vec<TopChapter> = (0..CHAPTERS)
            .map(|index| {
                let start = (index as u32 * PAGES) / CHAPTERS as u32;
                let end = (((index + 1) as u32) * PAGES) / CHAPTERS as u32;

                TopChapter {
                    index,
                    start_page: start,
                    end_page: end.max(start + 1),
                }
            })
            .collect();

        let result_pages: Vec<u32> = (0..RESULTS)
            .map(|index| (index as u32 * PAGES) / RESULTS as u32)
            .collect();

        let chapters_drawn = chapter_strokes(&chapters, PAGES, Some(250), EDGE_PIXELS);
        let hits_drawn = hit_strokes(result_pages.into_iter(), PAGES, Some(1000), EDGE_PIXELS);

        assert!(chapters_drawn.len() <= EDGE_PIXELS as usize);
        assert!(hits_drawn.len() <= EDGE_PIXELS as usize);
        assert!(chapters_drawn.len() + hits_drawn.len() <= EDGE_PIXELS as usize);
        assert!(chapters_drawn.iter().any(|stroke| stroke.is_current));
        assert!(hits_drawn.iter().any(|stroke| stroke.is_current));
    }
}
