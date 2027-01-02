use std::{cell::RefCell, rc::Rc};

use vde_faces::Family;
use vde_toolkit::{
    Area, Drawn, Element, FieldEnd, Ground, Many, Menus, Room as Padding, Text, Tone, Typing, Way,
    Wide,
    page_head::{PageHead, Search},
    render::Fonts,
    widgets::{Icon, Ink, Number, Rect, SharedText, Size, mixed},
};

use super::{
    Lettering, Room, View, drawn, effective_sample, frame_head, in_the_middle, opened, page_title,
    side::SIDE, split_missing_pieces, style_count_label,
};
use crate::{
    app::{FontsApp, Message, SAMPLE_KEY, SEARCH_KEY},
    filter::{MAX_DISPLAY_CHARS, SidePage, missing_letters_in, sanitize_text},
    kept::{MAX_SIZE, MIN_SIZE},
    menu, words,
};

const SAMPLE_FIELD_HEIGHT: f32 = 40.0;

pub fn page(app: &FontsApp, room: Room) -> View {
    let pad = room.pad();
    let list_pad = (pad - 12.0).max(0.0);
    let about = if !room.is_narrow && app.total_styles >= 1000 && app.filters.page == SidePage::All
    {
        words::style_count(app.total_styles as u64)
    } else {
        String::new()
    };

    let head = PageHead {
        about,
        ..PageHead::of(page_title(app.filters.page), vec![size_control(app, room)])
    };

    let head = head.searched(Search {
        field: search(app),
        begins: Message::Seeks,
        is_begun: app.is_searching(),
        has_room: has_a_search_field(app, room),
    });

    let mut parts = vec![frame_head(room, head), sample_field(app, room)];
    let is_empty = app.filtered.matching.is_empty() && app.filtered.missing.is_empty();

    if !is_empty && let Some(pinned) = app.pinned_family() {
        parts.push(pinned_strip(app, pinned, list_pad));
    }

    if is_empty && !app.is_loading {
        parts.push(empty_state(app));
    } else {
        parts.push(font_list(app, room, list_pad));
    }

    Element::stacked(parts)
}

fn has_a_search_field(app: &FontsApp, room: Room) -> bool {
    const LEAST: f32 = 600.0;

    !room.is_narrow && app.width - app.grown(SIDE) >= app.grown(LEAST)
}

fn search(app: &FontsApp) -> Typing<Message> {
    Typing {
        key: SEARCH_KEY.to_owned(),
        text: app.filters.query.clone(),
        unless_typed: words::search_fonts().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::SearchedFonts),
        entered: Some(Message::ShowsWhatIsFound),
    }
}

fn size_control(app: &FontsApp, room: Room) -> View {
    let track_wide = if room.is_narrow { 70.0 } else { 120.0 };
    let slider = Element::from(Area {
        key: "size-slider".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Fixed(track_wide),
        least: 28.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Track(
            Number {
                value: f64::from(app.kept.size),
                least: f64::from(MIN_SIZE),
                most: f64::from(MAX_SIZE),
                step: 1.0,
                unit: "",
                is_whole: true,
                is_slid: true,
                is_said_at_the_end: false,
            },
            Rc::new(Message::SizedSample),
        )
        .called(words::size_label()),
    });

    Element::with_room(
        Padding {
            after: 10.0,
            ..Padding::default()
        },
        Element::apart(
            10,
            vec![
                Element::Text(Text {
                    text: "A".to_owned(),
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
                slider,
                Element::Text(Text {
                    text: "A".to_owned(),
                    size: Size::Large,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
            ],
        ),
    )
}

fn sample_field(app: &FontsApp, room: Room) -> View {
    let side_pad = (room.pad() - 12.0).max(0.0);
    let typing = Element::Typing(Typing {
        key: SAMPLE_KEY.to_owned(),
        text: app.kept.sample.clone(),
        unless_typed: words::sample_placeholder().to_owned(),
        icon: Some(Icon::Letters),
        takes_the_keys: !app.is_unfolded && !app.is_searching(),
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::TypedSample),
        entered: None,
    });
    let field = if room.is_narrow {
        typing
    } else {
        typing.ended(FieldEnd::Told(
            words::every_font_shows_this_text().to_owned(),
        ))
    };

    Element::with_room(
        Padding {
            before: side_pad,
            after: side_pad,
            above: 0.0,
            below: 10.0,
        },
        field.as_tall(SAMPLE_FIELD_HEIGHT),
    )
}

fn pinned_strip(app: &FontsApp, family: &Family, list_pad: f32) -> View {
    let height = row_height(app.kept.size, app.text_share());
    let sample = effective_sample(app);
    let can_draw = app.can_draw_family(family);
    let menu = app.line_menu(family);

    let line = closed_line(Line {
        family,
        sample: &sample,
        size: app.kept.size as f32,
        height,
        is_missing_letters: !family.covers_text(&sample),
        is_pinned: true,
        can_draw,
        menu,
        shaper: Rc::clone(&app.shaper),
    });
    let divider = drawn(1.0, |rect, on| {
        on.fill(rect, on.wear.raised, 0.0);
    });

    Element::stacked(vec![
        Element::with_room(
            Padding {
                before: list_pad,
                after: list_pad,
                above: 0.0,
                below: 6.0,
            },
            line,
        ),
        divider,
    ])
}

fn font_list(app: &FontsApp, room: Room, list_pad: f32) -> View {
    let height = row_height(app.kept.size, app.text_share());
    let opened_name = app.kept.opened.as_deref();
    let has_pinned = app.pinned_family().is_some();
    let mut sections: Vec<View> = Vec::new();

    let matching_indices: Vec<usize> = app
        .filtered
        .matching
        .iter()
        .copied()
        .filter(|index| {
            app.kept
                .pinned
                .as_deref()
                .is_none_or(|pinned| app.families[*index].name != pinned)
        })
        .collect();

    push_list_with_opened(
        app,
        room,
        &matching_indices,
        opened_name,
        height,
        false,
        &mut sections,
    );

    if !app.filtered.missing.is_empty() {
        let missing_indices: Vec<usize> = app
            .filtered
            .missing
            .iter()
            .copied()
            .filter(|index| {
                app.kept
                    .pinned
                    .as_deref()
                    .is_none_or(|pinned| app.families[*index].name != pinned)
            })
            .collect();

        if !missing_indices.is_empty() {
            sections.push(missing_header(app, &missing_indices));
            push_list_with_opened(
                app,
                room,
                &missing_indices,
                opened_name,
                height,
                true,
                &mut sections,
            );
        }
    }

    Element::scrolled(
        "font-list",
        Element::with_room(
            Padding {
                before: list_pad,
                after: list_pad,
                above: if has_pinned { 6.0 } else { 0.0 },
                below: 12.0,
            },
            Element::Several(Way::Flush, sections),
        ),
    )
}

fn push_list_with_opened(
    app: &FontsApp,
    room: Room,
    indices: &[usize],
    opened_name: Option<&str>,
    height: f32,
    missing: bool,
    sections: &mut Vec<View>,
) {
    if indices.is_empty() {
        return;
    }

    if let Some(open_pos) = opened_name.and_then(|name| {
        indices
            .iter()
            .position(|index| app.families[*index].name == name)
    }) {
        if open_pos > 0 {
            sections.push(closed_many(
                app,
                indices[..open_pos].to_vec(),
                height,
                missing,
            ));
        }

        sections.push(opened::card(app, &app.families[indices[open_pos]], room));

        if open_pos + 1 < indices.len() {
            sections.push(closed_many(
                app,
                indices[open_pos + 1..].to_vec(),
                height,
                missing,
            ));
        }
    } else {
        sections.push(closed_many(app, indices.to_vec(), height, missing));
    }
}

fn missing_header(app: &FontsApp, indices: &[usize]) -> View {
    let sample = effective_sample(app);
    let missing_chars = missing_letters_in(&app.families, indices, &sample);
    let subtitle = match missing_chars.len() {
        0 => String::new(),
        1 => words::missing_letter_shown(missing_chars[0].to_string()),

        2..=3 => {
            let joined: Vec<String> = missing_chars.iter().map(char::to_string).collect();

            words::missing_letters_shown(joined.join(", "))
        }

        _ => words::missing_many_shown().to_owned(),
    };

    let mut parts = vec![Element::Text(Text {
        text: words::without_all_letters().to_owned(),
        size: Size::Small,
        tone: Tone::Plain,
        is_bold: true,
    })];

    if !subtitle.is_empty() {
        parts.push(Element::Text(Text {
            text: subtitle,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }));
    }

    Element::with_room(
        Padding {
            before: 12.0,
            after: 12.0,
            above: 8.0,
            below: 0.0,
        },
        Area {
            least: 36.0 * app.text_share(),
            ..Area::of("missing-letters-head", Element::apart(10, parts))
        }
        .into(),
    )
}

fn closed_many(app: &FontsApp, indices: Vec<usize>, height: f32, missing: bool) -> View {
    let families = Rc::clone(&app.families);
    let indices = Rc::new(indices);
    let sample = Rc::new(effective_sample(app));
    let size = app.kept.size as f32;
    let shaped_count = Rc::clone(&app.shaped_count);
    let installed_families = Rc::clone(&app.installed_families);
    let pinned = Rc::new(app.kept.pinned.clone());
    let protected = Rc::new(app.protected_families.clone());
    let system_fonts_dir = Rc::new(app.system_fonts_dir.clone());
    let shaper = Rc::clone(&app.shaper);

    Element::Many(Many {
        count: indices.len(),
        wide: None,
        tall: height,
        is_a_table: true,
        made: Rc::new(move |place| {
            let Some(&family_index) = indices.get(place) else {
                return Element::Spread;
            };
            let Some(family) = families.get(family_index) else {
                return Element::Spread;
            };

            shaped_count.set(shaped_count.get() + 1);

            let can_draw = (!installed_families.is_empty()
                && installed_families.contains(&family.name))
                || family.styles.iter().any(|style| style.path.is_file());
            let menu: Menus<Message> = {
                let families = Rc::clone(&families);
                let (pinned, protected) = (Rc::clone(&pinned), Rc::clone(&protected));
                let system_fonts_dir = Rc::clone(&system_fonts_dir);

                Rc::new(move || {
                    let family = &families[family_index];
                    let is_pinned = pinned.as_deref() == Some(family.name.as_str());

                    menu::of_a_font(family, is_pinned, &protected, &system_fonts_dir)
                })
            };

            closed_line(Line {
                family,
                sample: &sample,
                size,
                height,
                is_missing_letters: missing,
                is_pinned: false,
                can_draw,
                menu,
                shaper: Rc::clone(&shaper),
            })
        }),
        picks: None,
        naming: None,
        named: None,
    })
}

struct Line<'a> {
    family: &'a Family,
    sample: &'a str,
    size: f32,
    height: f32,
    is_missing_letters: bool,
    is_pinned: bool,
    can_draw: bool,
    menu: Menus<Message>,
    shaper: Rc<RefCell<Option<Fonts>>>,
}

fn closed_line(line: Line<'_>) -> View {
    let Line {
        family,
        sample,
        size,
        height,
        is_missing_letters,
        is_pinned,
        can_draw,
        menu,
        shaper,
    } = line;

    let pieces = is_missing_letters.then(|| split_missing_pieces(family, sample));
    let display_name = sanitize_text(&family.name, MAX_DISPLAY_CHARS);
    let right_meta = style_count_label(family);
    let is_off = family.is_disabled();
    let turned_off_label = words::turned_off().to_owned();
    let family_name = family.name.clone();
    let sample: SharedText = SharedText::from(sample.to_owned());
    let lettering = Lettering::of(family, size);
    let unavailable_text = words::preview_unavailable().to_owned();
    let pad_top = if height > 60.0 { 9.0 } else { 6.0 };

    let inner = Element::Drawn(Drawn {
        wide: None,
        tall: height,
        draw: Rc::new(move |rect, on| {
            let behind = on.wear.ground;
            let text_ink = if is_off {
                mixed(behind, on.wear.text, 0.5)
            } else {
                on.wear.text
            };
            let faint_ink = if is_off {
                mixed(behind, on.wear.faint, 0.5)
            } else {
                on.wear.faint
            };

            let top_pad = on.of(pad_top);
            let header_h = on.measure.letters(Size::Small).height.max(on.of(16.0));

            let header_rect = Rect::new(rect.x, rect.y + top_pad, rect.width, header_h);

            let right_w = on
                .measure
                .width_as(Size::Small, false, &right_meta)
                .ceil()
                .max(on.of(24.0));
            let name_max_w = (header_rect.width - right_w - on.of(12.0)).max(0.0);
            let name_w = on.left(
                Rect::new(header_rect.x, header_rect.y, name_max_w, header_h),
                &display_name,
                Ink::of(faint_ink, behind).small(),
            );

            let mut after_name = header_rect.x + name_w + on.of(10.0);

            if is_pinned && after_name + on.of(13.0) < header_rect.right() - right_w {
                let pin_side = on.of(13.0);

                on.icon(
                    Rect::new(
                        after_name,
                        header_rect.y + ((header_h - pin_side) / 2.0).round(),
                        pin_side,
                        pin_side,
                    ),
                    Icon::Pin,
                    on.wear.accent_ink,
                    behind,
                );
                after_name += pin_side + on.of(10.0);
            }

            if is_off && after_name < header_rect.right() - right_w - on.of(8.0) {
                let off_w = (header_rect.right() - right_w - on.of(8.0) - after_name).max(0.0);

                on.left(
                    Rect::new(after_name, header_rect.y, off_w, header_h),
                    &turned_off_label,
                    Ink::of(text_ink, behind).small(),
                );
            }

            on.right(
                Rect::new(
                    header_rect.right() - right_w,
                    header_rect.y,
                    right_w,
                    header_h,
                ),
                &right_meta,
                Ink::of(faint_ink, behind).small(),
            );

            let body_y = header_rect.bottom() + on.of(2.0);
            let body_h = (rect.bottom() - body_y - on.of(2.0)).max(1.0);

            let body_rect = Rect::new(rect.x, body_y, rect.width, body_h);

            if !can_draw {
                on.left(body_rect, &unavailable_text, Ink::of(faint_ink, behind));
            } else if let Some(pieces) = &pieces {
                lettering.write_with_boxes(pieces, body_rect, (text_ink, behind), &shaper, on);
            } else {
                lettering.write(sample.clone(), body_rect, (text_ink, behind), on);
            }
        }),
    });

    let spoken = format!("{}, {}", family.name, style_count_label(family));
    let key = if is_pinned {
        format!("pinned-{}", family_name)
    } else {
        format!("font-line-{family_name}")
    };
    let means = if is_pinned {
        Some(Message::Unpin)
    } else {
        Some(Message::ToggleOpen(family_name))
    };

    Area {
        key,
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: height,
        around: (12.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means,
        menu: Some(menu),
        told: None,
        inner: inner.spoken(spoken),
    }
    .into()
}

fn empty_state(app: &FontsApp) -> View {
    let query = sanitize_text(app.filters.query.trim(), 60);
    let (icon, title, subtitle) = if !query.is_empty() {
        let sub = match app.filters.page.kind() {
            Some(kind) => words::no_kind_font_called(kind.label().to_lowercase(), query),
            None => words::no_font_called(query),
        };

        (Icon::Search, words::no_results().to_owned(), sub)
    } else if app.filters.has_show_only() {
        (
            Icon::Search,
            words::no_results().to_owned(),
            words::no_fonts_match_filters().to_owned(),
        )
    } else {
        match app.filters.page {
            SidePage::TurnedOff => (
                Icon::EyeShut,
                words::no_turned_off().to_owned(),
                words::no_turned_off_about().to_owned(),
            ),

            SidePage::InstalledByYou => (
                Icon::Person,
                words::no_user_fonts().to_owned(),
                words::no_user_fonts_about().to_owned(),
            ),

            _ => (
                Icon::Font,
                words::no_results().to_owned(),
                words::no_fonts_match_filters().to_owned(),
            ),
        }
    };

    let mut parts = vec![Element::Hollow(icon, title, subtitle)];

    let way_out = if app.filters.has_show_only() {
        Some((words::clear_filters(), Message::ClearFilters))
    } else if app.filters.page.kind().is_some() {
        Some((words::show_all_kinds(), Message::ShowAllKinds))
    } else {
        None
    };

    if let Some((text, means)) = way_out {
        parts.push(Element::gap(12.0));
        parts.push(Element::middle(Element::button(text, means)));
    }

    in_the_middle(parts)
}

pub fn row_height(size: u32, text_scale: f32) -> f32 {
    let pad_top = if size <= 24 { 6.0 } else { 9.0 };
    let header = (16.0 * text_scale).ceil().max(16.0);
    let sample = (size as f32 * 1.35).ceil().max(26.0);
    let pad_bottom = if size <= 24 { 4.0 } else { 3.0 };

    pad_top + header + sample + pad_bottom
}
