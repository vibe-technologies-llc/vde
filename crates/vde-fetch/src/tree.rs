use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

use vde_toolkit::Ticked;
use vde_work::name_of;

use crate::fetches::Held;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub path: PathBuf,
    pub depth: usize,
    pub parent: Option<usize>,
    pub is_folder: bool,
    pub size: u64,
    held: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    order: Vec<usize>,
}

impl Tree {
    pub fn of(files: &[Held]) -> Self {
        let mut order: Vec<usize> = (0..files.len())
            .filter(|at| !files[*at].is_padding)
            .collect();

        order.sort_by(|one, other| in_order(&files[*one].path).cmp(&in_order(&files[*other].path)));

        let mut nodes: Vec<Node> = Vec::new();
        let mut above: Vec<usize> = Vec::new();

        for (place, file) in order.iter().map(|at| &files[*at]).enumerate() {
            while above
                .last()
                .is_some_and(|folder| !file.path.starts_with(&nodes[*folder].path))
            {
                above.pop();
            }

            let known = above
                .last()
                .map_or(Path::new(""), |folder| nodes[*folder].path.as_path());
            let mut folders: Vec<PathBuf> = file
                .path
                .ancestors()
                .skip(1)
                .take_while(|folder| *folder != known && !folder.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .collect();

            folders.reverse();

            for folder in folders {
                nodes.push(Node {
                    name: name_of(&folder),
                    path: folder,
                    depth: above.len(),
                    parent: above.last().copied(),
                    is_folder: true,
                    size: 0,
                    held: place..place,
                });
                above.push(nodes.len() - 1);
            }

            for folder in &above {
                let folder = &mut nodes[*folder];

                folder.size += file.size;
                folder.held.end = place + 1;
            }

            nodes.push(Node {
                name: name_of(&file.path),
                path: file.path.clone(),
                depth: above.len(),
                parent: above.last().copied(),
                is_folder: false,
                size: file.size,
                held: place..place + 1,
            });
        }

        Self { nodes, order }
    }

    pub fn shown(&self, unfolded: &HashSet<PathBuf>) -> Vec<usize> {
        let mut is_open = vec![false; self.nodes.len()];

        for (at, node) in self.nodes.iter().enumerate() {
            is_open[at] = node.parent.is_none_or(|parent| {
                is_open[parent] && unfolded.contains(&self.nodes[parent].path)
            });
        }

        (0..self.nodes.len()).filter(|at| is_open[*at]).collect()
    }

    pub fn folders_at_the_top(&self) -> HashSet<PathBuf> {
        self.nodes
            .iter()
            .filter(|node| node.is_folder && node.depth == 0)
            .map(|node| node.path.clone())
            .collect()
    }

    pub fn done_of(&self, node: &Node, files: &[Held]) -> u64 {
        self.files_of(node)
            .map(|at| &files[at])
            .filter(|file| file.is_wanted)
            .map(|file| file.done)
            .sum()
    }

    pub fn ticked(&self, node: &Node, files: &[Held]) -> Ticked {
        let wanted = self
            .files_of(node)
            .filter(|at| files[*at].is_wanted)
            .count();

        if wanted == 0 {
            Ticked::No
        } else if wanted == node.held.len() {
            Ticked::Yes
        } else {
            Ticked::Partly
        }
    }

    pub fn wanted_of(&self, node: &Node, files: &[Held]) -> u64 {
        self.files_of(node)
            .map(|at| &files[at])
            .filter(|file| file.is_wanted)
            .map(|file| file.size)
            .sum()
    }

    pub fn turns(&self, (at, together): (usize, &[usize]), files: &mut [Held]) {
        let Some(node) = self.nodes.get(at) else {
            return;
        };
        let is_wanted = self.ticked(node, files) != Ticked::Yes;

        for node in together.iter().filter_map(|at| self.nodes.get(*at)) {
            for at in self.files_of(node) {
                files[at].is_wanted = is_wanted;
            }
        }
    }

    fn files_of(&self, node: &Node) -> impl Iterator<Item = usize> {
        self.order[node.held.clone()].iter().copied()
    }
}

pub fn wanted_in(files: &[Held]) -> u64 {
    files
        .iter()
        .filter(|file| file.is_wanted && !file.is_padding)
        .map(|file| file.size)
        .sum()
}

fn in_order(path: &Path) -> Vec<(bool, String)> {
    let count = path.components().count();

    path.components()
        .enumerate()
        .map(|(at, part)| {
            let name = part.as_os_str().to_string_lossy().to_lowercase();

            (at + 1 == count, name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, path::PathBuf};

    use vde_toolkit::Ticked;

    use super::{Tree, wanted_in};
    use crate::fetches::Held;

    fn held(path: &str, size: u64) -> Held {
        Held {
            path: PathBuf::from(path),
            size,
            done: 0,
            is_wanted: true,
            is_padding: false,
        }
    }

    fn atlas() -> Vec<Held> {
        vec![
            held("Read me first.pdf", 4),
            held("Maps/North/coast.png", 20),
            held("Films/Across the strait.mp4", 90),
            held("Maps/south.png", 30),
            held("Films/Harbours.mp4", 70),
        ]
    }

    #[test]
    fn folders_come_before_files_and_what_is_in_them_shows_once_they_are_unfolded() {
        let tree = Tree::of(&atlas());
        let names = |unfolded: &[&str]| -> Vec<String> {
            let unfolded: HashSet<PathBuf> = unfolded.iter().map(PathBuf::from).collect();

            tree.shown(&unfolded)
                .into_iter()
                .map(|at| tree.nodes[at].name.clone())
                .collect()
        };

        assert_eq!(names(&[]), ["Films", "Maps", "Read me first.pdf"]);
        assert_eq!(
            names(&["Maps"]),
            ["Films", "Maps", "North", "south.png", "Read me first.pdf"]
        );
        assert_eq!(names(&["Maps/North"]), names(&[]));
    }

    #[test]
    fn a_folder_is_as_large_as_what_it_holds_and_partly_ticked_once_one_file_is_not() {
        let mut files = atlas();

        let tree = Tree::of(&files);
        let at = |name: &str| {
            tree.nodes
                .iter()
                .position(|node| node.name == name)
                .unwrap()
        };

        let films = &tree.nodes[at("Films")];

        assert_eq!(films.size, 160);
        assert_eq!(tree.ticked(films, &files), Ticked::Yes);

        tree.turns((at("Harbours.mp4"), &[at("Harbours.mp4")]), &mut files);

        assert_eq!(tree.ticked(films, &files), Ticked::Partly);
        assert_eq!(tree.wanted_of(films, &files), 90);
        assert_eq!(wanted_in(&files), 144);

        tree.turns((at("Films"), &[at("Films")]), &mut files);

        assert_eq!(tree.ticked(films, &files), Ticked::Yes);

        tree.turns((at("Films"), &[at("Films")]), &mut files);

        assert_eq!(tree.ticked(films, &files), Ticked::No);
    }
}
