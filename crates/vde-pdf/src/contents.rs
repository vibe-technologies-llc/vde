use std::{collections::HashSet, sync::Arc};

use vde_paged::Chapter;

#[derive(Clone, Debug)]
pub struct Contents {
    pub chapters: Arc<Vec<Chapter>>,
    pub rows: Arc<Vec<usize>>,
    unfolded: HashSet<usize>,
}

impl Contents {
    pub fn of(chapters: Arc<Vec<Chapter>>) -> Self {
        let mut roots = (0..chapters.len()).filter(|at| chapters[*at].depth == 0);

        let first = roots.next().filter(|_| roots.next().is_none());

        let mut contents = Self {
            unfolded: first.into_iter().collect(),
            chapters,
            rows: Arc::default(),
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

    pub fn chapter_at(&self, page: u32, down: f32) -> Option<usize> {
        self.chapters
            .iter()
            .enumerate()
            .filter_map(|(at, chapter)| {
                let begins = (chapter.page?, chapter.top.unwrap_or_default());

                (begins <= (page, down)).then_some((begins, at))
            })
            .max_by(|(one, first), (other, second)| {
                one.partial_cmp(other)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(first.cmp(second))
            })
            .map(|(_, at)| at)
    }

    pub fn row_that_shows(&self, chapter: usize) -> Option<usize> {
        self.rows
            .partition_point(|at| *at <= chapter)
            .checked_sub(1)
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
}
