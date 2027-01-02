use std::{collections::HashSet, path::PathBuf, rc::Rc, sync::Arc};

use vde_programs::{DrawnIcons, Kinds, WantedIcon};
use vde_toolkit::{
    Area, Branch, Drawn, Element, Many, Picks, Ticked, Tone,
    widgets::{Ink, Rect, Size, named},
};
use vde_words::{common, sized};

use super::{
    has_room,
    parts::{
        BESIDE, INSIDE, QuietHead, View, colour_of, draw_a_rail, line, part_of, percent_of,
        pictured, quiet_heads, small, text,
    },
    table::TALL as ROW,
};
use crate::{
    app::{FetchApp, Message, kind_of},
    fetches::Held,
    tree::Tree,
    words,
};

const PROGRESS: f32 = 154.0;
const SIZE: f32 = 114.0;
const PICTURE: u32 = 18;
const TALL: f32 = 26.0;
const PAST_THE_ROW: f32 = 2.0;

struct Listed {
    tree: Rc<Tree>,
    files: Arc<[Held]>,
    rows: Vec<usize>,
    unfolded: HashSet<PathBuf>,
    icons: Rc<DrawnIcons>,
    kinds: Arc<Kinds>,
    columns: Option<Columns>,
}

#[derive(Clone, Copy, Debug)]
struct Columns {
    progress: Option<f32>,
    size: f32,
}

impl Listed {
    fn element(&self, place: usize) -> View {
        let Some((at, node)) = self
            .rows
            .get(place)
            .and_then(|at| Some((*at, self.tree.nodes.get(*at)?)))
        else {
            return Element::Spread;
        };
        let ticked = self.tree.ticked(node, &self.files);

        let size = if ticked == Ticked::Partly {
            let wanted = self.tree.wanted_of(node, &self.files);

            part_of(wanted, node.size)
        } else {
            sized(node.size)
        };

        let tone = if ticked == Ticked::No {
            Tone::Faint
        } else {
            Tone::Plain
        };
        let done = self.tree.done_of(node, &self.files);
        let wanted = self.tree.wanted_of(node, &self.files);

        let share = (wanted > 0).then_some(done as f32 / wanted as f32);

        let end = match self.columns {
            Some(columns) => amounts(columns, share, size, tone),
            None => small(size, Tone::Faint),
        };
        let kind = kind_of(&self.kinds, &node.name, node.is_folder);
        let is_unfolded = self.unfolded.contains(&node.path);

        let branch = Branch {
            name: node.name.clone(),
            depth: node.depth,
            parent: node
                .parent
                .and_then(|parent| self.rows.iter().position(|at| *at == parent)),
            unfolds: node
                .is_folder
                .then(|| (is_unfolded, Message::Unfolds(node.path.clone()))),
            tick: Some((ticked, Message::TicksAFile(at))),
        };

        Element::branch(
            branch,
            vec![
                pictured(self.icons.of(WantedIcon::at(kind, PICTURE)), PICTURE as f32),
                Element::from(Area {
                    least: TALL,
                    ..Area::of(
                        format!("name of {}", node.path.display()),
                        text(&node.name, Size::Plain, tone, false),
                    )
                }),
                end,
            ],
        )
    }
}

fn amounts(columns: Columns, share: Option<f32>, size: String, tone: Tone) -> View {
    const RAIL: f32 = 84.0;
    const AFTER: f32 = 10.0;

    let told = share.map(percent_of);
    let said = [told.clone().unwrap_or_default(), size.clone()].join(" ");

    Element::Drawn(Drawn {
        wide: Some(columns.size + columns.progress.map_or(-INSIDE, |wide| wide - 2.0 * INSIDE)),
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let size_from = rect.right() - on.of(columns.size - INSIDE);
            let cell = Rect {
                x: size_from,
                width: on.of(columns.size - INSIDE),
                ..rect
            };

            on.right(cell, &size, Ink::of(colour_of(tone, &wear), wear.ground));

            let Some((share, told)) = share.zip(told.as_ref()).filter(|_| size_from > rect.x)
            else {
                return;
            };
            let rail = Rect {
                width: on.of(RAIL),
                ..rect
            };
            let after = rail.right() + on.of(AFTER);

            draw_a_rail(share, rail, wear.accent, on);
            on.left(
                Rect {
                    x: after,
                    width: (size_from - after).max(0.0),
                    ..rect
                },
                told,
                Ink::of(wear.faint, wear.ground).small(),
            );
        }),
    })
    .spoken(said)
}

pub fn table(app: &FetchApp, tree: Rc<Tree>, files: Arc<[Held]>) -> View {
    const ROOM_FOR_THE_PROGRESS: f32 = 560.0;

    let columns = Columns {
        progress: has_room(app, ROOM_FOR_THE_PROGRESS).then_some(PROGRESS * app.grown()),
        size: SIZE * app.grown(),
    };
    let mut heads = vec![QuietHead::of(common::name(), None, false)];

    heads.extend(
        columns
            .progress
            .map(|wide| QuietHead::of(words::progress(), Some(wide), false)),
    );
    heads.push(QuietHead::of(words::size(), Some(columns.size), true));

    let number = app.opened.unwrap_or_default();

    Element::stacked(vec![
        quiet_heads(heads),
        line(),
        Element::scrolled(
            format!("files of {number}"),
            Element::around(
                BESIDE - PAST_THE_ROW,
                4.0,
                listed(app, (tree, files), Some(columns)),
            ),
        ),
    ])
}

pub fn rows(app: &FetchApp, tree: Rc<Tree>, files: Arc<[Held]>) -> View {
    listed(app, (tree, files), None)
}

fn listed(
    app: &FetchApp,
    (tree, files): (Rc<Tree>, Arc<[Held]>),
    columns: Option<Columns>,
) -> View {
    let listed = Rc::new(Listed {
        rows: tree.shown(&app.unfolded),
        tree,
        files,
        unfolded: app.unfolded.clone(),
        icons: Rc::clone(&app.icons),
        kinds: Arc::clone(&app.kinds),
        columns,
    });
    let kept = Rc::clone(&listed);

    Element::Many(Many {
        count: listed.rows.len(),
        wide: None,
        tall: ROW,
        is_a_table: true,
        made: Rc::new(move |place| listed.element(place)),
        picks: Some(Picks {
            chosen: Rc::new(app.picked_files().clone()),
            has_the_keys: true,
            said: Rc::new(Message::PicksAFile),
            menu: None,
            gives: None,
        }),
        naming: None,
        named: Some(Rc::new(move |place| {
            kept.rows
                .get(place)
                .and_then(|at| kept.tree.nodes.get(*at))
                .map_or(0, |node| named(("file", &node.path)))
        })),
    })
}
