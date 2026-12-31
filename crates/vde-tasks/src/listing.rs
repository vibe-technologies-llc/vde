use std::collections::HashMap;

use vde_load::{Process, Who};

use crate::naming::called;

pub fn listed<'a>(
    processes: impl Iterator<Item = &'a Process>,
    ranks: &HashMap<Who, usize>,
    sought: &str,
) -> Vec<&'a Process> {
    let sought = sought.trim().to_lowercase();
    let mut found: Vec<&Process> = processes
        .filter(|process| sought.is_empty() || is_found_by(process, &sought))
        .collect();

    found.sort_by_key(|process| {
        (
            ranks.get(&process.who).copied().unwrap_or(usize::MAX),
            process.who,
        )
    });
    found
}

fn is_found_by(process: &Process, sought: &str) -> bool {
    called(process).to_lowercase().contains(sought)
        || process.who.pid.to_string().starts_with(sought)
        || process
            .command
            .iter()
            .any(|word| word.to_lowercase().contains(sought))
}
