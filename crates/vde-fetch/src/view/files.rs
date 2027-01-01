use std::{collections::HashSet, path::PathBuf, rc::Rc, sync::Arc};

use vde_programs::{DrawnIcons, Kinds, WantedIcon};
use vde_toolkit::{
    Area, Branch, Element, Many, Ticked, Tone,
    widgets::{Size, named},
};
use vde_words::sized;

use super::{
    parts::{View, pictured, small, text},
    table::ROW,
};
use crate::{
    app::{FetchApp, Message, kind_of},
    fetches::Held,
    tree::Tree,
    words,
};

const PICTURE: u32 = 18;
const TALL: f32 = 26.0;

struct Listed {
    tree: Rc<Tree>,
    files: Arc<[Held]>,
    rows: Vec<usize>,
    unfolded: HashSet<PathBuf>,
    icons: Rc<DrawnIcons>,
    kinds: Arc<Kinds>,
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

            words::part_of(sized(wanted), sized(node.size))
        } else {
            sized(node.size)
        };

        let tone = if ticked == Ticked::No {
            Tone::Faint
        } else {
            Tone::Plain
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
                small(size, Tone::Faint),
            ],
        )
    }
}

pub fn rows(app: &FetchApp, tree: Rc<Tree>, files: Arc<[Held]>) -> View {
    let listed = Rc::new(Listed {
        rows: tree.shown(&app.unfolded),
        tree,
        files,
        unfolded: app.unfolded.clone(),
        icons: Rc::clone(&app.icons),
        kinds: Arc::clone(&app.kinds),
    });
    let kept = Rc::clone(&listed);

    Element::Many(Many {
        count: listed.rows.len(),
        wide: None,
        tall: ROW,
        is_a_table: true,
        made: Rc::new(move |place| listed.element(place)),
        picks: None,
        naming: None,
        named: Some(Rc::new(move |place| {
            kept.rows
                .get(place)
                .and_then(|at| kept.tree.nodes.get(*at))
                .map_or(0, |node| named(("file", &node.path)))
        })),
    })
}
