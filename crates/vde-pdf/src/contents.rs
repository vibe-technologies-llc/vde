use std::{collections::HashSet, sync::Arc};

use vde_paged::Chapter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopChapter {
    pub index: usize,
    pub start_page: u32,
    pub end_page: u32,
}

#[derive(Clone, Debug)]
pub struct Contents {
    pub chapters: Arc<Vec<Chapter>>,
    pub rows: Arc<Vec<usize>>,
    pub top: Arc<Vec<TopChapter>>,
    ordered: Arc<Vec<(u32, f32, usize)>>,
    unfolded: HashSet<usize>,
}

impl Contents {
    pub fn of(chapters: Arc<Vec<Chapter>>) -> Self {
        let mut roots = (0..chapters.len()).filter(|at| chapters[*at].depth == 0);

        let first = roots.next().filter(|_| roots.next().is_none());
        let top = Arc::new(build_top_chapters(&chapters));
        let mut ordered: Vec<(u32, f32, usize)> = chapters
            .iter()
            .enumerate()
            .filter_map(|(at, chapter)| Some((chapter.page?, chapter.top.unwrap_or_default(), at)))
            .collect();

        ordered.sort_by(|one, other| {
            one.0
                .cmp(&other.0)
                .then_with(|| one.1.total_cmp(&other.1))
                .then_with(|| one.2.cmp(&other.2))
        });

        let mut contents = Self {
            unfolded: first.into_iter().collect(),
            chapters,
            rows: Arc::default(),
            top,
            ordered: Arc::new(ordered),
        };

        contents.is_shown_anew();
        contents
    }

    pub fn is_empty(&self) -> bool {
        self.chapters.is_empty()
    }

    pub fn has_parts(&self, at: usize) -> bool {
        self.chapters
            .get(at + 1)
            .is_some_and(|next| next.depth > self.chapters[at].depth)
    }

    pub fn is_unfolded(&self, at: usize) -> bool {
        self.unfolded.contains(&at)
    }

    pub fn turns(&mut self, at: usize) {
        if !self.unfolded.remove(&at) {
            self.unfolded.insert(at);
        }

        self.is_shown_anew();
    }

    pub fn reveal(&mut self, chapter: usize) {
        let mut changed = false;
        let mut cursor = chapter;

        while let Some(parent) = self.parent_chapter(cursor) {
            if self.unfolded.insert(parent) {
                changed = true;
            }

            cursor = parent;
        }

        if changed {
            self.is_shown_anew();
        }
    }

    fn is_shown_anew(&mut self) {
        let mut rows = Vec::new();
        let mut hides_below = None;

        for (at, chapter) in self.chapters.iter().enumerate() {
            if hides_below.is_some_and(|depth| chapter.depth > depth) {
                continue;
            }

            hides_below = (!self.unfolded.contains(&at)).then_some(chapter.depth);
            rows.push(at);
        }

        self.rows = Arc::new(rows);
    }

    pub fn parent_of(&self, row: usize) -> Option<usize> {
        let depth = self.chapters[*self.rows.get(row)?].depth;

        self.rows[..row]
            .iter()
            .rposition(|at| self.chapters[*at].depth < depth)
    }

    pub fn parent_chapter(&self, chapter: usize) -> Option<usize> {
        let depth = self.chapters.get(chapter)?.depth;

        self.chapters[..chapter]
            .iter()
            .rposition(|other| other.depth < depth)
    }

    pub fn top_chapter_of(&self, chapter: usize) -> usize {
        let mut cursor = chapter;

        while let Some(parent) = self.parent_chapter(cursor) {
            cursor = parent;
        }

        cursor
    }

    pub fn heading_for(&self, chapter: usize) -> Option<(Option<&str>, &str)> {
        let current = self.chapters.get(chapter)?;
        let parent = self
            .parent_chapter(chapter)
            .map(|at| strip_repeated_prefix(&self.chapters[at].title, &current.title));

        Some((parent, current.title.as_str()))
    }

    pub fn section_range(&self, chapter: usize, total_pages: u32) -> (u32, u32) {
        let start = self
            .chapters
            .get(chapter)
            .and_then(|chapter| chapter.page)
            .unwrap_or(0);
        let end = self.chapters[chapter + 1..]
            .iter()
            .filter_map(|other| other.page)
            .find(|page| *page > start)
            .unwrap_or(total_pages);

        (start, end.max(start + 1).min(total_pages.max(1)))
    }

    pub fn chapter_at(&self, page: u32, down: f32) -> Option<usize> {
        let at = self
            .ordered
            .partition_point(|&(p, top, _)| p < page || (p == page && top <= down));

        at.checked_sub(1).map(|index| self.ordered[index].2)
    }

    pub fn row_that_shows(&self, chapter: usize) -> Option<usize> {
        self.rows
            .partition_point(|at| *at <= chapter)
            .checked_sub(1)
    }
}

fn build_top_chapters(chapters: &[Chapter]) -> Vec<TopChapter> {
    let Some(least_depth) = chapters.iter().map(|chapter| chapter.depth).min() else {
        return Vec::new();
    };

    let entries: Vec<(usize, u32)> = chapters
        .iter()
        .enumerate()
        .filter(|(_, chapter)| chapter.depth == least_depth)
        .filter_map(|(index, chapter)| Some((index, chapter.page?)))
        .collect();

    entries
        .iter()
        .enumerate()
        .map(|(place, &(index, start_page))| {
            let end_page = entries
                .get(place + 1)
                .map_or(u32::MAX, |next| next.1.max(start_page + 1));

            TopChapter {
                index,
                start_page,
                end_page,
            }
        })
        .collect()
}

fn strip_repeated_prefix<'a>(parent: &'a str, child: &str) -> &'a str {
    let digits = parent.bytes().take_while(u8::is_ascii_digit).count();

    if digits == 0 {
        return parent;
    }

    let number = &parent[..digits];
    let after = parent[digits..].trim_start_matches(['.', ' ', '\t']);

    if !after.is_empty() && child.starts_with(number) && child.as_bytes().get(digits) == Some(&b'.')
    {
        after
    } else {
        parent
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vde_paged::Chapter;

    use super::Contents;

    fn contents(chapters: &[(u16, u32, f32)]) -> Contents {
        Contents::of(Arc::new(
            chapters
                .iter()
                .map(|(depth, page, top)| Chapter {
                    title: format!("{depth} {page}"),
                    depth: *depth,
                    page: Some(*page),
                    top: Some(*top),
                })
                .collect(),
        ))
    }

    #[test]
    fn what_lies_in_a_chapter_is_shown_once_it_is_unfolded() {
        let mut contents = contents(&[
            (0, 0, 0.0),
            (1, 1, 0.0),
            (2, 2, 0.0),
            (1, 3, 0.0),
            (0, 4, 0.0),
        ]);

        assert_eq!(*contents.rows, [0, 4]);
        assert!(contents.has_parts(0) && !contents.has_parts(4));

        contents.turns(0);

        assert_eq!(*contents.rows, [0, 1, 3, 4]);

        contents.turns(1);

        assert_eq!(*contents.rows, [0, 1, 2, 3, 4]);
        assert_eq!(contents.parent_of(2), Some(1));
        assert_eq!(contents.parent_of(3), Some(0));
        assert_eq!(contents.parent_of(4), None);

        contents.turns(0);

        assert_eq!(*contents.rows, [0, 4]);
    }

    #[test]
    fn a_title_that_holds_all_the_others_is_unfolded_from_the_start() {
        assert_eq!(
            *contents(&[(0, 0, 0.0), (1, 1, 0.0), (1, 2, 0.0)]).rows,
            [0, 1, 2]
        );
    }

    #[test]
    fn the_chapter_that_is_read_is_the_last_that_has_begun() {
        let contents = contents(&[(0, 0, 0.0), (1, 4, 100.0), (1, 4, 500.0), (0, 9, 0.0)]);

        assert_eq!(contents.chapter_at(3, 0.0), Some(0));
        assert_eq!(contents.chapter_at(4, 99.0), Some(0));
        assert_eq!(contents.chapter_at(4, 300.0), Some(1));
        assert_eq!(contents.chapter_at(6, 0.0), Some(2));
        assert_eq!(contents.chapter_at(40, 0.0), Some(3));
        assert_eq!(contents.row_that_shows(2), Some(0));
        assert_eq!(contents.row_that_shows(3), Some(1));
    }

    #[test]
    fn revealing_a_nested_chapter_unfolds_its_ancestors_and_strips_repeated_prefix() {
        let mut contents = Contents::of(Arc::new(vec![
            Chapter {
                title: "1 Arriving".to_owned(),
                depth: 0,
                page: Some(0),
                top: Some(0.0),
            },
            Chapter {
                title: "4 Tides and currents".to_owned(),
                depth: 0,
                page: Some(169),
                top: Some(0.0),
            },
            Chapter {
                title: "4.2 Reading the tide table".to_owned(),
                depth: 1,
                page: Some(183),
                top: Some(0.0),
            },
            Chapter {
                title: "4.3 Currents in the entrance".to_owned(),
                depth: 1,
                page: Some(186),
                top: Some(0.0),
            },
        ]));

        assert_eq!(*contents.rows, [0, 1]);

        contents.reveal(2);

        assert_eq!(*contents.rows, [0, 1, 2, 3]);
        assert_eq!(
            contents.heading_for(2),
            Some((Some("Tides and currents"), "4.2 Reading the tide table"))
        );
        assert_eq!(contents.section_range(2, 340), (183, 186));
        assert_eq!(contents.top_chapter_of(2), 1);
    }
}
