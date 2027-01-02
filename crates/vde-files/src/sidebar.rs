use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use vde_phones_client::{Device, DeviceKind};
use vde_shares::{Address, Joined, Neighbour};
use vde_status::{Drive, Make};
use vde_toolkit::{Element, Spot, Tone, config::SidePart, wayland::Gift, widgets::Icon};
use vde_words::{common, sized};
use vde_work::Space;

use crate::{
    doing::Deed,
    files::{Arranging, Files, Message},
    head,
    menus::{self, Menu, clean_device_name},
    places::{Place, Places},
    plugged::{self, Plug},
    shares::{Net, is_let_go_here},
    side, words,
};

pub fn of(files: &Files) -> Element<Message> {
    const SEARCH: f32 = 34.0;
    const BELOW_THE_SEARCH: f32 = 8.0;

    let search = if files.is_narrow() {
        Element::Spot(Spot::of(
            Icon::Search,
            words::toolbar_find_in_folder(),
            Message::Seek(String::new()),
        ))
        .told(words::toolbar_find_in_folder())
    } else {
        head::sought_in(files)
    };

    Element::stacked(vec![
        Element::as_tall_as(SEARCH, search),
        Element::gap(BELOW_THE_SEARCH),
        Element::scrolled("places", places(files)),
    ])
}

fn places(files: &Files) -> Element<Message> {
    let of_a_place = |place: &Place, is_a_favourite: bool| {
        let (path, into) = (place.path.clone(), place.path.clone());
        let key = side::key_of(place);

        let held = Message::OpenWhileCarrying(place.path.clone());
        let (is_the_bin, is_full) = (place.sign == Icon::Trash, files.is_the_bin_full);

        let sign = if is_the_bin && is_full {
            Icon::TrashFull
        } else {
            place.sign
        };

        Element::Spot(Spot {
            is_chosen: folder_in_front(files) == place.path,
            menu: Some(Rc::new(move || {
                let menu = if is_the_bin {
                    menus::of_the_bin(path.clone(), is_full)
                } else {
                    menus::of_a_place(path.clone(), is_a_favourite)
                };

                menus::of_what_is_beside(menu, key.clone())
            })),
            ..Spot::of(sign, &place.name, Message::Go(place.path.clone()))
        })
        .takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
        .keeps(kept_in(place.path.clone()))
        .opens_when_held(held)
    };
    let Places { own, favourites } = &*files.places;

    let own = own
        .iter()
        .filter(|place| files.chooser.is_none() || place.sign != Icon::Trash)
        .map(|place| (side::key_of(place), of_a_place(place, false)));
    let favourites = favourites
        .iter()
        .map(|place| (side::key_of(place), of_a_place(place, true)));
    let drives = files
        .plugged
        .drives
        .iter()
        .map(|drive| (side::key_of_a_drive(drive), drive_of(files, drive)));
    let of_the_computer = (
        side::key_at(Path::new(plugged::THIS_COMPUTER)),
        this_computer(files),
    );

    let mut known: HashMap<String, Element<Message>> = own
        .chain(favourites)
        .chain([of_the_computer])
        .chain(drives)
        .collect();
    let shown = files.at_the_side();

    let mut spots_of = |part| -> Vec<Element<Message>> {
        shown
            .iter()
            .filter(|beside| beside.part == part)
            .filter_map(|beside| Some((&beside.key, known.remove(&beside.key)?)))
            .map(|(key, spot)| {
                let carried = key.clone();

                spot.shuffled(key, move |shuffle| {
                    Message::Arrange(Arranging::AtTheSide(carried.clone(), shuffle))
                })
            })
            .collect()
    };

    let parts = files.by.side_parts.iter().map(|part| {
        let spots = match part {
            SidePart::Network => of_the_network(files),
            _ => spots_of(*part),
        };

        (*part, spots)
    });

    let is_narrow = files.is_narrow();

    Element::column(
        parts
            .filter(|(_, spots)| !spots.is_empty())
            .enumerate()
            .flat_map(|(at, (part, spots))| {
                let heading = match (at, is_narrow, part) {
                    (0, true, _) | (0, false, SidePart::Places) => None,
                    (_, true, _) => Some(Element::Parting),
                    (_, false, part) => Some(Element::heading_of_a_side(name_of_a_part(part))),
                };

                heading.into_iter().chain(spots)
            })
            .collect(),
    )
}

pub fn name_of_a_part(part: SidePart) -> &'static str {
    match part {
        SidePart::Places => words::group_places(),
        SidePart::Favourites => words::group_favourites(),
        SidePart::Drives => words::group_drives(),
        SidePart::Network => common::network(),
    }
}

fn of_the_network(files: &Files) -> Vec<Element<Message>> {
    let mounted_non_phones = files
        .shares
        .joined
        .iter()
        .filter(|joined| !matches!(joined, Joined::Phone { .. }))
        .map(|joined| joined_of(files, joined));

    let mut phones: Vec<&Device> = files
        .devices
        .iter()
        .filter(|device| device.has_browse_files() || device.allows.browse_files)
        .collect();

    phones.sort_by_key(|device| {
        (
            !(device.is_near && device.allows.browse_files),
            !device.is_near,
        )
    });

    let paired_phones = phones.into_iter().map(|device| phone_of(files, device));

    let unmatched_phone_mounts = files
        .shares
        .joined
        .iter()
        .filter_map(|joined| match joined {
            Joined::Phone { phone, .. }
                if !files.devices.iter().any(|device| device.key.0 == phone.0) =>
            {
                Some(joined_of(files, joined))
            }

            _ => None,
        });

    mounted_non_phones
        .chain(paired_phones)
        .chain(unmatched_phone_mounts)
        .chain(files.shares.nearby().iter().filter_map(neighbour_of))
        .chain([Element::Spot(Spot::of(
            Icon::Plus,
            words::share_connect(),
            Message::Net(Net::Connect),
        ))])
        .collect()
}

fn folder_in_front(files: &Files) -> &Path {
    if files.own.is_in_front() {
        Path::new("")
    } else {
        files.shown().path()
    }
}

fn is_a_part_of_the_computer(files: &Files) -> bool {
    let path = folder_in_front(files);
    let is_below = |at: &Path| path.starts_with(at);
    let is_a_place = files
        .places
        .own
        .iter()
        .chain(&files.places.favourites)
        .any(|place| is_below(&place.path));
    let is_a_drive = files
        .plugged
        .drives
        .iter()
        .filter_map(|drive| drive.at.as_deref())
        .any(is_below);
    let is_a_share = files.shares.joined.iter().any(|share| is_below(share.at()));

    !is_a_place && !is_a_drive && !is_a_share
}

fn this_computer(files: &Files) -> Element<Message> {
    let root = PathBuf::from(plugged::THIS_COMPUTER);
    let into = root.clone();
    let held = Message::OpenWhileCarrying(root.clone());

    let spot = Spot {
        is_chosen: is_a_part_of_the_computer(files),
        menu: Some(Rc::new(|| {
            menus::of_what_is_beside(
                menus::of_this_computer(),
                side::key_at(Path::new(plugged::THIS_COMPUTER)),
            )
        })),
        ..Spot::of(
            Icon::Drive,
            words::place_this_computer(),
            Message::Go(root.clone()),
        )
    };

    Element::Spot(with_its_space(files, &root, spot))
        .takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
        .opens_when_held(held)
}

pub fn kept_in(folder: PathBuf) -> impl Fn(Gift) -> Message {
    move |gift| Message::Do(Deed::Keep(Arc::new(gift), folder.clone()))
}

fn space_at(files: &Files, at: &Path) -> Option<Space> {
    files
        .plugged
        .spaces
        .get(at)
        .copied()
        .filter(|space| space.whole > 0)
}

fn with_its_space(files: &Files, at: &Path, spot: Spot<Message>) -> Spot<Message> {
    let Some(space) = space_at(files, at) else {
        return spot;
    };
    let still_comes = files.still_comes_to(at);

    Spot {
        told: words::status_free(sized(space.free)),
        full: Some(space.full()),
        soon: (still_comes > 0).then(|| {
            let taken = (space.whole - space.free.min(space.whole)) + still_comes;

            taken as f32 / space.whole as f32
        }),
        ..spot
    }
}

fn drive_of(files: &Files, drive: &Drive) -> Element<Message> {
    let of_the_menu = drive.clone();
    let can_be_let_go = drive.at.is_some() && drive.make != Make::BuiltIn;
    let at = drive.at.as_ref();

    let spot = Spot {
        tone: if at.is_some() {
            Tone::Plain
        } else {
            Tone::Faint
        },
        is_chosen: at.is_some_and(|at| folder_in_front(files).starts_with(at)),
        end: can_be_let_go.then(|| (Icon::Eject, Message::Plug(Plug::LetGo(drive.clone())))),
        menu: Some(Rc::new(move || {
            menus::of_what_is_beside(
                menus::of_a_drive(&of_the_menu),
                side::key_of_a_drive(&of_the_menu),
            )
        })),
        ..Spot::of(
            plugged::sign_of(drive),
            drive.called(),
            Message::Plug(Plug::Open(drive.clone())),
        )
    };
    let spot = Element::Spot(match at {
        Some(at) => with_its_space(files, at, spot),
        None => spot,
    });

    match drive.at.clone() {
        Some(into) => {
            let held = Message::OpenWhileCarrying(into.clone());

            let keeps = kept_in(into.clone());

            spot.takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
                .keeps(keeps)
                .opens_when_held(held)
        }

        None => spot,
    }
}

pub fn name_of_a_joined(files: &Files, joined: &Joined) -> String {
    match joined {
        Joined::Share { host, share, .. } => words::share_on(files.shares.called(host), share),
        Joined::Computer { .. } => files.shares.short_name_of(joined).to_owned(),
        Joined::Phone { phone, .. } => files
            .devices
            .iter()
            .find(|device| device.key.0 == phone.0)
            .map(|device| clean_device_name(&device.name))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| words::phone_default_name().to_owned()),
    }
}

fn phone_of(files: &Files, device: &Device) -> Element<Message> {
    let icon = match device.kind {
        DeviceKind::Computer | DeviceKind::Laptop => Icon::Screen,
        DeviceKind::Phone | DeviceKind::Tablet | DeviceKind::Unknown => Icon::Phone,
    };
    let cleaned = clean_device_name(&device.name);
    let label = if cleaned.is_empty() {
        words::phone_default_name().to_owned()
    } else {
        cleaned
    };
    let mounted_at = files.shares.phone_at(device.key).map(Path::to_path_buf);
    let menu_at = mounted_at.clone();
    let key = device.key;
    let is_ready = device.is_near && device.allows.browse_files;

    let spot = Spot {
        tone: if is_ready { Tone::Plain } else { Tone::Faint },
        is_chosen: mounted_at
            .as_deref()
            .is_some_and(|at| folder_in_front(files).starts_with(at)),
        end: mounted_at
            .as_ref()
            .map(|at| (Icon::Eject, Message::Net(Net::LetGo(at.clone())))),
        menu: Some(Rc::new(move || menus::of_a_phone(key, menu_at.clone()))),
        ..Spot::of(icon, label, Message::Net(Net::ReachPhone(key)))
    };

    match mounted_at {
        Some(at) => {
            let into = at.clone();
            let held = Message::OpenWhileCarrying(at.clone());
            let keeps = kept_in(at.clone());

            Element::Spot(with_its_space(files, &at, spot))
                .takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
                .keeps(keeps)
                .opens_when_held(held)
        }

        None => Element::Spot(spot),
    }
}

fn joined_of(files: &Files, joined: &Joined) -> Element<Message> {
    let at = joined.at().to_path_buf();
    let (into, of_the_menu) = (at.clone(), joined.clone());
    let held = Message::OpenWhileCarrying(at.clone());
    Element::Spot(Spot {
        is_chosen: folder_in_front(files).starts_with(&at),
        end: is_let_go_here(joined).then(|| (Icon::Eject, Message::Net(Net::LetGo(at.clone())))),
        menu: Some(Rc::new(move || menus::of_a_share(&of_the_menu))),
        ..Spot::of(
            Icon::Network,
            files.shares.short_name_of(joined),
            Message::Go(at.clone()),
        )
    })
    .takes(move |paths| Message::Do(Deed::Drop(paths, into.clone())))
    .keeps(kept_in(at))
    .opens_when_held(held)
    .told(name_of_a_joined(files, joined))
}

fn neighbour_of(neighbour: &Neighbour) -> Option<Element<Message>> {
    let means = if neighbour.shares {
        Message::Net(Net::Visit(Address::of_a_host(&neighbour.address)))
    } else if let Some(address) = neighbour.nfs_address() {
        Message::Net(Net::Visit(address))
    } else {
        Message::Net(Net::Reach(neighbour.computer()?))
    };
    let has_menu = (neighbour.shares && neighbour.nfs_port.is_some())
        || ((neighbour.shares || neighbour.nfs_port.is_some()) && neighbour.computer().is_some());
    let menu = has_menu.then(|| {
        let of_the_menu = neighbour.clone();
        let build: Rc<dyn Fn() -> Menu> = Rc::new(move || menus::of_a_neighbour(&of_the_menu));

        build
    });

    Some(Element::Spot(Spot {
        menu,
        ..Spot::of(Icon::Screen, &neighbour.name, means)
    }))
}
