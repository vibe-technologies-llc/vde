use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Component, Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use vde_packing::{Listed, Sort};
use vde_toolkit::Ticked;

const LOOSE_THRESHOLD: usize = 50;
const GROWTH_RATIO: u64 = 20;
const GROWTH_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Name,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Folder,
    Photo,
    Film,
    Music,
    Document,
    Code,
    Archive,
    Program,
    Other,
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
    pub is_folder: bool,
    pub is_program: bool,
    pub is_locked: bool,
    pub kind: FileKind,
    pub size: u64,
    pub changed: Option<i64>,
    pub file_count: u64,
    pub expanded: bool,
    pub tick: Ticked,
}

#[derive(Clone, Debug)]
pub struct VisibleRow {
    pub node_id: usize,
    pub depth: usize,
    pub parent: Option<usize>,
    pub parent_label: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub file_count: u64,
    pub unpacked_bytes: u64,
    pub photos: u64,
    pub films: u64,
    pub music: u64,
    pub documents: u64,
    pub other: u64,
    pub program_names: Vec<String>,
    pub photo_paths: Vec<PathBuf>,
    pub has_locked_entries: bool,
    pub top_items: usize,
    pub single_top_folder: Option<String>,
    pub single_top_file: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Warnings {
    pub loose_count: Option<u64>,
    pub growth_times: Option<u64>,
    pub programs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ArchiveTree {
    pub nodes: Arc<Vec<Arc<Node>>>,
    pub roots: Vec<usize>,
    pub visible: Rc<Vec<VisibleRow>>,
    pub sort_by: SortBy,
    pub descending: bool,
    pub summary: Summary,
    lookup: HashMap<(Option<usize>, OsString), usize>,
    shown_nodes: usize,
}

pub struct Arranging {
    nodes: Arc<Vec<Arc<Node>>>,
    roots: Vec<usize>,
    sort_by: SortBy,
    descending: bool,
    query: String,
}

impl Default for ArchiveTree {
    fn default() -> Self {
        Self::new()
    }
}

impl Warnings {
    pub fn is_empty(&self) -> bool {
        self.loose_count.is_none() && self.growth_times.is_none() && self.programs.is_empty()
    }
}

impl Summary {
    fn count_of(&mut self, kind: FileKind) -> &mut u64 {
        match kind {
            FileKind::Photo => &mut self.photos,
            FileKind::Film => &mut self.films,
            FileKind::Music => &mut self.music,
            FileKind::Document => &mut self.documents,
            _ => &mut self.other,
        }
    }
}

impl ArchiveTree {
    pub fn new() -> Self {
        Self {
            nodes: Arc::default(),
            roots: Vec::new(),
            visible: Rc::default(),
            sort_by: SortBy::Name,
            descending: false,
            summary: Summary::default(),
            lookup: HashMap::new(),
            shown_nodes: 0,
        }
    }

    pub fn clear(&mut self) {
        self.nodes = Arc::default();
        self.roots.clear();
        self.visible = Rc::default();
        self.summary = Summary::default();
        self.lookup.clear();
        self.shown_nodes = 0;
    }

    pub fn insert_batch(&mut self, batch: Vec<Listed>) {
        for entry in batch {
            self.insert_entry(entry);
        }

        self.refresh_top_summary();
    }

    pub fn set_sort(&mut self, by: SortBy) {
        if self.sort_by == by {
            self.descending = !self.descending;
        } else {
            self.sort_by = by;
            self.descending = by == SortBy::Size;
        }
    }

    pub fn is_worth_showing_anew(&self) -> bool {
        self.nodes.len() >= self.shown_nodes.saturating_mul(2).max(1)
    }

    pub fn arranging(&mut self, query: &str) -> Arranging {
        self.shown_nodes = self.nodes.len();

        Arranging {
            nodes: Arc::clone(&self.nodes),
            roots: self.roots.clone(),
            sort_by: self.sort_by,
            descending: self.descending,
            query: query.trim().to_lowercase(),
        }
    }

    #[cfg(test)]
    pub fn rebuild_visible(&mut self, query: &str) {
        if let Some(rows) = self.arranging(query).rows(&AtomicBool::new(false)) {
            self.visible = Rc::new(rows);
        }
    }

    pub fn expand_first_level(&mut self) {
        if self.roots.len() == 1 {
            let root = self.roots[0];

            if self.nodes[root].is_folder {
                self.node_mut(root).expanded = true;
            }
        }
    }

    pub fn toggle_expand(&mut self, node_id: usize) -> bool {
        let Some(node) = self.nodes.get(node_id) else {
            return false;
        };

        if !node.is_folder {
            return false;
        }

        let expanded = !node.expanded;

        self.node_mut(node_id).expanded = expanded;
        true
    }

    pub fn toggle_tick(&mut self, node_id: usize) {
        let Some(current) = self.nodes.get(node_id).map(|node| node.tick) else {
            return;
        };
        let target = if current == Ticked::Yes {
            Ticked::No
        } else {
            Ticked::Yes
        };

        self.set_subtree_tick(node_id, target);
        self.refresh_ancestors_tick(self.nodes[node_id].parent);
    }

    pub fn tick_all_toggle(&mut self) {
        let all_ticked = !self.roots.is_empty()
            && self
                .roots
                .iter()
                .all(|id| self.nodes[*id].tick == Ticked::Yes);
        let target = if all_ticked { Ticked::No } else { Ticked::Yes };

        self.tick_every_node(target);
    }

    pub fn untick_all(&mut self) {
        self.tick_every_node(Ticked::No);
    }

    pub fn chosen_summary(&self) -> (u64, u64) {
        let mut count = 0_u64;
        let mut bytes = 0_u64;

        for node in self.nodes.iter() {
            if !node.is_folder && node.tick == Ticked::Yes {
                count += 1;
                bytes = bytes.saturating_add(node.size);
            }
        }

        (count, bytes)
    }

    pub fn bytes_within(&self, chosen: &HashSet<PathBuf>) -> u64 {
        self.nodes
            .iter()
            .filter(|node| !node.is_folder)
            .filter(|node| node.path.ancestors().any(|above| chosen.contains(above)))
            .fold(0, |sum, node| sum.saturating_add(node.size))
    }

    pub fn chosen_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let mut stack: Vec<usize> = self.roots.iter().copied().rev().collect();

        while let Some(id) = stack.pop() {
            let node = &self.nodes[id];

            match node.tick {
                Ticked::Yes => paths.push(node.path.clone()),

                Ticked::Partly => {
                    for child in node.children.iter().rev() {
                        stack.push(*child);
                    }
                }

                Ticked::No => {}
            }
        }

        paths
    }

    pub fn warnings(&self, archive_bytes: u64) -> Warnings {
        let loose_count = (self.summary.top_items > LOOSE_THRESHOLD)
            .then_some(self.summary.file_count.max(self.summary.top_items as u64));
        let growth_times = (self.summary.unpacked_bytes > GROWTH_BYTES && archive_bytes > 0)
            .then(|| self.summary.unpacked_bytes / archive_bytes)
            .filter(|times| *times > GROWTH_RATIO);

        Warnings {
            loose_count,
            growth_times,
            programs: self.summary.program_names.clone(),
        }
    }

    fn insert_entry(&mut self, entry: Listed) {
        let parts: Vec<&std::ffi::OsStr> = entry
            .name
            .components()
            .filter_map(|part| match part {
                Component::Normal(part) => Some(part),
                _ => None,
            })
            .collect();

        if parts.is_empty() {
            return;
        }

        let is_folder = entry.sort == Sort::Folder;
        let mut parent: Option<usize> = None;
        let mut built = PathBuf::new();

        for (index, part) in parts.iter().enumerate() {
            built.push(part);

            let is_last = index + 1 == parts.len();
            let key = (parent, part.to_os_string());
            let part = part.to_string_lossy().into_owned();

            if let Some(&existing) = self.lookup.get(&key) {
                if !is_last || is_folder {
                    self.becomes_a_folder(existing);
                }

                if is_last {
                    self.is_listed_again(existing, &entry);
                }

                parent = Some(existing);
                continue;
            }

            let sort = if is_last { entry.sort } else { Sort::Folder };
            let node_is_folder = sort == Sort::Folder;
            let is_program = !node_is_folder && is_program_name(&part, entry.runs);
            let id = self.nodes.len();

            Arc::make_mut(&mut self.nodes).push(Arc::new(Node {
                id,
                folded: part.to_lowercase(),
                path: built.clone(),
                parent,
                children: Vec::new(),
                sort,
                is_folder: node_is_folder,
                is_program,
                is_locked: is_last && entry.is_locked,
                kind: kind_of(&part, node_is_folder, is_program),
                size: if node_is_folder { 0 } else { entry.size },
                changed: is_last.then_some(entry.changed).flatten(),
                file_count: u64::from(!node_is_folder),
                expanded: false,
                tick: Ticked::No,
                name: part,
            }));
            self.lookup.insert(key, id);

            if let Some(above) = parent {
                self.node_mut(above).children.push(id);
            } else {
                self.roots.push(id);
            }

            if !node_is_folder {
                self.count_in(id);

                if is_program {
                    self.names_a_program(id);
                }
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
        node.is_program = false;
        node.kind = FileKind::Folder;
        node.size = 0;
        node.file_count = 0;
    }

    fn is_listed_again(&mut self, id: usize, entry: &Listed) {
        let known = &self.nodes[id];
        let was_a_program = known.is_program;
        let is_unpacked_instead = match known.sort {
            Sort::Folder => false,
            Sort::File => entry.sort == Sort::File,
            Sort::Link => matches!(entry.sort, Sort::File | Sort::Link),
            Sort::Other => true,
        };

        if is_unpacked_instead {
            let is_program = was_a_program || is_program_name(&known.name, entry.runs);
            let kind = kind_of(&known.name, false, is_program);

            self.count_out(id);

            let node = self.node_mut(id);

            node.sort = entry.sort;
            node.is_program = is_program;
            node.kind = kind;
            node.size = entry.size;
            self.count_in(id);

            if is_program && !was_a_program {
                self.names_a_program(id);
            }
        }

        let is_still_a_folder = self.nodes[id].is_folder && entry.sort == Sort::Folder;
        let node = self.node_mut(id);

        node.is_locked |= entry.is_locked;

        if is_unpacked_instead || is_still_a_folder {
            node.changed = entry.changed;
        }

        self.summary.has_locked_entries |= entry.is_locked && entry.sort != Sort::Folder;
    }

    fn names_a_program(&mut self, id: usize) {
        self.summary.program_names.push(self.nodes[id].name.clone());
    }

    fn count_in(&mut self, id: usize) {
        const MOST_PHOTOS: usize = 4;

        let node = &self.nodes[id];
        let (kind, size, parent) = (node.kind, node.size, node.parent);

        self.summary.file_count += 1;
        self.summary.unpacked_bytes = self.summary.unpacked_bytes.saturating_add(size);
        self.summary.has_locked_entries |= node.is_locked;
        *self.summary.count_of(kind) += 1;

        if kind == FileKind::Photo && self.summary.photo_paths.len() < MOST_PHOTOS {
            self.summary.photo_paths.push(node.path.clone());
        }

        self.tell_those_above(parent, |above| {
            above.size = above.size.saturating_add(size);
            above.file_count += 1;
        });
    }

    fn count_out(&mut self, id: usize) {
        let node = &self.nodes[id];
        let (kind, size, parent) = (node.kind, node.size, node.parent);

        self.summary.file_count -= 1;
        self.summary.unpacked_bytes = self.summary.unpacked_bytes.saturating_sub(size);
        *self.summary.count_of(kind) -= 1;
        self.summary.photo_paths.retain(|path| *path != node.path);

        self.tell_those_above(parent, |above| {
            above.size = above.size.saturating_sub(size);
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

    fn refresh_top_summary(&mut self) {
        self.summary.top_items = self.roots.len();
        self.summary.single_top_folder = None;
        self.summary.single_top_file = None;

        if let [only] = self.roots.as_slice() {
            let node = &self.nodes[*only];

            if node.is_folder {
                self.summary.single_top_folder = Some(node.name.clone());
            } else {
                self.summary.single_top_file = Some(node.name.clone());
            }
        }
    }

    fn node_mut(&mut self, id: usize) -> &mut Node {
        Arc::make_mut(&mut Arc::make_mut(&mut self.nodes)[id])
    }

    fn tick_every_node(&mut self, target: Ticked) {
        for node in Arc::make_mut(&mut self.nodes) {
            if node.tick != target {
                Arc::make_mut(node).tick = target;
            }
        }
    }

    fn set_subtree_tick(&mut self, root: usize, target: Ticked) {
        let mut stack = vec![root];

        while let Some(id) = stack.pop() {
            self.node_mut(id).tick = target;

            for &child in &self.nodes[id].children {
                stack.push(child);
            }
        }
    }

    fn refresh_ancestors_tick(&mut self, mut parent: Option<usize>) {
        while let Some(id) = parent {
            let children = &self.nodes[id].children;
            let all = !children.is_empty()
                && children
                    .iter()
                    .all(|child| self.nodes[*child].tick == Ticked::Yes);
            let none = children
                .iter()
                .all(|child| self.nodes[*child].tick == Ticked::No);

            self.node_mut(id).tick = if all {
                Ticked::Yes
            } else if none {
                Ticked::No
            } else {
                Ticked::Partly
            };
            parent = self.nodes[id].parent;
        }
    }
}

impl Arranging {
    pub fn rows(&self, stop: &AtomicBool) -> Option<Vec<VisibleRow>> {
        let mut visible = Vec::new();

        if self.query.is_empty() {
            let mut roots = self.roots.clone();

            self.sort_ids(&mut roots);

            for id in roots {
                self.push_visible(&mut visible, id, None, stop)?;
            }

            return Some(visible);
        }

        let mut matches = Vec::new();

        for node in self.nodes.iter() {
            goes_on(stop)?;

            if node.folded.contains(&self.query) {
                matches.push(node.id);
            }
        }

        self.sort_ids(&mut matches);

        for id in matches {
            goes_on(stop)?;

            let parent_label = self.nodes[id]
                .path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.to_string_lossy().into_owned());

            visible.push(VisibleRow {
                node_id: id,
                depth: 0,
                parent: None,
                parent_label,
            });
        }

        Some(visible)
    }

    fn sort_ids(&self, ids: &mut [usize]) {
        let sort_by = self.sort_by;
        let descending = self.descending;

        ids.sort_by(|&a, &b| {
            let left = &self.nodes[a];
            let right = &self.nodes[b];

            if left.is_folder != right.is_folder {
                return right.is_folder.cmp(&left.is_folder);
            }

            let order = match sort_by {
                SortBy::Name => left
                    .folded
                    .cmp(&right.folded)
                    .then_with(|| left.name.cmp(&right.name)),
                SortBy::Size => left
                    .size
                    .cmp(&right.size)
                    .then_with(|| left.folded.cmp(&right.folded)),
            };

            if descending { order.reverse() } else { order }
        });
    }

    fn push_visible(
        &self,
        visible: &mut Vec<VisibleRow>,
        id: usize,
        parent: Option<usize>,
        stop: &AtomicBool,
    ) -> Option<()> {
        goes_on(stop)?;

        let place = visible.len();
        let depth = parent.map_or(0, |parent| visible[parent].depth + 1);

        visible.push(VisibleRow {
            node_id: id,
            depth,
            parent,
            parent_label: None,
        });

        if !self.nodes[id].is_folder || !self.nodes[id].expanded {
            return Some(());
        }

        let mut children = self.nodes[id].children.clone();

        self.sort_ids(&mut children);

        for child in children {
            self.push_visible(visible, child, Some(place), stop)?;
        }

        Some(())
    }
}

fn goes_on(stop: &AtomicBool) -> Option<()> {
    (!stop.load(Ordering::Relaxed)).then_some(())
}

pub fn is_program_name(name: &str, runs: bool) -> bool {
    const EXTENSIONS: [&str; 16] = [
        "sh", "bash", "zsh", "fish", "py", "pl", "rb", "appimage", "desktop", "exe", "msi", "bat",
        "cmd", "com", "ps1", "scr",
    ];

    if runs {
        return true;
    }

    extension_of(name).is_some_and(|ext| EXTENSIONS.contains(&ext.as_str()))
}

fn kind_of(name: &str, is_folder: bool, is_program: bool) -> FileKind {
    if is_folder {
        FileKind::Folder
    } else if is_program {
        FileKind::Program
    } else {
        classify_file(name)
    }
}

pub fn classify_file(name: &str) -> FileKind {
    const PHOTOS: [&str; 11] = [
        "jpg", "jpeg", "png", "webp", "gif", "bmp", "svg", "avif", "heic", "tif", "tiff",
    ];
    const FILMS: [&str; 8] = ["mp4", "mkv", "webm", "mov", "avi", "m4v", "ogv", "wmv"];
    const MUSIC: [&str; 7] = ["mp3", "flac", "ogg", "opus", "wav", "m4a", "aac"];
    const DOCUMENTS: [&str; 10] = [
        "pdf", "txt", "md", "ods", "odt", "odp", "docx", "xlsx", "pptx", "csv",
    ];
    const CODE: [&str; 14] = [
        "rs", "c", "h", "cpp", "hpp", "js", "ts", "json", "toml", "yaml", "yml", "xml", "html",
        "css",
    ];
    const ARCHIVES: [&str; 9] = ["zip", "7z", "tar", "gz", "xz", "zst", "bz2", "tgz", "rar"];

    let Some(ext) = extension_of(name) else {
        return FileKind::Other;
    };

    if PHOTOS.contains(&ext.as_str()) {
        FileKind::Photo
    } else if FILMS.contains(&ext.as_str()) {
        FileKind::Film
    } else if MUSIC.contains(&ext.as_str()) {
        FileKind::Music
    } else if DOCUMENTS.contains(&ext.as_str()) {
        FileKind::Document
    } else if CODE.contains(&ext.as_str()) {
        FileKind::Code
    } else if ARCHIVES.contains(&ext.as_str()) {
        FileKind::Archive
    } else {
        FileKind::Other
    }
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

fn extension_of(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
}
