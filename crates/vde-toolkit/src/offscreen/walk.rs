use std::{
    collections::{BTreeMap, HashSet},
    time::Instant,
};

use vde_aloud::{Node, Role, State};
use vde_core::{Key, KeyEvent, Modifiers};

use super::Offscreen;
use crate::app::App;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Walked {
    pub stops: usize,
    pub nameless: Vec<String>,
    pub unreached: Vec<String>,
}

#[derive(Default)]
struct Seen {
    told_as: String,
    is_nameless: bool,
    is_worked: bool,
    is_reached: bool,
}

#[derive(Clone, Copy, Default)]
struct Within<'a> {
    name: &'a str,
    is_a_focused_list: bool,
    is_the_title_bar: bool,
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
        const STEPS: usize = 600;

        self.face.is_told_of_the_screen_reader(true);
        self.face.settle(Instant::now());

        let mut seen = BTreeMap::new();
        let mut stops = HashSet::new();
        let mut first = None;

        for _ in 0..STEPS {
            let window = self.face.heard(true).window;
            let focused = focused_in(&window);

            noted(&window, Within::default(), &mut seen);

            if let Some(focused) = focused {
                if first == Some(focused) && stops.len() > 1 {
                    break;
                }

                first.get_or_insert(focused);
                stops.insert(focused);
            }

            self.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
        }

        let said = |wanted: fn(&Seen) -> bool| {
            seen.values()
                .filter(|one| wanted(one))
                .map(|one| one.told_as.clone())
                .collect()
        };

        Walked {
            stops: stops.len(),
            nameless: said(|one| one.is_nameless),
            unreached: said(|one| one.is_worked && !one.is_reached),
        }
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

fn name_of(node: &Node, id: u64) -> Option<String> {
    if node.id == id {
        return Some(node.name.clone());
    }

    node.children.iter().find_map(|child| name_of(child, id))
}

fn focused_in(node: &Node) -> Option<u64> {
    node.children
        .iter()
        .find_map(focused_in)
        .or_else(|| node.states.has(State::Focused).then_some(node.id))
}

fn takes_a_name(node: &Node) -> bool {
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

fn noted(node: &Node, within: Within<'_>, seen: &mut BTreeMap<u64, Seen>) {
    let is_a_choice_of_the_focused = node
        .children
        .iter()
        .any(|child| child.role == Role::RadioButton && child.states.has(State::Focused));
    let is_focused = node.states.has(State::Focused);
    let is_worked = (node.acts.press || node.acts.open || node.acts.set || node.acts.write)
        && node.states.has(State::Enabled)
        && !within.is_the_title_bar;

    let one = seen.entry(node.id).or_default();

    one.told_as = format!(
        "{} {:?} in {:?} at {},{} {}x{}",
        node.role.name(),
        node.name,
        within.name,
        node.bounds.x,
        node.bounds.y,
        node.bounds.width,
        node.bounds.height
    );
    one.is_nameless = node.name.is_empty() && takes_a_name(node);
    one.is_worked = is_worked;
    one.is_reached |= is_focused || within.is_a_focused_list;

    let inner = Within {
        name: if node.name.is_empty() {
            within.name
        } else {
            &node.name
        },
        is_a_focused_list: within.is_a_focused_list
            || matches!(node.role, Role::List | Role::Table)
                && (is_focused
                    || node
                        .children
                        .iter()
                        .any(|child| child.states.has(State::Focused))),
        is_the_title_bar: within.is_the_title_bar || node.role == Role::ToolBar,
    };

    for child in &node.children {
        noted(child, inner, seen);

        if is_a_choice_of_the_focused
            && child.role == Role::RadioButton
            && let Some(choice) = seen.get_mut(&child.id)
        {
            choice.is_reached = true;
        }
    }
}
