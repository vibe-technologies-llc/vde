use std::rc::Rc;

use jiff::{Timestamp, tz::TimeZone};
use vde_programs::WantedIcon;
use vde_toolkit::{Element, Many, Photo, Room, Tone, widgets::Icon};

use super::{listing, menus};
use crate::app::{
    Archive, ArchiveApp, Message, Photos, TALL_OF_A_PHOTO, is_a_photo, name_of_the_page,
};

pub(super) fn view(app: &ArchiveApp, archive: &Archive, shown: &Photos) -> Element<Message> {
    const AROUND: Room = Room {
        before: 16.0,
        after: 16.0,
        above: 0.0,
        below: 16.0,
    };
    const BIG: u32 = 48;

    let (nodes, rows) = (
        std::sync::Arc::clone(&archive.tree.nodes),
        Rc::clone(&archive.tree.shown),
    );
    let (seen, icons) = (Rc::clone(&shown.seen), Rc::clone(&app.icons));
    let chosen = Rc::new(archive.chosen.clone());
    let (held, dates, zone) = (Rc::clone(&chosen), app.dates, TimeZone::system());
    let of_the_chosen = menus::of_what_is_chosen(archive);
    let menu: vde_toolkit::Menus<Message> = Rc::new(move || of_the_chosen.clone());

    let many = Many {
        count: rows.len(),
        wide: None,
        tall: TALL_OF_A_PHOTO,
        is_a_table: false,
        made: Rc::new(move |place| {
            let Some(node) = rows.get(place).map(|id| &nodes[*id]) else {
                return Element::Spread;
            };
            let is_seen = is_a_photo(node);

            let about = node
                .last_changed()
                .and_then(|changed| Timestamp::from_second(changed).ok())
                .filter(|_| is_seen)
                .map(|then| dates.time(then.to_zoned_datetime(zone.clone()).time()))
                .unwrap_or_default();

            Element::Photo(Box::new(Photo {
                name: node.name.clone(),
                about,
                picture: seen.borrow().get(&node.id).cloned(),
                stands_for: (!is_seen)
                    .then(|| icons.of(WantedIcon::at(node.kind.as_ref(), BIG)))
                    .flatten(),
                icon: if node.is_folder {
                    Icon::Folder
                } else {
                    Icon::Image
                },
                tone: Tone::Plain,
                is_chosen: held.holds(place),
                is_always_named: !is_seen,
                menu: Some(Rc::clone(&menu)),
                flies: None,
            }))
        }),
        picks: Some(listing::picks(archive, chosen)),
        naming: None,
        named: None,
    };
    let album = Element::Album(Rc::clone(&shown.album), many);
    let key = name_of_the_page(&archive.folder);

    Element::scrolled(
        key.clone(),
        Element::with_room(
            AROUND,
            Element::turning(key, listing::taking(archive, album)),
        ),
    )
}
