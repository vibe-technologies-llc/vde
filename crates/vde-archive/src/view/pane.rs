use vde_core::Picture;
use vde_toolkit::{
    Area, Button, DropDown, Element, Ground, Offer, Offers, Room, Setting, Tone, Wide,
};
use vde_words::sized;
use vde_work::name_of;

use super::{
    going, locked, making, over,
    parts::{Fresh, inset, rail_of_a_drive, title, what_lies_there},
    preview, recent, small, stretched,
};
use crate::{
    app::{Archive, ArchiveApp, Ended, Message, Where, folder_of},
    words,
};

const WIDE: f32 = 280.0;
const SWITCH: f32 = 40.0;

pub(super) struct Pane {
    pub key: &'static str,
    pub body: Vec<Element<Message>>,
    pub foot: Vec<Element<Message>>,
}

impl Pane {
    fn view(self, app: &ArchiveApp) -> Element<Message> {
        let mut all = vec![Element::scrolled(
            format!("archive pane {}", self.key),
            self.inside(),
        )];

        if !self.foot.is_empty() {
            all.extend([Element::Edge, foot(self.foot)]);
        }

        Element::from(Area {
            ground: Ground::Bar,
            wide: Wide::Fixed(wide(app)),
            is_from_the_top: true,
            ..Area::of("archive pane", Element::stacked(all))
        })
        .takes(Message::DropIntoThePane)
    }

    pub fn inside(&self) -> Element<Message> {
        const AROUND: Room = Room {
            before: 8.0,
            after: 8.0,
            above: 8.0,
            below: 10.0,
        };

        Element::with_room(AROUND, Element::stacked(self.body.clone()))
    }
}

fn wide(app: &ArchiveApp) -> f32 {
    const GROWS_TO: f32 = 1.4;

    (WIDE * (app.own.share_of_the_text() as f32).clamp(1.0, GROWS_TO)).round()
}

pub(super) fn foot(all: Vec<Element<Message>>) -> Element<Message> {
    Element::from(Area {
        around: (10.0, 10.0),
        least: 50.0,
        ..Area::of("archive pane foot", Element::apart(8, all))
    })
}

pub(super) fn told_in_the_foot(key: &str, inner: Element<Message>) -> Element<Message> {
    const AS_WHAT_IS_ABOVE: f32 = 4.0;

    stretched(
        key,
        Element::with_room(
            Room {
                before: AS_WHAT_IS_ABOVE,
                ..Room::default()
            },
            inner,
        ),
    )
}

pub(super) fn view(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    pane_of(app, archive).view(app)
}

pub(super) fn pane_of(app: &ArchiveApp, archive: &Archive) -> Pane {
    if let Some(working) = &archive.working {
        return going::pane(app, archive, working);
    }

    if let Some(Ended::Extracted { .. }) = &archive.ended
        && let Some(pane) = over::extracted(app, archive)
    {
        return pane;
    }

    let mut pane = if let Some(compress) = &archive.making {
        making::pane(app, compress)
    } else if let Some(locked) = &archive.locked {
        locked::pane(app, locked)
    } else if app.shows_what_was_opened_last() {
        recent::pane(app)
    } else {
        destination(app, archive)
    };

    if let Some(ended) = &archive.ended {
        pane.body = over::note(ended).into_iter().chain(pane.body).collect();
    }

    pane
}

fn destination(app: &ArchiveApp, archive: &Archive) -> Pane {
    let coming = app.what_comes();
    let has_no_room = app.has_no_room();
    let has_chosen = !archive.chosen.is_empty();
    let fresh = Fresh {
        told: if coming.count > 0 {
            vde_words::common::items(coming.count)
        } else {
            words::only_new().to_owned()
        },
        names: coming.names,
        others: coming.others,
        share: None,
    };

    let mut body = Vec::new();

    if let Some(shown) = archive.preview.as_ref().filter(|_| !app.is_narrow()) {
        body.extend([Element::gap(6.0), inset(preview::view(app, shown))]);
    }

    body.extend([
        title(words::extract_to()),
        inset(places(app, archive, wide(app) - 2.0 * 14.0)),
        Element::gap(10.0),
    ]);
    body.extend(what_lies_there(app, &fresh));
    body.push(Element::gap(8.0));

    if has_chosen || archive.only_top().is_none() {
        body.push(switch(
            words::dialog_new_folder(),
            app.prefs.new_folder,
            Message::ToggleNewFolder,
        ));
    }

    let bins = switch(
        words::move_afterwards(),
        app.prefs.move_to_bin && !has_chosen,
        Message::ToggleMoveToBin,
    );

    body.push(if has_chosen { bins.off() } else { bins });
    body.extend(drive(app, has_no_room));

    Pane {
        key: "destination",
        body,
        foot: vec![
            told_in_the_foot(
                "what is extracted",
                small(
                    if has_chosen {
                        sized(archive.chosen_bytes)
                    } else {
                        String::new()
                    },
                    Tone::Faint,
                ),
            ),
            extract(app, archive),
        ],
    }
}

fn switch(name: &str, is_on: bool, turned: Message) -> Element<Message> {
    inset(Element::setting(name, "", Setting::Switch { is_on, turned }, None).as_tall(SWITCH))
}

fn drive(app: &ArchiveApp, has_no_room: bool) -> Vec<Element<Message>> {
    let Some(there) = app.seen_there().filter(|there| there.whole > 0) else {
        return Vec::new();
    };

    let share = |bytes: u64| (bytes as f64 / there.whole as f64) as f32;
    let name = there
        .drive
        .as_deref()
        .unwrap_or_else(|| words::this_computer());
    let (told, tone) = if has_no_room {
        (words::no_room_title().to_owned(), Tone::Danger)
    } else {
        (words::free(sized(there.free)), Tone::Faint)
    };

    vec![
        Element::gap(10.0),
        inset(Element::row(vec![
            stretched("drive", small(name, Tone::Faint)),
            small(told, tone),
        ])),
        Element::gap(4.0),
        inset(rail_of_a_drive(
            share(there.whole.saturating_sub(there.free)),
            share(app.bytes_needed()),
        )),
    ]
}

pub(super) fn places(app: &ArchiveApp, archive: &Archive, wide: f32) -> Element<Message> {
    const SIDE: u32 = 20;

    let own = archive.path.as_deref().map(folder_of);
    let known: Vec<(std::path::PathBuf, &str)> = app
        .places
        .iter()
        .map(|place| (place.path.clone(), place.icon))
        .collect();
    let is_known = |path: &std::path::PathBuf| known.iter().any(|(place, _)| place == path);
    let here = app.destination().to_path_buf();

    let mut all = known.clone();

    for path in own.into_iter().chain(app.others.clone()).chain([here]) {
        if !is_known(&path) && !all.iter().any(|(place, _)| *place == path) {
            all.push((path, vde_programs::FOLDER));
        }
    }

    let chosen = all.iter().position(|(path, _)| path == app.destination());
    let picture = |icon: &str| -> Option<Picture> { app.icon_at(icon, SIDE) };
    let offers = all
        .iter()
        .map(|(path, icon)| Offer {
            text: name_of(path),
            picture: picture(icon),
            means: Message::GoesInto(path.clone()),
        })
        .chain([Offer {
            text: words::other_folder().to_owned(),
            picture: picture("folder-open"),
            means: Message::ChooseTheDestination,
        }])
        .collect();

    Element::DropDown(DropDown {
        name: words::extract_to().to_owned(),
        wide,
        offers: Offers {
            all: offers,
            chosen,
            unless_chosen: name_of(app.destination()),
        },
    })
}

pub(super) fn extract(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let chosen = archive.chosen_tops().count() as u64;
    let can = archive.why_nothing_comes_out().is_none() && !app.has_no_room();

    Element::Button(Button {
        text: if chosen == 0 {
            words::unpack_all().to_owned()
        } else {
            words::unpack_chosen(chosen)
        },
        icon: None,
        is_main: true,
        means: can.then_some(Message::Extract(Where::There, false)),
    })
}

pub(super) fn main_foot(button: Element<Message>) -> Vec<Element<Message>> {
    vec![stretched("before the answer", Element::Spread), button]
}
