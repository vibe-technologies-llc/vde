use std::rc::Rc;

use vde_toolkit::{Area, Drawn, Element, Room, Text, Tone, widgets::Size};
use vde_words::sized;

use crate::{
    files::{Files, Message},
    telling::counted,
    view::{BEFORE_THE_EDGE, Side},
    words,
};

pub fn of(files: &Files, side: Side) -> Element<Message> {
    const TALL: f32 = 30.0;
    const ROOM_FOR_WHAT_IS_FREE: f32 = 380.0;

    let seen = &files.seen[&side.id];
    let room = files.room_of_a_page() / if side.is_one_of_two { 2.0 } else { 1.0 };

    let free = seen
        .listing
        .folder
        .space
        .filter(|space| space.whole > 0 && !seen.is_sought())
        .filter(|_| room >= ROOM_FOR_WHAT_IS_FREE * files.text.max(1.0))
        .map(|space| small(words::status_free(sized(space.free)), Tone::Faint));
    let (told, tone) = what_is_chosen(files, side).map_or_else(
        || (told(files, side), Tone::Faint),
        |chosen| (chosen, Tone::Accent),
    );

    let row = [small(told, tone), Element::Spread]
        .into_iter()
        .chain(free)
        .collect();
    let foot = Area {
        least: TALL,
        ..Area::of(
            format!("foot of {:?}", side.id),
            Element::with_room(
                Room {
                    before: BEFORE_THE_EDGE,
                    after: BEFORE_THE_EDGE,
                    ..Room::default()
                },
                Element::apart(12, row),
            ),
        )
    };

    Element::stacked(vec![line(), foot.into()])
}

pub fn told(files: &Files, side: Side) -> String {
    let seen = &files.seen[&side.id];
    let whole = seen.listing.count();

    match &seen.search {
        Some(search) if search.is_cut_short => words::found_most(whole as u64),
        Some(search) if search.is_going => words::found_looking(whole as u64),
        Some(_) => words::found_count(whole as u64),

        None if seen.is_sought() => words::found_count(whole as u64),

        None if seen.asked.is_some() && seen.listing.folder.entries.is_empty() => {
            words::folder_reading().to_owned()
        }

        None if seen.listing.size == 0 => counted(whole),
        None => words::status_all_size(counted(whole), sized(seen.listing.size)),
    }
}

fn what_is_chosen(files: &Files, side: Side) -> Option<String> {
    let listing = &files.seen[&side.id].listing;
    let count = listing.chosen.count() as u64;
    let whole = listing.count() as u64;

    if count == 0 || !side.is_in_use {
        return None;
    }

    let mut files_there = listing
        .chosen_alone()
        .filter(|entry| !entry.is_folder)
        .map(|entry| entry.size)
        .peekable();

    let has_files = files_there.peek().is_some();
    let of_folders = files.weighing.of_the_folders();

    Some(if has_files || of_folders.is_some() {
        let size = files_there.sum::<u64>() + of_folders.unwrap_or_default();

        words::status_chosen_size(count, sized(size), whole)
    } else {
        words::status_chosen(count, whole)
    })
}

fn small(text: String, tone: Tone) -> Element<Message> {
    Element::Text(Text {
        text,
        size: Size::Small,
        tone,
        is_bold: false,
    })
}

pub fn line() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.raised;

            on.fill(rect, line, 0.0);
        }),
    })
}
