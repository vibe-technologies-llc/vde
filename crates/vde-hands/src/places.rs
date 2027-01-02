use std::{fs, path::Path};

use vde_toolkit::config::{replaced, state_file};

pub type Lies = (u32, u32);

const FILE: &str = "vde/on-screen";

pub fn of(name: &str, usual: Lies) -> Lies {
    state_file(FILE)
        .and_then(|file| fs::read_to_string(file).ok())
        .and_then(|text| found_in(&text, name))
        .unwrap_or(usual)
}

pub fn keep(name: &str, lies: Lies) {
    let Some(file) = state_file(FILE) else {
        return;
    };

    if let Err(error) = kept_in(&file, name, lies) {
        eprintln!("vde-hands: where it lies is forgotten at the next start: {error}");
    }
}

fn kept_in(file: &Path, name: &str, lies: Lies) -> std::io::Result<()> {
    let before = fs::read_to_string(file).unwrap_or_default();

    replaced(file, &with(&before, name, lies))
}

fn with(text: &str, name: &str, (across, down): Lies) -> String {
    text.lines()
        .filter(|line| line.split_whitespace().next() != Some(name))
        .map(|line| format!("{line}\n"))
        .chain([format!("{name} {across} {down}\n")])
        .collect()
}

fn found_in(text: &str, name: &str) -> Option<Lies> {
    const THOUSAND: u32 = 1000;

    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();

        (parts.next()? == name).then_some(())?;

        let share = |part: &str| part.parse::<u32>().ok().filter(|share| *share <= THOUSAND);

        Some((share(parts.next()?)?, share(parts.next()?)?))
    })
}

#[cfg(test)]
mod tests {
    use super::{found_in, with};

    #[test]
    fn each_is_kept_where_it_was_put_last() {
        let text = with("", "keyboard", (500, 1000));
        let text = with(&text, "clicks", (1000, 0));
        let text = with(&text, "keyboard", (20, 30));

        assert_eq!(found_in(&text, "keyboard"), Some((20, 30)));
        assert_eq!(found_in(&text, "clicks"), Some((1000, 0)));
        assert_eq!(found_in(&text, "another"), None);
        assert_eq!(found_in("keyboard 5000 1", "keyboard"), None);
        assert_eq!(found_in("keyboard", "keyboard"), None);
    }
}
