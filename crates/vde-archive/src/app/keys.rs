use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_toolkit::{App, Chosen, Desk, Heeded, Keys, OwnAsked, Pick, is_leftward_now};

use super::{ArchiveApp, Message, Stage};
use crate::view;

impl ArchiveApp {
    pub(super) fn handle_key(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        if event.stroke == Stroke::Release {
            return Heeded::Not;
        }

        let ctrl = event.modifiers == Modifiers::CONTROL;
        let plain = event.modifiers.is_empty();
        let in_field = matches!(desk.who_has_the_keys(), Keys::Field(_));

        if self.dialog.is_some() {
            if plain && event.key == Key::Escape {
                self.dialog = None;
                return Heeded::Anew;
            }

            return Heeded::Not;
        }

        if self.own.is_in_front() {
            if plain && event.key == Key::Escape {
                self.own.leave();
                return Heeded::Anew;
            }

            return Heeded::Not;
        }

        if ctrl {
            match event.key {
                Key::Letter(',') => {
                    self.update(Message::Own(OwnAsked::Open), desk);
                    return Heeded::Anew;
                }

                Key::Letter('o') if self.working.is_none() => {
                    self.update(Message::OpenArchiveChooser, desk);
                    return Heeded::Anew;
                }

                Key::Letter('n') if self.working.is_none() => {
                    self.update(Message::StartNewArchiveChooser, desk);
                    return Heeded::Anew;
                }

                Key::Letter('l') if self.stage == Stage::Card && self.path.is_some() => {
                    self.update(Message::LookInside, desk);
                    return Heeded::Anew;
                }

                Key::Letter('f') if self.stage == Stage::Inside => {
                    desk.give_the_keys_to_a_field(view::SEARCH_KEY);
                    return Heeded::Anew;
                }

                Key::Letter('a') if self.stage == Stage::Inside && !in_field => {
                    self.tree.tick_all_toggle();
                    return Heeded::Anew;
                }

                Key::Letter('z') if !in_field => {
                    if self.last_undo.is_some()
                        || self
                            .done
                            .as_ref()
                            .is_some_and(|done| done.binned_archive.is_some())
                    {
                        self.update(Message::UndoLast, desk);
                        return Heeded::Anew;
                    }
                }

                Key::Letter(' ') if self.stage == Stage::Inside && !in_field => {
                    if let Some(id) = self.focused_node_id() {
                        self.tree.toggle_tick(id);
                        return Heeded::Anew;
                    }
                }

                Key::Enter => {
                    return self.trigger_main_action(desk);
                }

                _ => {}
            }
        }

        if plain {
            match event.key {
                Key::Escape => {
                    if self.stage == Stage::Working {
                        return Heeded::AsBefore;
                    }

                    if self.close_preview() {
                        return Heeded::Anew;
                    }

                    if self.stage == Stage::Inside && !self.search.is_empty() {
                        self.search.clear();
                        self.tree.rebuild_visible("");
                        return Heeded::Anew;
                    }

                    if self.stage == Stage::Inside {
                        self.set_stage(Stage::Card);
                        return Heeded::Anew;
                    }

                    if self.stage == Stage::Tested {
                        self.set_stage(if self.open_inside_requested {
                            Stage::Inside
                        } else {
                            Stage::Card
                        });
                        return Heeded::Anew;
                    }

                    desk.close();
                    return Heeded::Anew;
                }

                Key::Enter if !in_field => match self.stage {
                    Stage::Card => {
                        self.update(Message::UnpackAll, desk);
                        return Heeded::Anew;
                    }

                    Stage::Inside => {
                        if let Some(place) = self.chosen.stands_at() {
                            self.handle_pick(Pick::Open(place), desk);
                            return Heeded::Anew;
                        }
                    }

                    _ => {}
                },

                Key::Letter(' ') if self.stage == Stage::Inside && !in_field => {
                    if let Some(id) = self.focused_node_id() {
                        let node = &self.tree.nodes[id];

                        if !node.is_folder {
                            self.toggle_preview_for(node.path.clone(), desk);
                            return Heeded::Anew;
                        }
                    }
                }

                Key::Insert if self.stage == Stage::Inside && !in_field => {
                    if let Some(id) = self.focused_node_id() {
                        self.tree.toggle_tick(id);
                        return Heeded::Anew;
                    }
                }

                Key::Delete if self.stage == Stage::Inside && !in_field && self.can_edit() => {
                    let chosen = self.tree.chosen_paths();
                    let targets = if !chosen.is_empty() {
                        chosen
                    } else if let Some(id) = self.focused_node_id() {
                        vec![self.tree.nodes[id].path.clone()]
                    } else {
                        Vec::new()
                    };

                    if !targets.is_empty() {
                        self.update(Message::DeleteEntries(targets), desk);
                        return Heeded::Anew;
                    }
                }

                Key::Function(2) if self.stage == Stage::Inside && !in_field && self.can_edit() => {
                    if let Some(id) = self.focused_node_id() {
                        let path = self.tree.nodes[id].path.clone();

                        self.update(Message::StartRename(path), desk);
                        return Heeded::Anew;
                    }
                }

                Key::Left | Key::Right if self.stage == Stage::Inside && !in_field => {
                    let expand = if is_leftward_now() {
                        event.key == Key::Left
                    } else {
                        event.key == Key::Right
                    };

                    if let Some(id) = self.focused_node_id() {
                        if self.tree.nodes[id].is_folder {
                            if self.tree.set_expanded(id, expand, &self.search) {
                                return Heeded::Anew;
                            }
                        } else if !expand
                            && let Some(parent_id) = self.tree.nodes[id].parent
                            && let Some(place) = self
                                .tree
                                .visible
                                .iter()
                                .position(|row| row.node_id == parent_id)
                        {
                            self.chosen = Chosen::only(place);
                            return Heeded::Anew;
                        }
                    }
                }

                Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown
                    if self.stage == Stage::Inside
                        && !in_field
                        && !self.tree.visible.is_empty() =>
                {
                    let count = self.tree.visible.len();
                    let current = self.chosen.stands_at().unwrap_or(0);

                    let next = match event.key {
                        Key::Up => current.saturating_sub(1),
                        Key::Down => (current + 1).min(count - 1),
                        Key::Home => 0,
                        Key::End => count - 1,
                        Key::PageUp => current.saturating_sub(12),
                        Key::PageDown => (current + 12).min(count - 1),
                        _ => current,
                    };

                    self.chosen = Chosen::only(next);
                    return Heeded::Anew;
                }

                _ => {}
            }
        }

        Heeded::Not
    }

    pub(super) fn trigger_main_action(&mut self, desk: &mut Desk<Message>) -> Heeded {
        match self.stage {
            Stage::Card => {
                self.update(Message::UnpackAll, desk);
                Heeded::Anew
            }

            Stage::Inside => {
                let (chosen_count, _) = self.tree.chosen_summary();

                if chosen_count > 0 {
                    self.update(Message::UnpackChosen, desk);
                } else {
                    self.update(Message::UnpackAll, desk);
                }

                Heeded::Anew
            }

            Stage::NewArchive => {
                self.update(Message::ConfirmPack, desk);
                Heeded::Anew
            }

            Stage::Done => {
                if let Some(done) = &self.done {
                    let path = done.result_path.clone();

                    self.update(Message::ShowInFiles(path), desk);
                    return Heeded::Anew;
                }

                Heeded::Not
            }

            _ => Heeded::Not,
        }
    }
}
