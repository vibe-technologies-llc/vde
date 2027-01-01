use std::sync::atomic::{AtomicU64, Ordering};

use vde_core::{Rect, Seen};

use crate::{
    changed::{joined, pixels_around},
    pipelines::Laid,
};

#[derive(Clone, Copy, Debug)]
pub struct Letter {
    pub area: [f32; 4],
    pub seen: Seen,
    pub colour: [f32; 4],
    pub behind: f32,
}

#[derive(Debug)]
pub struct Letters {
    pub(crate) number: u64,
    pub(crate) laid: Vec<Laid>,
    pub(crate) lies: Rect,
}

impl FromIterator<Letter> for Letters {
    fn from_iter<T: IntoIterator<Item = Letter>>(letters: T) -> Self {
        const ROOM_FOR: usize = 32;
        static NUMBERS: AtomicU64 = AtomicU64::new(1);

        let letters = letters.into_iter();
        let mut laid = Vec::with_capacity(letters.size_hint().0);
        let mut lies: Option<Rect> = None;

        for Letter {
            area,
            seen,
            colour,
            behind,
        } in letters
        {
            let covered = pixels_around(area);

            lies = Some(lies.map_or(covered, |lies| joined(lies, covered)));
            laid.push(Laid::letter(area, seen, colour, behind));
        }

        let room = laid.len().next_multiple_of(ROOM_FOR);

        laid.resize(room, Laid::NOTHING);

        Self {
            number: NUMBERS.fetch_add(1, Ordering::Relaxed),
            laid,
            lies: lies.unwrap_or_default(),
        }
    }
}
