use std::{rc::Rc, sync::Arc};

use vde_toolkit::{Drawn, Element, Room, Tone, Way, widgets::Icon};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{
    files, graph,
    parts::{Segment, View, bold, fill, fixed, icon, segments, small},
    table,
};
use crate::{
    app::{FetchApp, Message, Part},
    fetches::{Checksum, Details, Download, Stand},
    words,
};

const BESIDE: f32 = 16.0;

pub fn view(app: &FetchApp) -> View {
    const ABOVE: f32 = 12.0;
    const BELOW_THE_HEAD: f32 = 14.0;

    let Some(download) = app.only_chosen() else {
        return Element::Spread;
    };
    let details = app.details.as_ref();

    let body = match (app.part, details) {
        (Part::Servers, Some(details)) => servers(app, details),

        (Part::Files, Some(details)) => Element::around(
            BESIDE - 8.0,
            0.0,
            files::rows(app, Rc::clone(&app.tree), Arc::clone(&details.files)),
        ),

        _ => overview(app, download, details),
    };

    Element::stacked(vec![
        Element::gap(ABOVE),
        Element::around(BESIDE, 0.0, head(app, download)),
        Element::gap(BELOW_THE_HEAD),
        Element::scrolled(
            format!("details {} {:?}", download.number, app.part),
            Element::stacked(vec![body, Element::gap(ABOVE)]),
        ),
    ])
}

fn head(app: &FetchApp, download: &Arc<Download>) -> View {
    let has_files = download.has_files;
    let parts = [
        (words::overview(), Part::Overview),
        if has_files {
            (common::files(), Part::Files)
        } else {
            (words::servers(), Part::Servers)
        },
    ];

    let tabs = parts
        .into_iter()
        .map(|(name, part)| Segment {
            sign: None,
            name: name.to_owned(),
            is_chosen: app.part == part || part != Part::Overview && app.part != Part::Overview,
            means: Message::Turns(part),
        })
        .collect();
    let mut row = vec![fill("name of the details", bold(&download.name))];

    if matches!(download.stand, Stand::NeedsSignIn { .. }) {
        row.push(Element::button(words::sign_in(), Message::SignsIn));
    }

    row.extend([
        segments("parts of the details", tabs, false),
        Element::icon(Icon::Close, Some(Message::ClosesDetails)).told(common::close()),
    ]);
    Element::row(row)
}

fn overview(app: &FetchApp, download: &Arc<Download>, details: Option<&Details>) -> View {
    const GRAPH: f32 = 96.0;
    const GRAPH_IN_LITTLE_ROOM: f32 = 64.0;
    const FACTS: f32 = 276.0;
    const ROOM_FOR_BOTH: f32 = 560.0;
    const BETWEEN: f32 = 14.0;

    let speeds = details.map_or_else(Vec::new, |details| details.speeds.to_vec());
    let has_speeds = speeds.iter().any(|speed| *speed > 0);

    let is_beside = {
        let sidebar = if app.is_narrow() { 0.0 } else { 196.0 };

        (app.size.0 / app.grown() - sidebar) >= ROOM_FOR_BOTH
    };

    let mut left = Vec::new();

    if has_speeds {
        let tall = if is_beside {
            GRAPH
        } else {
            GRAPH_IN_LITTLE_ROOM
        };

        left.extend([graph::of(speeds, tall), Element::gap(12.0)]);
    }

    left.push(whole_rail(download));

    let left = Element::stacked(left);
    let facts = facts(app, download, details);

    if is_beside {
        let beside = if has_speeds {
            Element::Several(
                Way::Across,
                vec![
                    fill("progress of the details", left),
                    Element::blank(4.0, 1.0),
                    fixed("facts", FACTS * app.grown(), facts),
                ],
            )
        } else {
            Element::stacked(vec![left, Element::gap(BETWEEN), facts])
        };

        Element::around(BESIDE, 0.0, beside)
    } else {
        Element::around(
            BESIDE,
            0.0,
            Element::stacked(vec![left, Element::gap(BETWEEN), facts]),
        )
    }
}

fn whole_rail(download: &Arc<Download>) -> View {
    const TALL: f32 = 10.0;
    const ROUND: f32 = 4.0;

    let (drawn, share) = (Arc::clone(download), download.share().unwrap_or_default());

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let radius = on.of(ROUND);

            table::draw_the_parts(&drawn, rect, (radius, true), on);
        }),
    })
    .spoken(words::percent(u64::from((share * 100.0) as u8)))
}

fn facts(app: &FetchApp, download: &Arc<Download>, details: Option<&Details>) -> View {
    let quiet = |icon, told: &str, means| Element::icon(icon, Some(means)).told(told);
    let host = details.map_or("", |details| details.host.as_str());
    let from = if host.is_empty() && download.is_torrent {
        words::torrent().to_owned()
    } else {
        host.to_owned()
    };

    let mut rows = Vec::new();

    if !from.is_empty() {
        rows.push(fact(
            app.grown(),
            words::from(),
            from,
            Some(quiet(
                Icon::Copy,
                words::copy_link(),
                Message::CopiesTheLink,
            )),
        ));
    }

    rows.push(fact(
        app.grown(),
        words::saved_to(),
        name_of(&download.folder),
        Some(quiet(
            Icon::FolderOpen,
            words::show_in_folder(),
            Message::Shows,
        )),
    ));

    rows.extend(limit_facts(app, download));

    if let Stand::Failed(why) = &download.stand {
        rows.push(fact(app.grown(), words::problem(), why.about.clone(), None));
    } else if let Some(size) = download.size.filter(|_| {
        let has_a_checksum = details.is_some_and(|details| details.checksum != Checksum::NotGiven);

        !download.stand.is_finished() && !has_a_checksum
    }) {
        rows.push(fact(
            app.grown(),
            words::downloaded_so_far(),
            words::part_of(sized(download.done), sized(size)),
            None,
        ));
    }

    if let Some(details) = details {
        let checksum = match details.checksum {
            Checksum::NotGiven => None,
            Checksum::CheckedWhenFinished => Some(words::checked_when_finished()),
            Checksum::Matches => Some(words::checksum_matches()),
            Checksum::Differs => Some(words::checksum_differs()),
        };
        let connections: usize = details
            .servers
            .iter()
            .map(|server| server.connections)
            .sum();

        rows.extend(
            checksum.map(|told| fact(app.grown(), words::checksum(), told.to_owned(), None)),
        );

        if connections > 0 {
            rows.push(fact(
                app.grown(),
                words::connections(),
                connections.to_string(),
                None,
            ));
        }
    }

    Element::stacked(rows)
}

fn limit_facts(app: &FetchApp, download: &Arc<Download>) -> Vec<View> {
    if !download.stand.can_be_limited() {
        return Vec::new();
    }

    let quiet = |icon, told: &str, means| Element::icon(icon, Some(means)).told(told);
    let mut end = vec![quiet(
        Icon::Gauge,
        words::speed_limit_of(),
        Message::AsksForALimit,
    )];

    if download.limits.is_limited() {
        end.push(quiet(
            Icon::Undo,
            words::remove_speed_limit(),
            Message::RemovesTheLimits,
        ));
    }

    let end = Element::joined(end);
    let told = |limit: u32| {
        if limit == 0 {
            words::unlimited().to_owned()
        } else {
            words::megabytes_by_second(limit)
        }
    };
    let limits = download.limits;

    if download.is_torrent {
        vec![
            fact(
                app.grown(),
                words::download_limit(),
                told(limits.down),
                Some(end),
            ),
            fact(app.grown(), words::upload_limit(), told(limits.up), None),
        ]
    } else {
        vec![fact(
            app.grown(),
            words::speed_limit(),
            told(limits.down),
            Some(end),
        )]
    }
}

fn fact(grown: f32, name: &str, told: String, end: Option<View>) -> View {
    const NAME: f32 = 96.0;
    const TALL: f32 = 30.0;

    let mut row = vec![
        fixed(
            format!("fact {name}"),
            NAME * grown,
            Element::toned(name, Tone::Faint),
        ),
        fill(format!("told {name}"), Element::text(told)),
    ];

    row.extend(end);

    Element::from(vde_toolkit::Area {
        least: TALL,
        ..vde_toolkit::Area::of(format!("row {name}"), Element::joined(row))
    })
}

fn servers(app: &FetchApp, details: &Details) -> View {
    const TALL: f32 = 32.0;
    const CONNECTIONS: f32 = 110.0;
    const SPEED: f32 = 84.0;

    let rows = details.servers.iter().enumerate().map(|(at, server)| {
        let inner = Element::row(vec![
            icon(Icon::Globe, 14.0, Tone::Faint),
            fill(format!("server {at}"), Element::text(&server.host)),
            fixed(
                format!("connections {at}"),
                CONNECTIONS * app.grown(),
                small(
                    words::connections_count(server.connections as u64),
                    Tone::Faint,
                ),
            ),
            fixed(
                format!("speed {at}"),
                SPEED * app.grown(),
                Element::row(vec![
                    Element::Spread,
                    Element::text(words::by_second(sized(server.speed))),
                ]),
            ),
        ]);

        Element::from(vde_toolkit::Area {
            least: TALL,
            ..vde_toolkit::Area::of(format!("row of server {at}"), inner)
        })
    });
    let all: Vec<View> = rows.collect();

    if all.is_empty() {
        return Element::around(
            BESIDE,
            0.0,
            Element::toned(words::not_connected(), Tone::Faint),
        );
    }

    Element::with_room(
        Room {
            before: BESIDE,
            after: BESIDE,
            ..Room::default()
        },
        Element::stacked(all),
    )
}
