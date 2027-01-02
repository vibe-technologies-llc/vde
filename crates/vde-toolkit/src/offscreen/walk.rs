use std::time::Instant;

use vde_aloud::{Node, Role, State};

use super::Offscreen;
use crate::app::App;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Walked {
    pub stops: usize,
    pub nameless: Vec<String>,
    pub unreached: Vec<String>,
}

impl<A: App> Offscreen<A> {
    pub fn reads_aloud(&mut self) -> Vec<String> {
        self.face.is_told_of_the_screen_reader(true);
        self.face.settle(Instant::now());

        let mut names = Vec::new();

        names_of(&self.face.heard(true).window, &mut names);
        names
    }

    pub fn name_of_the_focused(&mut self) -> Option<String> {
        self.face.is_told_of_the_screen_reader(true);
        self.face.settle(Instant::now());

        let window = self.face.heard(true).window;

        focused_in(&window).and_then(|focused| name_of(&window, focused))
    }

    pub fn walks_by_keys(&mut self) -> Walked {
        self.walk_summary()
    }
}

fn names_of(node: &Node, names: &mut Vec<String>) {
    if !node.name.is_empty() {
        names.push(node.name.clone());
    }

    for child in &node.children {
        names_of(child, names);
    }
}

pub(super) fn name_of(node: &Node, id: u64) -> Option<String> {
    if node.id == id {
        return Some(node.name.clone());
    }

    node.children.iter().find_map(|child| name_of(child, id))
}

pub(super) fn focused_in(node: &Node) -> Option<u64> {
    node.children
        .iter()
        .find_map(focused_in)
        .or_else(|| node.states.has(State::Focused).then_some(node.id))
}

pub(super) fn takes_a_name(node: &Node) -> bool {
    node.acts.press
        || node.acts.set
        || node.acts.write
        || matches!(
            node.role,
            Role::Button
                | Role::Switch
                | Role::CheckBox
                | Role::RadioButton
                | Role::Slider
                | Role::ComboBox
                | Role::Entry
                | Role::SecretEntry
                | Role::ListItem
                | Role::Tab
                | Role::MenuItem
                | Role::Image
        )
}
