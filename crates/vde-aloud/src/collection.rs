use std::collections::HashMap;

use crate::{node::Node, tree::Shown};

const MATCH_ALL: i32 = 1;
const MATCH_ANY: i32 = 2;
const MATCH_NONE: i32 = 3;
const MATCH_EMPTY: i32 = 4;

const SORT_REVERSE_CANONICAL: u32 = 4;
const SORT_REVERSE_FLOW: u32 = 5;
const SORT_REVERSE_TAB: u32 = 6;

const MAX_STATES_WORDS: usize = 8;
const MAX_ROLE_WORDS: usize = 16;
const MAX_ATTRIBUTES: usize = 64;
const MAX_INTERFACES: usize = 32;
const MAX_ATTR_VALUE_BYTES: usize = 1024;
const MAX_MATCHES: usize = 1024;

pub type WireRule = (
    Vec<i32>,
    i32,
    HashMap<String, String>,
    i32,
    Vec<i32>,
    i32,
    Vec<String>,
    i32,
    bool,
);

pub struct Rule {
    states: Vec<u32>,
    state_match: i32,
    attributes: Vec<(String, Vec<String>)>,
    attribute_match: i32,
    roles: Vec<u32>,
    role_match: i32,
    interfaces: Vec<String>,
    interface_match: i32,
    invert: bool,
}

impl Rule {
    pub fn parse(wire: WireRule) -> Option<Self> {
        let (
            states,
            state_match,
            attributes,
            attribute_match,
            roles,
            role_match,
            interfaces,
            interface_match,
            invert,
        ) = wire;

        if states.len() > MAX_STATES_WORDS
            || roles.len() > MAX_ROLE_WORDS
            || attributes.len() > MAX_ATTRIBUTES
            || interfaces.len() > MAX_INTERFACES
        {
            return None;
        }

        for kind in [state_match, attribute_match, role_match, interface_match] {
            if !matches!(kind, 0..=4) {
                return None;
            }
        }

        let mut parsed_attributes = Vec::with_capacity(attributes.len());

        for (key, raw) in attributes {
            if key.len() > MAX_ATTR_VALUE_BYTES || raw.len() > MAX_ATTR_VALUE_BYTES {
                return None;
            }

            let values = split_attribute_values(&raw);

            if values.len() > MAX_ATTRIBUTES {
                return None;
            }

            parsed_attributes.push((key, values));
        }

        for name in &interfaces {
            if name.len() > MAX_ATTR_VALUE_BYTES {
                return None;
            }
        }

        Some(Self {
            states: states.into_iter().map(i32::cast_unsigned).collect(),
            state_match,
            attributes: parsed_attributes,
            attribute_match,
            roles: roles.into_iter().map(i32::cast_unsigned).collect(),
            role_match,
            interfaces,
            interface_match,
            invert,
        })
    }

    pub fn matches(
        &self,
        node: &Node,
        node_attributes: &HashMap<String, String>,
        node_interfaces: &[&'static str],
    ) -> bool {
        let matched = self.matches_states(node)
            && self.matches_roles(node)
            && self.matches_attributes(node_attributes)
            && self.matches_interfaces(node_interfaces);

        if self.invert { !matched } else { matched }
    }

    fn matches_states(&self, node: &Node) -> bool {
        let wanted = bits_in(&self.states);
        let actual = node.states.words();
        let has = |bit: u32| {
            actual
                .get((bit / 32) as usize)
                .is_some_and(|word| word & (1 << (bit % 32)) != 0)
        };

        match self.state_match {
            0 => true,
            MATCH_ALL => wanted.iter().all(|bit| has(*bit)),
            MATCH_ANY => wanted.is_empty() || wanted.iter().any(|bit| has(*bit)),
            MATCH_NONE => wanted.iter().all(|bit| !has(*bit)),

            MATCH_EMPTY => {
                if wanted.is_empty() {
                    actual.iter().all(|word| *word == 0)
                } else {
                    wanted.iter().all(|bit| has(*bit))
                }
            }

            _ => false,
        }
    }

    fn matches_roles(&self, node: &Node) -> bool {
        let wanted = bits_in(&self.roles);
        let role = node.role.number();

        match self.role_match {
            0 => true,
            MATCH_ALL => wanted.is_empty() || (wanted.len() == 1 && wanted[0] == role),
            MATCH_ANY => wanted.is_empty() || wanted.contains(&role),
            MATCH_NONE => !wanted.contains(&role),
            MATCH_EMPTY => wanted.len() == 1 && wanted[0] == role,
            _ => false,
        }
    }

    fn matches_attributes(&self, actual: &HashMap<String, String>) -> bool {
        let has_pair = |key: &str, value: &str| {
            actual
                .get(key)
                .is_some_and(|found| value.is_empty() || found == value)
        };

        match self.attribute_match {
            0 => true,
            MATCH_ALL => self
                .attributes
                .iter()
                .all(|(key, values)| values.iter().all(|value| has_pair(key, value))),

            MATCH_ANY => {
                self.attributes.is_empty()
                    || self
                        .attributes
                        .iter()
                        .any(|(key, values)| values.iter().any(|value| has_pair(key, value)))
            }

            MATCH_NONE => self
                .attributes
                .iter()
                .all(|(key, values)| values.iter().all(|value| !has_pair(key, value))),

            MATCH_EMPTY => {
                if self.attributes.is_empty() {
                    actual.is_empty()
                } else {
                    self.attributes
                        .iter()
                        .all(|(key, values)| values.iter().all(|value| has_pair(key, value)))
                }
            }

            _ => false,
        }
    }

    fn matches_interfaces(&self, actual: &[&'static str]) -> bool {
        let has = |wanted: &str| {
            actual.iter().any(|iface| {
                iface.eq_ignore_ascii_case(wanted)
                    || iface
                        .rsplit('.')
                        .next()
                        .is_some_and(|short| short.eq_ignore_ascii_case(wanted))
            })
        };

        match self.interface_match {
            0 => true,
            MATCH_ALL => self.interfaces.iter().all(|wanted| has(wanted)),
            MATCH_ANY => self.interfaces.is_empty() || self.interfaces.iter().any(|w| has(w)),
            MATCH_NONE => self.interfaces.iter().all(|wanted| !has(wanted)),

            MATCH_EMPTY => {
                if self.interfaces.is_empty() {
                    actual.is_empty()
                } else {
                    self.interfaces.iter().all(|wanted| has(wanted))
                }
            }

            _ => false,
        }
    }
}

pub fn descendants(shown: &Shown, root: u64, traverse: bool) -> Vec<u64> {
    let Some(held) = shown.held.get(&root) else {
        return Vec::new();
    };

    if !traverse {
        return held.children.clone();
    }

    let mut found = Vec::new();
    let mut stack: Vec<u64> = held.children.iter().rev().copied().collect();

    while let Some(id) = stack.pop() {
        if let Some(child) = shown.held.get(&id) {
            found.push(id);
            stack.extend(child.children.iter().rev().copied());
        }
    }

    found
}

pub fn bounded_count(count: i32) -> usize {
    if count <= 0 {
        MAX_MATCHES
    } else {
        usize::try_from(count)
            .unwrap_or(MAX_MATCHES)
            .min(MAX_MATCHES)
    }
}

pub const fn is_reversed(sortby: u32) -> bool {
    matches!(
        sortby,
        SORT_REVERSE_CANONICAL | SORT_REVERSE_FLOW | SORT_REVERSE_TAB
    )
}

fn bits_in(words: &[u32]) -> Vec<u32> {
    let mut bits = Vec::new();

    for (index, &word) in words.iter().enumerate() {
        if word == 0 {
            continue;
        }

        for bit in 0..32_u32 {
            if word & (1 << bit) != 0 {
                bits.push(index as u32 * 32 + bit);
            }
        }
    }

    bits
}

fn split_attribute_values(raw: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut current = String::new();
    let mut escaped = false;

    for ch in raw.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            values.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }

    if escaped {
        current.push('\\');
    }

    values.push(current);
    values
}
