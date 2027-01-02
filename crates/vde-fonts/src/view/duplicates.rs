use std::{env, path::Path, rc::Rc, sync::Arc};

use jiff::{Timestamp, tz::TimeZone};
use vde_dates::Dates;
use vde_faces::{Duplicate, DuplicateCopy, Origin};
use vde_toolkit::{
    Area, Drawn, Element, Room as Padding, Text, Tone, Way, Wide,
    in_a_card::{self, CardRow},
    page_head::PageHead,
    widgets::{Icon, Ink, Sample, Shape, SharedText, Size, Tint},
};

use super::{Room, View, family_file_for_drawing, frame_head, in_the_middle};
use crate::{
    app::{FontsApp, Message},
    filter::{MAX_DISPLAY_CHARS, sanitize_text},
    words,
};

pub fn page(app: &FontsApp, room: Room) -> View {
    let pad = room.pad();
    let head = PageHead {
        about: if room.is_narrow {
            String::new()
        } else {
            words::duplicates_subtitle().to_owned()
        },
        ..PageHead::of(words::duplicates(), Vec::new())
    };

    let body = if app.duplicates.is_empty() {
        in_the_middle(vec![Element::Hollow(
            Icon::Check,
            words::no_duplicates().to_owned(),
            words::no_duplicates_about().to_owned(),
        )])
    } else {
        let mut cards = Vec::with_capacity(app.duplicates.len());

        for (dup_index, duplicate) in app.duplicates.iter().enumerate() {
            if dup_index > 0 {
                cards.push(Element::gap(22.0));
            }

            cards.push(duplicate_heading(app, duplicate));
            cards.push(Element::gap(6.0));
            cards.push(duplicate_card(app, dup_index, duplicate));
        }

        Element::scrolled(
            "duplicates-list",
            Element::with_room(
                Padding {
                    before: pad,
                    after: pad,
                    above: 0.0,
                    below: 16.0,
                },
                Element::Several(Way::Flush, cards),
            ),
        )
    };

    Element::stacked(vec![frame_head(room, head), body])
}

fn duplicate_heading(app: &FontsApp, duplicate: &Duplicate) -> View {
    let name = sanitize_text(&duplicate.family, MAX_DISPLAY_CHARS);
    let reason = if duplicate.same_version {
        words::same_version_twice()
    } else if duplicate.copies.len() == 2 {
        words::two_versions()
    } else {
        words::multiple_versions()
    };
    let family = app.family_by_name(&duplicate.family);
    let can_draw = family.is_some_and(|f| app.can_draw_family(f));
    let file = family.and_then(family_file_for_drawing);
    let family_arc: Arc<str> = Arc::from(duplicate.family.as_str());
    let name_shared = SharedText::from(name.clone());
    let shaper = Rc::clone(&app.shaper);
    let reason_text = reason.to_owned();

    Element::Drawn(Drawn {
        wide: None,
        tall: 40.0,
        draw: Rc::new(move |rect, on| {
            let behind = on.wear.ground;
            let name_w = if can_draw {
                let mut guard = shaper.borrow_mut();

                let fonts = guard.get_or_insert_with(vde_toolkit::render::Fonts::default);
                let voice = vde_toolkit::render::Voice::of(
                    vde_toolkit::render::Family::Named(Arc::clone(&family_arc)),
                    28.0,
                )
                .from_file(file.clone());

                let measured = on.of(fonts.line(&name, &voice).width).ceil();
                let available = (rect.width * 0.7).max(on.of(80.0));

                let shown_w = measured.min(available);

                let outer = on.clip;
                let clip_rect =
                    vde_toolkit::widgets::Rect::new(rect.x, rect.y, shown_w, rect.height);

                let clipped = outer.map_or(clip_rect, |clip| clip.shared_with(&clip_rect));

                on.clip_to(Some(clipped));
                on.shapes.push(Shape::Sample(Box::new(Sample {
                    rect: clip_rect,
                    text: name_shared.clone(),
                    family: Arc::clone(&family_arc),
                    pixels: 28.0,
                    weight: 400,
                    is_slanted: false,
                    axes: Arc::default(),
                    features: Arc::default(),
                    file: file.clone(),
                    tint: Tint::solid(on.wear.text),
                    behind,
                    centred: false,
                })));
                on.clip_to(outer);
                shown_w
            } else {
                on.left(
                    rect,
                    &name,
                    Ink::of(on.wear.text, behind).sized(Size::Large).bold(),
                )
            };

            let reason_x = rect.x + name_w + on.of(14.0);
            let reason_w = (rect.right() - reason_x).max(0.0);

            if reason_w > on.of(20.0) {
                on.left(
                    vde_toolkit::widgets::Rect::new(reason_x, rect.y, reason_w, rect.height),
                    &reason_text,
                    Ink::of(on.wear.faint, behind),
                );
            }
        }),
    })
}

fn duplicate_card(app: &FontsApp, dup_index: usize, duplicate: &Duplicate) -> View {
    let is_protected = app
        .family_by_name(&duplicate.family)
        .is_some_and(|family| app.is_protected_family(family));

    let rows: Vec<View> = duplicate
        .copies
        .iter()
        .enumerate()
        .map(|(copy_index, copy)| {
            duplicate_copy_row(app, dup_index, copy_index, copy, is_protected)
        })
        .collect();

    in_a_card::card(format!("duplicate-card-{dup_index}"), rows)
}

fn duplicate_copy_row(
    app: &FontsApp,
    dup_index: usize,
    copy_index: usize,
    copy: &DuplicateCopy,
    is_protected: bool,
) -> View {
    let lead = if copy.in_use {
        in_a_card::sign_of(16.0, Icon::Check, Tone::Success)
    } else {
        Element::blank(16.0, 16.0)
    };
    let title = match &copy.version {
        Some(version) if !version.trim().is_empty() => {
            let trimmed = version.trim();
            let stripped = trimmed
                .strip_prefix("Version ")
                .or_else(|| trimmed.strip_prefix("version "))
                .unwrap_or(trimmed);

            words::version_number(sanitize_text(stripped, 40))
        }

        _ => copy
            .files
            .first()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("font")
            .to_owned(),
    };
    let folder = shorten_home(&copy.folder);
    let can_remove = !is_protected
        && (copy.origin == Origin::User
            || app.system_remove_targets_for_paths(&copy.files).is_some());

    let status = if copy.in_use && copy.origin == Origin::User {
        words::in_use_installed_by_you().to_owned()
    } else if copy.in_use {
        words::in_use().to_owned()
    } else if copy.origin == Origin::User {
        if copy.modified_sec > 0
            && let Ok(timestamp) = Timestamp::from_second(copy.modified_sec)
        {
            let date = Dates::default()
                .date_in_short(timestamp.to_zoned_datetime(TimeZone::system()).date());

            words::installed_by_you_date(date)
        } else {
            words::installed_by_you().to_owned()
        }
    } else if can_remove {
        words::installed_for_everyone().to_owned()
    } else {
        words::part_of_system().to_owned()
    };

    let words_col = Area {
        wide: Wide::Stretched,
        ..Area::of(
            format!("dup-words-{dup_index}-{copy_index}"),
            in_a_card::words(title, folder),
        )
    };
    let mut parts = vec![
        lead,
        words_col.into(),
        Element::Text(Text {
            text: status,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ];

    if can_remove {
        parts.push(Element::button(
            words::remove(),
            Message::RemoveDuplicateCopy(dup_index, copy_index),
        ));
    }

    CardRow {
        least: CardRow::<Message>::TWO_LINES,
        after: 12.0,
        ..CardRow::of(format!("dup-row-{dup_index}-{copy_index}"), parts)
    }
    .view()
}

fn shorten_home(path: &Path) -> String {
    if let Some(home) = env::var_os("HOME").map(std::path::PathBuf::from)
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }

    path.display().to_string()
}
