use vde_kin::was_begun_as_a_game;
use vde_protocol::x11::client::vde_x11_window_v1::Manner;
use x11rb::{
    cookie::Cookie,
    errors::{ConnectionError, ReplyError},
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, GetPropertyReply, Window},
    rust_connection::RustConnection,
};

use crate::{atoms::Atoms, manager::Area};

const LONGEST: u32 = 1024;
const LARGEST_ICONS: u32 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub title: String,
    pub app: String,
    pub least: (i32, i32),
    pub most: (i32, i32),
    pub belongs_to: Option<Window>,
    pub manners: Manner,
    pub margins: [i32; 4],
    pub states: Vec<Atom>,
    pub is_a_menu: bool,
    pub wants_the_keys: bool,
    pub takes_the_keys_itself: bool,
    pub closes_when_asked: bool,
    pub answers_pings: bool,
    pub counter: Option<u32>,
    pub is_urgent: bool,
    pub icon: Option<Icon>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub side: u32,
    pub pixels: Vec<u8>,
}

type Asked<'a> = Cookie<'a, RustConnection, GetPropertyReply>;

fn answered(asked: Asked<'_>) -> Result<Option<GetPropertyReply>, ConnectionError> {
    match asked.reply() {
        Ok(reply) => Ok((reply.type_ != 0).then_some(reply)),
        Err(ReplyError::X11Error(_)) => Ok(None),
        Err(ReplyError::ConnectionError(error)) => Err(error),
    }
}

fn numbers(reply: Option<GetPropertyReply>) -> Vec<u32> {
    reply
        .and_then(|reply| Some(reply.value32()?.collect()))
        .unwrap_or_default()
}

fn bytes(reply: Option<GetPropertyReply>) -> Vec<u8> {
    reply
        .filter(|reply| reply.format == 8)
        .map(|reply| reply.value)
        .unwrap_or_default()
}

pub fn read(
    connection: &RustConnection,
    atoms: &Atoms,
    window: Window,
) -> Result<Told, ConnectionError> {
    let ask = |property: Atom| {
        connection.get_property(false, window, property, AtomEnum::ANY, 0, LONGEST)
    };

    let name = ask(atoms._NET_WM_NAME)?;
    let older_name = ask(AtomEnum::WM_NAME.into())?;
    let class = ask(AtomEnum::WM_CLASS.into())?;
    let sizes = ask(AtomEnum::WM_NORMAL_HINTS.into())?;
    let hints = ask(AtomEnum::WM_HINTS.into())?;
    let protocols = ask(atoms.WM_PROTOCOLS)?;
    let belongs_to = ask(AtomEnum::WM_TRANSIENT_FOR.into())?;
    let kinds = ask(atoms._NET_WM_WINDOW_TYPE)?;
    let process = ask(atoms._NET_WM_PID)?;
    let motif = ask(atoms._MOTIF_WM_HINTS)?;
    let margins = ask(atoms._GTK_FRAME_EXTENTS)?;
    let states = ask(atoms._NET_WM_STATE)?;
    let counters = ask(atoms._NET_WM_SYNC_REQUEST_COUNTER)?;
    let icon = connection.get_property(
        false,
        window,
        atoms._NET_WM_ICON,
        AtomEnum::CARDINAL,
        0,
        LARGEST_ICONS,
    )?;

    let name = bytes(answered(name)?);
    let older_name = answered(older_name)?;
    let protocols = numbers(answered(protocols)?);
    let kinds = numbers(answered(kinds)?);
    let process = numbers(answered(process)?);
    let states = numbers(answered(states)?);
    let counter = counter_in(
        &numbers(answered(counters)?),
        protocols.contains(&atoms._NET_WM_SYNC_REQUEST),
    );
    let hints = numbers(answered(hints)?);
    let (least, most) = bounds_in(&numbers(answered(sizes)?));
    let margins = margins_in(&numbers(answered(margins)?));

    let is_bare = is_bare_by(&numbers(answered(motif)?))
        || margins != [0; 4]
        || kinds.first().is_some_and(|kind| {
            [
                atoms._NET_WM_WINDOW_TYPE_SPLASH,
                atoms._NET_WM_WINDOW_TYPE_DOCK,
                atoms._NET_WM_WINDOW_TYPE_DESKTOP,
                atoms._NET_WM_WINDOW_TYPE_NOTIFICATION,
            ]
            .contains(kind)
        });
    let is_a_menu = kinds.iter().any(|kind| {
        [
            atoms._NET_WM_WINDOW_TYPE_POPUP_MENU,
            atoms._NET_WM_WINDOW_TYPE_DROPDOWN_MENU,
            atoms._NET_WM_WINDOW_TYPE_MENU,
        ]
        .contains(kind)
    });

    let manners = [
        (is_bare, Manner::Bare),
        (states.contains(&atoms._NET_WM_STATE_MODAL), Manner::Modal),
        (
            kinds.first() == Some(&atoms._NET_WM_WINDOW_TYPE_DND),
            Manner::Carried,
        ),
        (
            process.first().copied().is_some_and(was_begun_as_a_game),
            Manner::Game,
        ),
        (is_a_menu, Manner::Menu),
    ]
    .into_iter()
    .filter(|(holds, _)| *holds)
    .fold(Manner::empty(), |all, (_, manner)| all | manner);
    let (wants_the_keys, is_urgent) = keys_and_urgency_in(&hints);

    Ok(Told {
        title: if name.is_empty() {
            older_title(older_name, atoms)
        } else {
            shortened(&String::from_utf8_lossy(&name))
        },
        app: class_in(&bytes(answered(class)?)),
        least,
        most,
        belongs_to: numbers(answered(belongs_to)?)
            .first()
            .copied()
            .filter(|parent| *parent != 0),
        manners,
        margins,
        is_a_menu,
        wants_the_keys,
        takes_the_keys_itself: protocols.contains(&atoms.WM_TAKE_FOCUS),
        closes_when_asked: protocols.contains(&atoms.WM_DELETE_WINDOW),
        answers_pings: protocols.contains(&atoms._NET_WM_PING),
        counter,
        is_urgent: is_urgent || states.contains(&atoms._NET_WM_STATE_DEMANDS_ATTENTION),
        states,
        icon: icon_in(&numbers(answered(icon)?)),
    })
}

fn counter_in(counters: &[u32], is_to_be_used: bool) -> Option<u32> {
    counters
        .first()
        .copied()
        .filter(|counter| is_to_be_used && *counter != 0)
}

fn icon_in(numbers: &[u32]) -> Option<Icon> {
    const BEST: u32 = 64;
    const LARGEST: u32 = 512;

    let mut rest = numbers;
    let mut best: Option<(u32, u32, &[u32])> = None;

    while let [width, height, after @ ..] = rest {
        let count = (*width as usize).checked_mul(*height as usize)?;

        if count == 0 || count > after.len() {
            break;
        }

        let (picture, others) = after.split_at(count);
        let side = *width.max(height);
        let suits_better = best.is_none_or(|(known_wide, known_tall, _)| {
            let known = known_wide.max(known_tall);

            if known < BEST {
                side > known
            } else {
                (BEST..known).contains(&side)
            }
        });

        if side <= LARGEST && suits_better {
            best = Some((*width, *height, picture));
        }

        rest = others;
    }

    let (width, height, picture) = best?;

    Some(squared(width, height, picture))
}

fn squared(width: u32, height: u32, picture: &[u32]) -> Icon {
    let side = width.max(height);
    let (left, top) = ((side - width) / 2, (side - height) / 2);
    let mut pixels = vec![0; (side * side * 4) as usize];

    for (at, argb) in (0..).zip(picture) {
        let (across, down) = (left + at % width, top + at / width);

        let place = ((down * side + across) * 4) as usize;
        let [alpha, red, green, blue] = argb.to_be_bytes();
        let shown = |colour: u8| (u16::from(colour) * u16::from(alpha) / 255) as u8;

        pixels[place..place + 4].copy_from_slice(&[shown(blue), shown(green), shown(red), alpha]);
    }

    Icon { side, pixels }
}

pub fn smaller_screens(
    connection: &RustConnection,
    atoms: &Atoms,
    window: Window,
) -> Result<Vec<Area>, ConnectionError> {
    let screens = numbers(answered(connection.get_property(
        false,
        window,
        atoms._XWAYLAND_RANDR_EMU_MONITOR_RECTS,
        AtomEnum::CARDINAL,
        0,
        LONGEST,
    )?)?);

    Ok(screens
        .as_chunks()
        .0
        .iter()
        .map(|&[x, y, width, height]| Area {
            x: x.cast_signed(),
            y: y.cast_signed(),
            width,
            height,
        })
        .collect())
}

fn older_title(reply: Option<GetPropertyReply>, atoms: &Atoms) -> String {
    let Some(reply) = reply.filter(|reply| reply.format == 8) else {
        return String::new();
    };

    if reply.type_ == Atom::from(AtomEnum::STRING) {
        shortened(
            &reply
                .value
                .iter()
                .map(|byte| char::from(*byte))
                .collect::<String>(),
        )
    } else if reply.type_ == atoms.UTF8_STRING {
        shortened(&String::from_utf8_lossy(&reply.value))
    } else {
        shortened(&String::from_utf8_lossy(&reply.value).replace(char::REPLACEMENT_CHARACTER, ""))
    }
}

fn shortened(text: &str) -> String {
    const MOST_LETTERS: usize = 500;

    text.chars()
        .filter(|letter| !letter.is_control())
        .take(MOST_LETTERS)
        .collect()
}

fn class_in(class: &[u8]) -> String {
    let mut parts = class
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty());

    let instance = parts.next().unwrap_or_default();
    let class = parts.next().unwrap_or(instance);

    shortened(&String::from_utf8_lossy(class))
}

fn bounds_in(sizes: &[u32]) -> ((i32, i32), (i32, i32)) {
    const SAYS_LEAST: u32 = 1 << 4;
    const SAYS_MOST: u32 = 1 << 5;
    const LEAST: usize = 5;
    const MOST: usize = 7;

    let said = sizes.first().copied().unwrap_or_default();
    let pair = |is_said: bool, at: usize| {
        let number = |at: usize| sizes.get(at).map_or(0, |number| (*number as i32).max(0));

        if is_said {
            (number(at), number(at + 1))
        } else {
            (0, 0)
        }
    };

    (
        pair(said & SAYS_LEAST != 0, LEAST),
        pair(said & SAYS_MOST != 0, MOST),
    )
}

fn margins_in(margins: &[u32]) -> [i32; 4] {
    let [left, right, top, bottom] = margins else {
        return [0; 4];
    };

    [*left, *top, *right, *bottom].map(|margin| i32::try_from(margin).unwrap_or_default())
}

fn is_bare_by(motif: &[u32]) -> bool {
    const SAYS_DECORATIONS: u32 = 1 << 1;
    const FLAGS: usize = 0;
    const DECORATIONS: usize = 2;

    motif
        .get(FLAGS)
        .is_some_and(|flags| flags & SAYS_DECORATIONS != 0)
        && motif.get(DECORATIONS) == Some(&0)
}

fn keys_and_urgency_in(hints: &[u32]) -> (bool, bool) {
    const SAYS_INPUT: u32 = 1;
    const IS_URGENT: u32 = 1 << 8;

    let flags = hints.first().copied().unwrap_or_default();

    (
        flags & SAYS_INPUT == 0 || hints.get(1) != Some(&0),
        flags & IS_URGENT != 0,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        bounds_in, class_in, counter_in, icon_in, is_bare_by, keys_and_urgency_in, margins_in,
        shortened,
    };

    #[test]
    fn a_counter_of_drawn_sizes_is_heeded_only_where_the_program_says_it_keeps_one() {
        assert_eq!(counter_in(&[7, 8], true), Some(7));
        assert_eq!(counter_in(&[7], false), None);
        assert_eq!(counter_in(&[0], true), None);
        assert_eq!(counter_in(&[], true), None);
    }

    #[test]
    fn a_window_says_its_bounds_only_where_it_means_them() {
        let mut sizes = vec![0; 18];

        sizes[5..9].copy_from_slice(&[100, 50, 800, 600]);

        assert_eq!(bounds_in(&sizes), ((0, 0), (0, 0)));

        sizes[0] = 1 << 4;

        assert_eq!(bounds_in(&sizes), ((100, 50), (0, 0)));

        sizes[0] = 1 << 5;

        assert_eq!(bounds_in(&sizes), ((0, 0), (800, 600)));
        assert_eq!(bounds_in(&[1 << 4, 0]), ((0, 0), (0, 0)));
        assert_eq!(bounds_in(&[]), ((0, 0), (0, 0)));
    }

    #[test]
    fn a_program_is_known_by_its_class_and_else_by_its_instance() {
        assert_eq!(class_in(b"steamwebhelper\0steam\0"), "steam");
        assert_eq!(class_in(b"xterm\0"), "xterm");
        assert_eq!(class_in(b""), "");
    }

    #[test]
    fn a_window_is_bare_only_when_it_says_so() {
        assert!(is_bare_by(&[2, 0, 0, 0, 0]));
        assert!(!is_bare_by(&[2, 0, 1, 0, 0]));
        assert!(!is_bare_by(&[0, 0, 0, 0, 0]));
        assert!(!is_bare_by(&[]));
    }

    #[test]
    fn a_window_wants_the_keys_unless_it_says_that_it_does_not() {
        assert_eq!(keys_and_urgency_in(&[]), (true, false));
        assert_eq!(keys_and_urgency_in(&[1, 0]), (false, false));
        assert_eq!(keys_and_urgency_in(&[1 | 1 << 8, 1]), (true, true));
    }

    #[test]
    fn a_shadow_is_told_left_right_top_bottom() {
        assert_eq!(margins_in(&[1, 2, 3, 4]), [1, 3, 2, 4]);
        assert_eq!(margins_in(&[1, 2]), [0; 4]);
    }

    #[test]
    fn a_title_is_neither_endless_nor_broken_into_lines() {
        assert_eq!(shortened("a\nb"), "ab");
        assert_eq!(shortened(&"x".repeat(9000)).len(), 500);
    }

    #[test]
    fn the_icon_that_suits_is_taken_made_square_and_a_broken_one_is_not_read() {
        let half_red = 0x80ff_0000;
        let mut icons = vec![1, 1, half_red, 2, 1, u32::MAX, half_red];

        let icon = icon_in(&icons).unwrap();

        assert_eq!(icon.side, 2);
        assert_eq!(icon.pixels[..8], [255, 255, 255, 255, 0, 0, 128, 128]);
        assert_eq!(icon.pixels[8..], [0; 8]);

        icons.extend([9000, 9000, 1]);

        assert_eq!(icon_in(&icons), Some(icon));
        assert_eq!(icon_in(&[u32::MAX, u32::MAX, 1]), None);
    }
}
