use vde_toolkit::{
    Area, Element, Room, Tone, Way,
    page_head::{WITHIN_A_SIDE, side},
    soft_graph::{SoftGraph, small as small_graph},
    widgets::{Icon, Size},
};

use super::{is_folded, search, sidebar_wide};
use crate::{
    app::{Message, Page, Tasks},
    graph::{Graph, Stretch},
    naming::Resource,
    parts::{View, fill, icon, line, small, text},
    words,
};

const BESIDE_THE_SIGN: u16 = 12;

pub fn view(app: &Tasks) -> View {
    let is_folded = is_folded(app);
    let mut list = vec![
        place(
            app,
            ("processes", Icon::Start, words::processes()),
            Page::Processes,
            None,
        ),
        place(
            app,
            ("details", Icon::Rows, words::details()),
            Page::Details,
            None,
        ),
        heading(is_folded, words::performance()),
    ];

    list.extend(app.resources().map(|resource| graph_of(app, resource)));
    list.push(heading(is_folded, words::system()));

    let stopped = app.stopped();

    list.extend([
        place(
            app,
            ("startup", Icon::Power, words::startup_apps()),
            Page::Startup,
            None,
        ),
        place(
            app,
            ("users", Icon::Person, words::users()),
            Page::Users,
            None,
        ),
        place(
            app,
            ("services", Icon::Settings, words::services()),
            Page::Services,
            (stopped > 0).then(|| words::stopped_count(stopped as u64)),
        ),
    ]);

    let sought = if is_folded {
        Element::middle(
            Element::bar_button(Icon::Search, Some(Message::BeginsToSearch))
                .told(words::search_processes()),
        )
    } else {
        Element::Typing(search(app))
    };

    side(
        (
            sidebar_wide(app),
            if is_folded { 6.0 } else { WITHIN_A_SIDE },
        ),
        sought,
        Element::with_one_mark(
            "places",
            Element::scrolled("sidebar", Element::Several(Way::Close, list)),
        ),
    )
}

fn heading(is_folded: bool, name: &str) -> View {
    if is_folded {
        Element::around(6.0, 6.0, line())
    } else {
        Element::with_room(
            Room {
                before: 11.0,
                after: 11.0,
                above: 11.0,
                below: 4.0,
            },
            Element::label(name),
        )
    }
}

fn is_within(app: &Tasks, page: &Page) -> bool {
    match &app.page {
        Page::Log(..) => *page == Page::Services,
        Page::Task(_) | Page::One(_) => *page == Page::Processes,
        here => here == page,
    }
}

pub fn named(app: &Tasks, resource: Resource) -> &'static str {
    match (&app.seen.machine.links[..], resource) {
        ([only], Resource::Network) if only.is_wireless => words::wi_fi(),
        ([_], Resource::Network) => words::ethernet(),
        _ => resource.name(),
    }
}

const fn short(resource: Resource) -> fn() -> &'static str {
    match resource {
        Resource::Processor => words::processor,
        Resource::Memory => words::ram,
        Resource::Disk => words::disk,
        Resource::Network => words::net,
        Resource::Graphics => words::graphics,
    }
}

fn graph_of(app: &Tasks, resource: Resource) -> View {
    const WIDE: f32 = 46.0;
    const TALL: f32 = 26.0;
    const TALL_WHEN_FOLDED: f32 = 20.0;

    let is_folded = is_folded(app);
    let is_chosen = app.page == Page::Machine(resource);
    let tone = tone_of(is_chosen);

    let curve = app.curve_of(&app.past, Stretch::of_a_small_one(app.now()), |moment| {
        resource.of(moment)
    });
    let graph = SoftGraph {
        curve,
        most: app.most_of(&app.past, resource),
        ..SoftGraph::default()
    };
    let kept = app.kept(Graph::Small(resource));
    let number = app
        .seen
        .is_measured
        .then(|| resource.told(resource.of(&app.seen.numbers())));
    let name = named(app, resource);

    let inner = if is_folded {
        Element::Several(
            Way::Flush,
            vec![
                Element::middle(small(short(resource)(), tone_of_a_sign(is_chosen))),
                small_graph(graph, (None, TALL_WHEN_FOLDED), kept),
            ],
        )
    } else {
        let mut row = vec![
            small_graph(graph, (Some(WIDE), TALL), kept),
            fill(
                format!("{resource:?}:name"),
                text(name, Size::Plain, tone, false),
            ),
        ];

        if app.page.resource().is_some() {
            row.extend(
                number
                    .clone()
                    .map(|number| text(number, Size::Plain, tone_of_a_sign(is_chosen), false)),
            );
        }

        Element::apart(BESIDE_THE_SIGN, row)
    };

    Area {
        around: (if is_folded { 3.0 } else { 11.0 }, 4.0),
        least: 44.0,
        is_chosen,
        means: Some(Message::Goes(Page::Machine(resource))),
        told: is_folded.then(|| said(name, number)),
        ..Area::of(format!("graph:{resource:?}"), inner)
    }
    .into()
}

fn place(
    app: &Tasks,
    (key, sign, name): (&str, Icon, &str),
    page: Page,
    warned: Option<String>,
) -> View {
    let is_chosen = is_within(app, &page);
    let is_folded = is_folded(app);

    let inner = if is_folded {
        let tone = if warned.is_some() {
            Tone::Warning
        } else {
            tone_of_a_sign(is_chosen)
        };

        Element::middle(icon(sign, 18.0, tone))
    } else {
        let mut row = vec![
            icon(sign, 18.0, tone_of_a_sign(is_chosen)),
            fill(
                format!("{key}:name"),
                text(name, Size::Plain, tone_of(is_chosen), false),
            ),
        ];

        let warning = if is_chosen {
            Tone::Accent
        } else {
            Tone::Warning
        };

        row.extend(warned.clone().map(|told| small(told, warning)));
        Element::apart(BESIDE_THE_SIGN, row)
    };

    Area {
        around: (if is_folded { 10.0 } else { 11.0 }, 2.0),
        least: 34.0,
        is_chosen,
        means: Some(Message::Goes(page)),
        told: (is_folded || warned.is_some()).then(|| said(name, warned)),
        ..Area::of(key, inner)
    }
    .into()
}

fn said(name: &str, more: Option<String>) -> String {
    match more {
        Some(more) => format!("{name} \u{b7} {more}"),
        None => name.to_owned(),
    }
}

const fn tone_of(is_chosen: bool) -> Tone {
    if is_chosen { Tone::Accent } else { Tone::Plain }
}

const fn tone_of_a_sign(is_chosen: bool) -> Tone {
    if is_chosen { Tone::Accent } else { Tone::Faint }
}
