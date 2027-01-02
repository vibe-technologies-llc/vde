use std::{cmp::Reverse, ffi::OsString};

use crate::{
    count::Node,
    rings::{BETWEEN_NAMES, Trail},
};

const MOST_FOUND: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub trail: Trail,
    pub shown: String,
    pub lies_in: String,
    pub bytes: u64,
    pub is_folder: bool,
    pub tone: usize,
}

struct Seeking<'a> {
    sought: String,
    names: Vec<&'a Node>,
    found: Vec<(Vec<&'a Node>, usize)>,
}

impl<'a> Seeking<'a> {
    fn walks(&mut self, node: &'a Node, tone: Option<usize>) {
        for child in &node.children {
            let tone = tone.unwrap_or(child.rank);

            self.names.push(child);

            if child.shown.to_lowercase().contains(&self.sought) {
                self.found.push((self.names.clone(), tone));
            }

            self.walks(child, Some(tone));
            self.names.pop();
        }
    }
}

pub fn found_in(folder: &Node, from: &[OsString], name: &str, sought: &str) -> Vec<Found> {
    let sought = sought.trim().to_lowercase();

    if sought.is_empty() {
        return Vec::new();
    }

    let mut seeking = Seeking {
        sought,
        names: Vec::new(),
        found: Vec::new(),
    };

    seeking.walks(folder, None);
    seeking
        .found
        .sort_by_key(|(names, _)| Reverse(names.last().map_or(0, |node| node.bytes)));
    seeking
        .found
        .iter()
        .take(MOST_FOUND)
        .filter_map(|(names, tone)| {
            let (node, above) = names.split_last()?;
            let lies_in = if above.is_empty() {
                name.to_owned()
            } else {
                above
                    .iter()
                    .map(|node| node.shown.as_str())
                    .collect::<Vec<_>>()
                    .join(BETWEEN_NAMES)
            };

            Some(Found {
                trail: from
                    .iter()
                    .cloned()
                    .chain(names.iter().map(|node| node.name.clone()))
                    .collect(),
                shown: node.shown.clone(),
                lies_in,
                bytes: node.bytes,
                is_folder: node.is_folder,
                tone: *tone,
            })
        })
        .collect()
}
