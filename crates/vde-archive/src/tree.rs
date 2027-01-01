use std::{
    cmp::Ordering as Order,
    collections::HashMap,
    ffi::OsString,
    path::{Component, Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use vde_packing::{Listed, Sort};

pub type Kinded = (Listed, Arc<str>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Name,
    Folder,
    Size,
    Packed,
    Changed,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: usize,
    pub name: String,
    pub folded: String,
    pub path: PathBuf,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub sort: Sort,
    pub kind: Arc<str>,
    pub is_folder: bool,
    pub is_locked: bool,
    pub size: u64,
    pub packed: u64,
    pub changed: Option<i64>,
    pub changed_inside: Option<i64>,
    pub file_count: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub file_count: u64,
    pub unpacked_bytes: u64,
    pub has_locked_entries: bool,
    pub has_packed_sizes: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ArchiveTree {
    pub nodes: Arc<Vec<Arc<Node>>>,
    pub roots: Vec<usize>,
    pub shown: Rc<Vec<usize>>,
    pub sort_by: SortBy,
    pub is_falling: bool,
    pub summary: Summary,
    lookup: HashMap<(Option<usize>, OsString), usize>,
    shown_nodes: usize,
}

pub struct Arranging {
    nodes: Arc<Vec<Arc<Node>>>,
    among: Option<Vec<usize>>,
    sort_by: SortBy,
    is_falling: bool,
    query: String,
}

impl Node {
    pub fn last_changed(&self) -> Option<i64> {
        self.changed.or(self.changed_inside)
    }

    pub fn lies_in(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new(""))
    }
}

impl ArchiveTree {
    pub fn clear(&mut self) {
        *self = Self {
            sort_by: self.sort_by,
            is_falling: self.is_falling,
            ..Self::default()
        };
    }

    pub fn insert_batch(&mut self, batch: Vec<Kinded>) {
        for (entry, kind) in batch {
            self.insert_entry(&entry, &kind);
        }
    }

    pub fn set_sort(&mut self, by: SortBy) {
        if self.sort_by == by {
            self.is_falling = !self.is_falling;
        } else {
            self.sort_by = by;
            self.is_falling = !matches!(by, SortBy::Name | SortBy::Folder);
        }
    }

    pub fn is_worth_showing_anew(&self) -> bool {
        self.nodes.len() >= self.shown_nodes.saturating_mul(2).max(1)
    }

    pub fn id_of(&self, path: &Path) -> Option<usize> {
        path.components().try_fold(None, |parent, part| {
            let key = (parent, part.as_os_str().to_os_string());

            self.lookup.get(&key).copied().map(Some)
        })?
    }

    pub fn is_a_folder(&self, path: &Path) -> bool {
        path.as_os_str().is_empty() || self.id_of(path).is_some_and(|id| self.nodes[id].is_folder)
    }

    pub fn within(&self, folder: &Path) -> &[usize] {
        if folder.as_os_str().is_empty() {
            return &self.roots;
        }

        self.id_of(folder)
            .map_or(&[], |id| self.nodes[id].children.as_slice())
    }

    pub fn size_within(&self, folder: &Path) -> u64 {
        if folder.as_os_str().is_empty() {
            return self.summary.unpacked_bytes;
        }

        self.id_of(folder).map_or(0, |id| self.nodes[id].size)
    }

    pub fn at(&self, place: usize) -> Option<&Arc<Node>> {
        self.nodes.get(*self.shown.get(place)?)
    }

    pub fn place_of(&self, path: &Path) -> Option<usize> {
        let id = self.id_of(path)?;

        self.shown.iter().position(|shown| *shown == id)
    }

    pub fn smallest_locked(&self) -> Option<&Arc<Node>> {
        self.nodes
            .iter()
            .filter(|node| node.is_locked && node.sort == Sort::File)
            .min_by_key(|node| node.size)
    }

    pub fn arranging(&mut self, folder: &Path, query: &str) -> Arranging {
        let query = query.trim().to_lowercase();

        self.shown_nodes = self.nodes.len();

        Arranging {
            nodes: Arc::clone(&self.nodes),
            among: query.is_empty().then(|| self.within(folder).to_vec()),
            sort_by: self.sort_by,
            is_falling: self.is_falling,
            query,
        }
    }

    fn insert_entry(&mut self, entry: &Listed, kind: &Arc<str>) {
        let parts: Vec<&std::ffi::OsStr> = entry
            .name
            .components()
            .filter_map(|part| match part {
                Component::Normal(part) => Some(part),
                _ => None,
            })
            .collect();

        let is_folder = entry.sort == Sort::Folder;
        let mut parent: Option<usize> = None;
        let mut built = PathBuf::new();

        self.summary.has_packed_sizes |= entry.packed_size.is_some() && !is_folder;

        for (index, part) in parts.iter().enumerate() {
            built.push(part);

            let is_last = index + 1 == parts.len();
            let key = (parent, part.to_os_string());

            if let Some(&existing) = self.lookup.get(&key) {
                if !is_last || is_folder {
                    self.becomes_a_folder(existing);
                }

                if is_last {
                    self.is_listed_again(existing, entry);
                }

                parent = Some(existing);
                continue;
            }

            let sort = if is_last { entry.sort } else { Sort::Folder };
            let node_is_folder = sort == Sort::Folder;
            let name = part.to_string_lossy().into_owned();
            let id = self.nodes.len();

            Arc::make_mut(&mut self.nodes).push(Arc::new(Node {
                id,
                folded: name.to_lowercase(),
                name,
                path: built.clone(),
                parent,
                children: Vec::new(),
                sort,
                kind: if node_is_folder {
                    Arc::from(vde_programs::FOLDER)
                } else {
                    Arc::clone(kind)
                },
                is_folder: node_is_folder,
                is_locked: is_last && entry.is_locked,
                size: if node_is_folder { 0 } else { entry.size },
                packed: if node_is_folder {
                    0
                } else {
                    entry.packed_size.unwrap_or_default()
                },
                changed: is_last.then_some(entry.changed).flatten(),
                changed_inside: None,
                file_count: u64::from(!node_is_folder),
            }));
            self.lookup.insert(key, id);

            if let Some(above) = parent {
                self.node_mut(above).children.push(id);
            } else {
                self.roots.push(id);
            }

            if !node_is_folder {
                self.count_in(id);
            }

            parent = Some(id);
        }
    }

    fn becomes_a_folder(&mut self, id: usize) {
        if self.nodes[id].is_folder {
            return;
        }

        self.count_out(id);

        let node = self.node_mut(id);

        node.sort = Sort::Folder;
        node.is_folder = true;
        node.kind = Arc::from(vde_programs::FOLDER);
        node.size = 0;
        node.packed = 0;
        node.file_count = 0;
    }

    fn is_listed_again(&mut self, id: usize, entry: &Listed) {
        let is_unpacked_instead = match self.nodes[id].sort {
            Sort::Folder => false,
            Sort::File => entry.sort == Sort::File,
            Sort::Link => matches!(entry.sort, Sort::File | Sort::Link),
            Sort::Other => true,
        };

        if is_unpacked_instead {
            self.count_out(id);

            let node = self.node_mut(id);

            node.sort = entry.sort;
            node.size = entry.size;
            node.packed = entry.packed_size.unwrap_or_default();
            self.count_in(id);
        }

        let is_still_a_folder = self.nodes[id].is_folder && entry.sort == Sort::Folder;
        let node = self.node_mut(id);

        node.is_locked |= entry.is_locked;

        if is_unpacked_instead || is_still_a_folder {
            node.changed = entry.changed;
        }

        self.summary.has_locked_entries |= entry.is_locked && entry.sort != Sort::Folder;
    }

    fn count_in(&mut self, id: usize) {
        let node = &self.nodes[id];
        let (size, packed, changed, parent) = (node.size, node.packed, node.changed, node.parent);

        self.summary.file_count += 1;
        self.summary.unpacked_bytes = self.summary.unpacked_bytes.saturating_add(size);
        self.summary.has_locked_entries |= node.is_locked;

        self.tell_those_above(parent, |above| {
            above.size = above.size.saturating_add(size);
            above.packed = above.packed.saturating_add(packed);
            above.changed_inside = above.changed_inside.max(changed);
            above.file_count += 1;
        });
    }

    fn count_out(&mut self, id: usize) {
        let node = &self.nodes[id];
        let (size, packed, parent) = (node.size, node.packed, node.parent);

        self.summary.file_count -= 1;
        self.summary.unpacked_bytes = self.summary.unpacked_bytes.saturating_sub(size);

        self.tell_those_above(parent, |above| {
            above.size = above.size.saturating_sub(size);
            above.packed = above.packed.saturating_sub(packed);
            above.file_count -= 1;
        });
    }

    fn tell_those_above(&mut self, mut above: Option<usize>, tell: impl Fn(&mut Node)) {
        while let Some(id) = above {
            let node = self.node_mut(id);

            tell(node);
            above = node.parent;
        }
    }

    fn node_mut(&mut self, id: usize) -> &mut Node {
        Arc::make_mut(&mut Arc::make_mut(&mut self.nodes)[id])
    }
}

impl Arranging {
    pub fn count(&self) -> usize {
        self.among.as_ref().map_or(self.nodes.len(), Vec::len)
    }

    pub fn rows(self, stop: &AtomicBool) -> Option<Vec<usize>> {
        let mut rows = match self.among {
            Some(ref among) => among.clone(),

            None => self
                .nodes
                .iter()
                .take_while(|_| goes_on(stop).is_some())
                .filter(|node| node.folded.contains(&self.query))
                .map(|node| node.id)
                .collect(),
        };

        goes_on(stop)?;
        rows.sort_by(|left, right| self.order(&self.nodes[*left], &self.nodes[*right]));
        goes_on(stop)?;
        Some(rows)
    }

    fn order(&self, left: &Node, right: &Node) -> Order {
        let by_name = || {
            left.folded
                .cmp(&right.folded)
                .then_with(|| left.name.cmp(&right.name))
        };
        let order = match self.sort_by {
            SortBy::Name => Order::Equal,
            SortBy::Folder => left.lies_in().cmp(right.lies_in()),
            SortBy::Size => left.size.cmp(&right.size),
            SortBy::Packed => left.packed.cmp(&right.packed),
            SortBy::Changed => left.last_changed().cmp(&right.last_changed()),
        };

        let order = order.then_with(by_name);

        right
            .is_folder
            .cmp(&left.is_folder)
            .then(if self.is_falling {
                order.reverse()
            } else {
                order
            })
    }
}

fn goes_on(stop: &AtomicBool) -> Option<()> {
    (!stop.load(Ordering::Relaxed)).then_some(())
}

pub fn is_text_previewable(name: &str) -> bool {
    const TEXT_EXTS: [&str; 25] = [
        "txt", "md", "rs", "c", "h", "cpp", "hpp", "js", "ts", "json", "toml", "yaml", "yml",
        "xml", "html", "css", "sh", "bash", "zsh", "fish", "py", "pl", "rb", "csv", "desktop",
    ];

    extension_of(name).is_some_and(|ext| TEXT_EXTS.contains(&ext.as_str()))
}

pub fn is_photo_previewable(name: &str) -> bool {
    const IMAGE_EXTS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "svg"];

    extension_of(name).is_some_and(|ext| IMAGE_EXTS.contains(&ext.as_str()))
}

pub fn is_hardly_packed(name: &str) -> bool {
    const PACKED_ALREADY: [&str; 25] = [
        "jpg", "jpeg", "png", "webp", "gif", "avif", "heic", "mp4", "mkv", "webm", "mov", "avi",
        "m4v", "ogv", "wmv", "zip", "7z", "gz", "xz", "zst", "bz2", "tgz", "rar", "mp3", "flac",
    ];

    extension_of(name).is_some_and(|ext| PACKED_ALREADY.contains(&ext.as_str()))
}

fn extension_of(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
}
