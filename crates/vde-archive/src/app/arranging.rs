use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use vde_toolkit::{Chosen, Desk};

use super::{ArchiveApp, Message};
use crate::{tree::VisibleRow, worker};

impl ArchiveApp {
    pub(super) fn arrange(&mut self, desk: &Desk<Message>) {
        const MOST_AT_ONCE: usize = 2_000;

        self.forget_the_arranging();

        let arranging = self.tree.arranging(&self.search);
        let stop = Arc::new(AtomicBool::new(false));

        if self.tree.nodes.len() > MOST_AT_ONCE {
            self.arranging_stop = Some(Arc::clone(&stop));
            worker::arrange(self.arranging_id, arranging, stop, desk.post());
        } else if let Some(rows) = arranging.rows(&stop) {
            self.are_arranged(rows);
        }
    }

    pub(super) fn are_arranged(&mut self, rows: Vec<VisibleRow>) {
        let stood_on = self.focused_node_id();

        self.arranging_stop = None;
        self.tree.visible = rows.into();

        if stood_on.is_none() || stood_on == self.focused_node_id() {
            return;
        }

        self.chosen = self
            .tree
            .visible
            .iter()
            .position(|row| Some(row.node_id) == stood_on)
            .map_or_else(Chosen::default, Chosen::only);
    }

    pub(super) fn forget_the_arranging(&mut self) {
        if let Some(stop) = self.arranging_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        self.arranging_id += 1;
    }
}
