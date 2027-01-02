use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Many, Tone,
    widgets::{Icon, Ink, Rect, Sketch, named},
};
use vde_words::sized;

use super::{
    AROUND, has_room,
    parts::{BESIDE, INSIDE, QuietHead, View, draw_a_rail, line, quiet_heads, small},
    table::TALL,
};
use crate::{
    app::{Detail, FetchApp},
    fetches::{Details, Download, Peer},
    words,
};

#[derive(Clone, Copy, Debug)]
struct Columns {
    program: Option<f32>,
    held: f32,
    down: f32,
    up: f32,
}

impl Columns {
    fn of(app: &FetchApp) -> Self {
        const ROOM_FOR_THE_PROGRAM: f32 = 600.0;

        let of = |wide: f32| wide * app.grown();

        Self {
            program: has_room(app, ROOM_FOR_THE_PROGRAM).then(|| of(120.0)),
            held: of(138.0),
            down: of(92.0),
            up: of(92.0),
        }
    }
}

pub fn table(app: &FetchApp, download: &Download, details: &Details) -> View {
    if details.peers.is_empty() {
        return Element::around(
            AROUND,
            12.0,
            Element::stacked(vec![
                small(words::not_connected(), Tone::Faint),
                Element::Spread,
            ]),
        );
    }

    let columns = Columns::of(app);
    let peers = Rc::new(app.details_sorted.peers(&details.peers));
    let known = Rc::clone(&peers);
    let head =
        |name, wide, is_at_the_end, by| QuietHead::of(name, wide, is_at_the_end).sorts(app, by);
    let mut heads = vec![head(words::address(), None, false, Detail::Name)];

    heads.extend(
        columns
            .program
            .map(|wide| head(words::program(), Some(wide), false, Detail::Program)),
    );
    heads.extend([
        head(words::has(), Some(columns.held), false, Detail::Held),
        head(words::download(), Some(columns.down), true, Detail::Down),
        head(words::upload(), Some(columns.up), true, Detail::Up),
    ]);

    let many = Element::Many(Many {
        count: peers.len(),
        wide: None,
        tall: TALL,
        is_a_table: true,
        made: Rc::new(move |at| {
            peers
                .get(at)
                .map_or(Element::Spread, |peer| row(peer.clone(), columns))
        }),
        picks: None,
        naming: None,
        named: Some(Rc::new(move |at| {
            known
                .get(at)
                .map_or(0, |peer| named(("peer", &peer.address)))
        })),
    });

    Element::stacked(vec![
        quiet_heads(heads),
        line(),
        Element::scrolled(
            format!("peers of {}", download.number),
            Element::around(BESIDE, 4.0, many),
        ),
    ])
}

fn row(peer: Peer, columns: Columns) -> View {
    let by_second = |speed| words::by_second(sized(speed));
    let (down, up) = (by_second(peer.down), by_second(peer.up));
    let held = words::percent(u64::from(peer.percent_held));
    let said = [
        &peer.address,
        &peer.program,
        &held,
        &format!("{} {down}", words::download()),
        &format!("{} {up}", words::upload()),
    ]
    .into_iter()
    .filter(|told| !told.is_empty())
    .cloned()
    .collect::<Vec<_>>()
    .join(", ");

    let key = format!("peer {}", peer.address);
    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            draw(&peer, columns, [&held, &down, &up], rect, on);
        }),
    });

    Area {
        least: TALL,
        ..Area::of(key, drawn.spoken(said))
    }
    .into()
}

fn draw(
    peer: &Peer,
    columns: Columns,
    [held, down, up]: [&str; 3],
    rect: Rect,
    on: &mut Sketch<'_>,
) {
    const SIGN: f32 = 16.0;
    const AFTER: f32 = 10.0;
    const RAIL: f32 = 64.0;

    let wear = *on.wear;
    let inside = on.of(INSIDE);
    let clear = Ink::of(wear.text, wear.ground);
    let quiet = Ink::of(wear.faint, wear.ground);
    let mut right = rect.right();

    let mut takes = |wide: f32| {
        right -= wide;
        Rect {
            x: right + inside,
            width: (wide - 2.0 * inside).max(0.0),
            ..rect
        }
    };
    let ink_of = |speed: u64| if speed == 0 { quiet } else { clear };

    let cell = takes(on.of(columns.up));

    on.right(cell, up, ink_of(peer.up));

    let cell = takes(on.of(columns.down));

    on.right(cell, down, ink_of(peer.down));

    let cell = takes(on.of(columns.held));
    let rail = Rect {
        width: on.of(RAIL).min(cell.width),
        ..cell
    };
    let after = rail.right() + on.of(AFTER);

    draw_a_rail(f32::from(peer.percent_held) / 100.0, rail, wear.faint, on);
    on.left(
        Rect {
            x: after,
            width: (cell.right() + inside - after).max(0.0),
            ..cell
        },
        held,
        quiet.small(),
    );

    if let Some(wide) = columns.program {
        let cell = takes(on.of(wide));

        on.left(cell, &peer.program, quiet);
    }

    let sign = Rect {
        x: rect.x + inside,
        width: on.of(SIGN),
        ..rect
    };
    let from = sign.right() + on.of(AFTER);

    on.icon_within(sign, SIGN, Icon::Person, wear.faint, wear.ground);
    on.left(
        Rect {
            x: from,
            width: (right - from).max(0.0),
            ..rect
        },
        &peer.address,
        clear,
    );
}
