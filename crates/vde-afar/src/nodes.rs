use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use rustix::io::Errno;
use vde_sftp::Answer;

use crate::served::TOP;

#[derive(Debug)]
struct Node {
    path: Option<PathBuf>,
    looked_up: u64,
}

#[derive(Debug)]
pub struct Nodes {
    nodes: HashMap<u64, Node>,
    numbers: HashMap<PathBuf, u64>,
    last: u64,
}

impl Default for Nodes {
    fn default() -> Self {
        let top = Node {
            path: Some(PathBuf::new()),
            looked_up: 1,
        };

        Self {
            nodes: HashMap::from([(TOP, top)]),
            numbers: HashMap::from([(PathBuf::new(), TOP)]),
            last: TOP,
        }
    }
}

impl Nodes {
    pub fn path_of(&self, number: u64) -> Answer<PathBuf> {
        self.nodes
            .get(&number)
            .ok_or(Errno::STALE)?
            .path
            .clone()
            .ok_or(Errno::NOENT)
    }

    pub fn number_of(&self, path: &Path) -> Option<u64> {
        self.numbers.get(path).copied()
    }

    pub fn looked_up(&mut self, path: PathBuf) -> u64 {
        if let Some(number) = self.number_of(&path) {
            if let Some(node) = self.nodes.get_mut(&number) {
                node.looked_up += 1;
            }

            return number;
        }

        self.last += 1;

        let node = Node {
            path: Some(path.clone()),
            looked_up: 1,
        };

        self.nodes.insert(self.last, node);
        self.numbers.insert(path, self.last);
        self.last
    }

    pub fn forgets(&mut self, number: u64, times: u64) {
        let Some(node) = self.nodes.get_mut(&number) else {
            return;
        };

        node.looked_up = node.looked_up.saturating_sub(times);

        if node.looked_up > 0 || number == TOP {
            return;
        }

        if let Some(path) = self.nodes.remove(&number).and_then(|node| node.path) {
            self.numbers.remove(&path);
        }
    }

    pub fn is_gone(&mut self, path: &Path) {
        if let Some(node) = self
            .numbers
            .remove(path)
            .and_then(|number| self.nodes.get_mut(&number))
        {
            node.path = None;
        }
    }

    pub fn is_renamed(&mut self, from: &Path, to: &Path) {
        self.is_gone(to);

        let moved: Vec<(PathBuf, u64)> = self
            .numbers
            .iter()
            .filter(|(path, _)| path.starts_with(from))
            .map(|(path, number)| (path.clone(), *number))
            .collect();

        for (path, number) in moved {
            let Ok(below) = path.strip_prefix(from) else {
                continue;
            };
            let now = if below == Path::new("") {
                to.to_path_buf()
            } else {
                to.join(below)
            };

            self.numbers.remove(&path);
            self.numbers.insert(now.clone(), number);

            if let Some(node) = self.nodes.get_mut(&number) {
                node.path = Some(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use rustix::io::Errno;

    use super::Nodes;

    #[test]
    fn a_file_keeps_its_number_until_it_is_forgotten_as_often_as_it_was_looked_up() {
        let mut nodes = Nodes::default();

        let number = nodes.looked_up(PathBuf::from("a"));

        assert_eq!(nodes.looked_up(PathBuf::from("a")), number);

        nodes.forgets(number, 1);

        assert_eq!(nodes.path_of(number), Ok(PathBuf::from("a")));

        nodes.forgets(number, 1);

        assert_eq!(nodes.path_of(number), Err(Errno::STALE));
        assert_ne!(nodes.looked_up(PathBuf::from("a")), number);
    }

    #[test]
    fn all_below_a_folder_moves_with_it_and_what_was_in_the_way_is_gone() {
        let mut nodes = Nodes::default();

        let [folder, below, beside, replaced] =
            ["a", "a/b/c", "ab", "d"].map(|path| nodes.looked_up(PathBuf::from(path)));

        nodes.is_renamed(Path::new("a"), Path::new("d"));

        assert_eq!(nodes.path_of(folder), Ok(PathBuf::from("d")));
        assert_eq!(nodes.path_of(below), Ok(PathBuf::from("d/b/c")));
        assert_eq!(nodes.path_of(beside), Ok(PathBuf::from("ab")));
        assert_eq!(nodes.path_of(replaced), Err(Errno::NOENT));
        assert_eq!(nodes.number_of(Path::new("d")), Some(folder));
        assert_eq!(nodes.number_of(Path::new("a")), None);
    }
}
