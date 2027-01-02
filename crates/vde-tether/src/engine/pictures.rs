use std::{collections::VecDeque, sync::Arc};

use crate::keys::PictureId;

const MOST_BYTES: usize = 16 << 20;

#[derive(Default)]
pub(crate) struct Pictures {
    all: VecDeque<(PictureId, Arc<[u8]>)>,
    bytes: usize,
}

impl Pictures {
    pub(crate) fn get(&mut self, picture: PictureId) -> Option<Arc<[u8]>> {
        let at = self.all.iter().position(|(id, _)| *id == picture)?;
        let found = self.all.remove(at)?;
        let bytes = Arc::clone(&found.1);

        self.all.push_back(found);
        Some(bytes)
    }

    pub(crate) fn keep(&mut self, bytes: Arc<[u8]>) -> PictureId {
        let picture = PictureId::of(&bytes);

        if self.get(picture).is_some() {
            return picture;
        }

        self.bytes += bytes.len();
        self.all.push_back((picture, bytes));

        while self.bytes > MOST_BYTES {
            let Some((_, gone)) = self.all.pop_front() else {
                break;
            };

            self.bytes -= gone.len();
        }

        picture
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{MOST_BYTES, Pictures};

    #[test]
    fn a_picture_is_kept_once_and_the_one_not_asked_for_longest_goes_first() {
        let mut pictures = Pictures::default();
        let quarter = |number: u8| Arc::from(vec![number; MOST_BYTES / 4]);

        let first = pictures.keep(quarter(1));
        let second = pictures.keep(quarter(2));

        assert_eq!(pictures.keep(quarter(1)), first);
        assert_eq!(pictures.bytes, MOST_BYTES / 2);

        for number in 3..=5 {
            pictures.keep(quarter(number));
        }

        assert!(pictures.get(first).is_some());
        assert!(pictures.get(second).is_none());
    }
}
