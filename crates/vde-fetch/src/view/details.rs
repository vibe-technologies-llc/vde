use std::{rc::Rc, sync::Arc};

use vde_toolkit::{
    Area, Drawn, Element, Ground, Menus, Room, Tone,
    page_head::{PageHead, Quiet},
    widgets::{Icon, Ink, Rect, Size},
};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{
    AROUND, blocks, files, graph, has_room, menus, more,
    parts::{
        INSIDE, Lie, QuietHead, View, choices, facts, fill, fixed, icon, line, part_of, pictured,
        quiet_heads, small,
    },
    pauses_or_goes_on, peers,
    table::{TALL, lasting},
};
use crate::{
    app::{Detail, FetchApp, Message, Part},
    fetches::{Checksum, Details, Download, Held, Stand},
    words,
};

const BETWEEN: f32 = 16.0;

pub fn view(app: &FetchApp, download: &Arc<Download>) -> View {
    let details = app.details.as_ref();
    let mut above = vec![told(app, download, details)];

    above.extend(trouble(download));

    if let Some(details) = details.filter(|_| has_blocks(download)) {
        let rows = if download.is_torrent { 7 } else { 8 };

        above.extend([
            Element::gap(BETWEEN),
            blocks::of(download, details, (rows, app.pointed)),
        ]);
    }

    let above = Element::around(AROUND, 4.0, Element::stacked(above));
    let mut all = vec![head(app, download), above];

    match details {
        _ if download.is_with_a_provider() => all.push(Element::Spread),
        Some(details) if download.is_torrent => all.extend(of_a_torrent(app, download, details)),
        Some(details) => all.push(scrolled(
            download,
            "servers",
            vec![curve(app, download, details), servers(app, details)],
        )),
        None => all.push(Element::Spread),
    }

    Element::stacked(all)
}

const fn has_blocks(download: &Download) -> bool {
    let has_any = download.stand.is_running() || download.done > 0;

    download.size.is_some() && has_any && !matches!(download.stand, Stand::Finished { .. })
}

fn scrolled(download: &Download, part: &str, all: Vec<View>) -> View {
    Element::scrolled(
        format!("{part} of {}", download.number),
        Element::stacked(all),
    )
}

fn head(app: &FetchApp, download: &Arc<Download>) -> View {
    const PICTURE: u32 = 32;
    const ROOM_FOR_THE_WORDS: f32 = 680.0;

    let has_words = has_room(app, ROOM_FOR_THE_WORDS);
    let kind = app.kind_of(download.named_for_its_kind(), download.has_files);
    let from = match app.details.as_ref().map(|details| details.host.as_str()) {
        Some(host) if !host.is_empty() => host.to_owned(),
        _ if download.is_torrent => words::torrent().to_owned(),
        _ => String::new(),
    };
    let folder = name_of(&download.folder);

    let about = if from.is_empty() {
        words::saved_to_alone(folder)
    } else {
        format!("{from} \u{b7} {}", words::saved_to(folder))
    };

    let mut commands = vec![match &download.stand {
        Stand::NeedsSignIn { .. } => Quiet {
            has_words,
            ..Quiet::of(
                "sign-in",
                Icon::Key,
                words::sign_in(),
                Some(Message::SignsIn),
            )
        }
        .element(),
        Stand::NeedsPlainText { .. } => Quiet {
            has_words,
            ..Quiet::of(
                "plain-text",
                Icon::Key,
                words::send_without_encryption(),
                Some(Message::AllowsWithoutEncryption(download.number)),
            )
        }
        .element(),
        stand if stand.has_failed() => Quiet {
            has_words,
            ..Quiet::of(
                "retry",
                Icon::Restart,
                words::retry(),
                Some(Message::GoesOn),
            )
        }
        .element(),
        Stand::Finished { .. } => Quiet {
            has_words,
            ..Quiet::of("open", Icon::Open, common::open(), Some(Message::Opens))
        }
        .element(),
        _ => pauses_or_goes_on(app, has_words),
    }];

    if download.can_be_limited() {
        let menu = menus::limits_of_what_is_chosen(app);
        let menu: Menus<Message> = Rc::new(move || menu.clone());

        commands.push(
            Quiet {
                has_words,
                menu: Some(menu),
                ..Quiet::of("limit", Icon::Gauge, words::speed_limit(), None)
            }
            .element(),
        );
    }

    if has_words && !download.is_with_a_provider() {
        commands.push(
            Quiet::of(
                "folder",
                Icon::FolderOpen,
                words::show_in_folder(),
                Some(Message::Shows),
            )
            .element(),
        );
    }

    commands.push(more(menus::of_the_opened(app)));

    let named = Element::around(0.0, 12.0, named(&download.name, about, app.grown()));

    PageHead {
        before: vec![Element::apart(
            6,
            vec![
                Element::bar_button(Icon::Back, Some(Message::StepBack)).told(words::back()),
                pictured(app.icon_at(&kind, PICTURE), PICTURE as f32),
            ],
        )],
        name: named,
        ..PageHead::of("", commands)
    }
    .element()
}

fn named(name: &str, about: String, grown: f32) -> View {
    const NAME: f32 = 22.0;
    const ABOUT: f32 = 16.0;

    let said = format!("{name}, {about}");
    let name = name.to_owned();

    Element::Drawn(Drawn {
        wide: None,
        tall: (NAME + ABOUT) * grown,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let above = Rect {
                height: on.of(NAME * grown),
                ..rect
            };
            let below = Rect {
                y: above.bottom(),
                height: on.of(ABOUT * grown),
                ..rect
            };

            on.left(
                above,
                &name,
                Ink::of(wear.text, wear.ground).sized(Size::Large).bold(),
            );
            on.left(below, &about, Ink::of(wear.faint, wear.ground).small());
        }),
    })
    .spoken(said)
}

fn told(app: &FetchApp, download: &Arc<Download>, details: Option<&Details>) -> View {
    const ROOM_FOR_ONE_ROW: f32 = 560.0;

    let is_running = download.stand.is_running();
    let wanted = details
        .filter(|details| download.is_torrent && !details.files.is_empty())
        .map(|details| loaded_and_wanted(&details.files));
    let (done, size) = match wanted {
        Some((done, size)) => (done, Some(size)),
        None => (download.done, download.size),
    };
    let so_far = match size {
        _ if download.is_with_a_provider() => (words::progress(), share_with_a_provider(download)),
        Some(size) if download.stand.is_finished() => (words::size(), sized(size)),
        Some(size) => (words::downloaded_so_far(), part_of(done, size)),
        None => (words::downloaded_so_far(), sized(done)),
    };
    let by_second = |speed| words::by_second(sized(speed));
    let is_wide = has_room(app, ROOM_FOR_ONE_ROW);
    let mut all = vec![so_far];

    if let Some(size) = download.size.filter(|_| download.is_with_a_provider()) {
        all.push((words::size(), sized(size)));
    }

    if is_running && !download.stand.is_finished() {
        all.push((
            if download.is_torrent {
                words::download()
            } else {
                words::speed()
            },
            by_second(download.speed),
        ));
    }

    if is_running && download.is_torrent {
        all.push((words::upload(), by_second(download.up)));
    }

    if let Some(left) = download.time_left.filter(|_| is_running) {
        all.push((words::time_left(), lasting(left.as_secs())));
    }

    if let Some(details) = details {
        if download.is_torrent {
            if details.sent > 0 {
                all.push((words::shared_so_far(), sized(details.sent)));
            }
        } else if is_running {
            all.push((words::connections(), details.connections().to_string()));
        }

        let checksum = match details.checksum {
            Checksum::NotGiven => None,
            Checksum::CheckedWhenFinished => is_wide.then(words::checked_when_finished),
            Checksum::Matches => Some(words::checksum_matches()),
            Checksum::Differs => Some(words::checksum_differs()),
        };

        all.extend(checksum.map(|told| (words::checksum(), told.to_owned())));
    }

    let in_a_row = if is_wide { all.len() } else { 2 };

    facts(
        "facts of a download",
        (Lie::InRowsOf(in_a_row), app.grown()),
        all,
    )
}

fn share_with_a_provider(download: &Download) -> String {
    match &download.stand {
        Stand::WithProvider {
            word,
            percent: Some(percent),
            ..
        } => format!("{word} \u{b7} {}", words::percent(u64::from(*percent))),
        Stand::WithProvider { word, .. } => word.clone(),
        Stand::Failed(why) => why.short.clone(),
        stand => super::table::name_of_a_stand(stand).to_owned(),
    }
}

fn loaded_and_wanted(files: &[Held]) -> (u64, u64) {
    files
        .iter()
        .filter(|file| file.is_wanted && !file.is_padding)
        .fold((0, 0), |(done, size), file| {
            (done + file.done, size + file.size)
        })
}

fn trouble(download: &Download) -> Option<View> {
    let told = match &download.stand {
        Stand::Failed(why) => why.about.clone(),
        Stand::NeedsSignIn { host } => words::host_needs_sign_in(host),
        Stand::NeedsPlainText { host } => words::why_plain_text_about(host),
        Stand::NameTaken => words::name_taken().to_owned(),
        _ => return None,
    };

    let strip = Area {
        ground: Ground::Warning,
        around: (12.0, 6.0),
        least: 34.0,
        ..Area::of(
            "trouble",
            Element::row(vec![
                icon(Icon::Trouble, 16.0, Tone::Warning),
                fill("what the trouble is", Element::toned(told, Tone::Warning)),
            ]),
        )
    };

    Some(Element::stacked(vec![Element::gap(BETWEEN), strip.into()]))
}

fn curve(app: &FetchApp, download: &Download, details: &Details) -> View {
    const TALL: f32 = 110.0;
    const ROOM_FOR_THE_CURVE: f32 = 560.0;

    if !download.stand.is_running() || !has_room(app, ROOM_FOR_THE_CURVE) {
        return Element::gap(BETWEEN - 4.0);
    }

    Element::with_room(
        Room {
            before: AROUND,
            after: AROUND,
            above: BETWEEN - 4.0,
            below: BETWEEN - 2.0,
        },
        graph::of(
            &details.last_minute,
            (TALL, 3, app.grown()),
            (words::minute_ago(), app.graphs.of_one.clone()),
        ),
    )
}

fn servers(app: &FetchApp, details: &Details) -> View {
    const CONNECTIONS: f32 = 110.0;
    const SPEED: f32 = 110.0;

    if details.servers.is_empty() {
        return Element::gap(0.0);
    }

    let (connections, speed) = (CONNECTIONS * app.grown(), SPEED * app.grown());

    let head =
        |name, wide: Option<f32>, by| QuietHead::of(name, wide, wide.is_some()).sorts(app, by);

    let heads = quiet_heads(vec![
        head(words::servers(), None, Detail::Name),
        head(words::connections(), Some(connections), Detail::Connections),
        head(words::speed(), Some(speed), Detail::Down),
    ]);
    let servers = app.details_sorted.servers(&details.servers);

    let rows = servers.into_iter().map(|(at, server)| {
        let number = |key: &str, wide, told: String, tone| {
            fixed(
                format!("{key} {at}"),
                wide,
                Element::around(
                    INSIDE,
                    0.0,
                    Element::row(vec![Element::Spread, Element::toned(told, tone)]),
                ),
            )
        };
        let inner = Element::joined(vec![
            fill(
                format!("server {at}"),
                Element::around(
                    INSIDE,
                    0.0,
                    Element::row(vec![
                        icon(Icon::Globe, 16.0, Tone::Faint),
                        fill(format!("host {at}"), Element::text(&server.host)),
                    ]),
                ),
            ),
            number(
                "connections",
                connections,
                server.connections.to_string(),
                Tone::Faint,
            ),
            number(
                "speed",
                speed,
                words::by_second(sized(server.speed)),
                Tone::Plain,
            ),
        ]);

        let row = Area {
            least: TALL,
            means: Some(Message::PointsAt(Some(at))),
            ..Area::of(format!("row of server {at}"), inner)
        };

        Element::LookedAt(
            Rc::new(move |is_looked_at| Message::PointsAt(is_looked_at.then_some(at))),
            Box::new(row.into()),
        )
    });

    Element::stacked(vec![
        heads,
        line(),
        Element::around(8.0, 4.0, Element::stacked(rows.collect())),
    ])
}

fn of_a_torrent(app: &FetchApp, download: &Arc<Download>, details: &Details) -> Vec<View> {
    const AS_WIDE_AS_THE_WORDS: f32 = 172.0;

    let parts = [
        (common::files(), Part::Files),
        (words::peers(), Part::Peers),
        (words::overview(), Part::Overview),
    ]
    .map(|(name, part)| (name.to_owned(), app.part == part, Message::Turns(part)))
    .to_vec();

    let (place, beside, shown) = match app.part {
        Part::Files => (
            0,
            files_told(details),
            files::table(app, Rc::clone(&app.tree), Arc::clone(&details.files)),
        ),
        Part::Peers => (
            1,
            words::connected_of(
                details.peers.len() as u64,
                u64::from(details.known_people).max(details.peers.len() as u64),
            ),
            peers::table(app, download, details),
        ),
        Part::Overview => (
            2,
            String::new(),
            scrolled(
                download,
                "overview",
                vec![
                    curve(app, download, details),
                    servers_of_the_web(app, details),
                ],
            ),
        ),
    };
    let tabs = Element::row(vec![
        Element::at_most(AS_WIDE_AS_THE_WORDS * app.grown(), choices(parts)),
        Element::Spread,
        small(beside, Tone::Faint),
    ]);

    vec![
        Element::gap(4.0),
        Element::around(AROUND, 0.0, tabs),
        Element::tab_of(
            "parts of a torrent",
            (place, format!("{} {:?}", download.number, app.part)),
            shown,
        ),
    ]
}

fn files_told(details: &Details) -> String {
    let (wanted, whole) = details.files.iter().filter(|file| !file.is_padding).fold(
        (0, 0),
        |(wanted, whole), file| {
            (
                wanted + if file.is_wanted { file.size } else { 0 },
                whole + file.size,
            )
        },
    );

    if wanted == whole {
        words::all_selected(sized(whole))
    } else {
        words::selected(part_of(wanted, whole))
    }
}

fn servers_of_the_web(app: &FetchApp, details: &Details) -> View {
    let of_the_web: Vec<_> = details
        .servers
        .iter()
        .filter(|server| !details.peers.iter().any(|peer| peer.address == server.host))
        .cloned()
        .collect();

    servers(
        app,
        &Details {
            servers: of_the_web.into(),
            ..details.clone()
        },
    )
}
