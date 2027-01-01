use std::{collections::HashMap, mem, sync::Arc};

use parking_lot::Mutex;
use vde_core::LetterSpan;
use vde_widgets::{RowFont, Ruler};

use super::long::LongRows;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Manner {
    pub tab: usize,
    pub is_leftward: bool,
    pub is_bold: bool,
}

#[derive(Clone, Debug)]
pub struct Written {
    pub text: Arc<str>,
    pub spans: Arc<[LetterSpan]>,
}

#[derive(Clone, Debug)]
pub struct Setting {
    pub ruler: Arc<dyn Ruler>,
    pub font: RowFont,
    pub cell: f32,
    pub wraps_at: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct KeptRows(Arc<Mutex<Settings>>);

type Settings = Vec<(Setting, Arc<Kept>)>;

#[derive(Debug, Default)]
pub struct Kept {
    pub written: Mutex<Shelf<Written>>,
    pub cuts: Mutex<Shelf<Arc<[usize]>>>,
    pub long: Mutex<LongRows>,
}

#[derive(Debug)]
pub struct Shelf<V> {
    now: HashMap<Manner, HashMap<Box<str>, V>>,
    before: HashMap<Manner, HashMap<Box<str>, V>>,
    bytes: usize,
}

impl PartialEq for Setting {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.ruler, &other.ruler)
            && self.font == other.font
            && self.cell == other.cell
            && self.wraps_at == other.wraps_at
    }
}

impl KeptRows {
    pub fn of(&self, setting: Setting) -> Arc<Kept> {
        const MOST_SETTINGS: usize = 4;

        let mut known = self.0.lock();

        if let Some(at) = known.iter().position(|(other, _)| *other == setting) {
            known[..=at].rotate_right(1);
        } else {
            known.truncate(MOST_SETTINGS - 1);
            known.insert(0, (setting, Arc::default()));
        }

        Arc::clone(&known[0].1)
    }
}

impl<V> Default for Shelf<V> {
    fn default() -> Self {
        Self {
            now: HashMap::new(),
            before: HashMap::new(),
            bytes: 0,
        }
    }
}

impl<V: Clone> Shelf<V> {
    pub fn find(&mut self, manner: Manner, text: &str) -> Option<V> {
        if let Some(known) = self.now.get(&manner).and_then(|texts| texts.get(text)) {
            return Some(known.clone());
        }

        let (text, known) = self.before.get_mut(&manner)?.remove_entry(text)?;

        self.put(manner, text, known.clone());
        Some(known)
    }

    pub fn put(&mut self, manner: Manner, text: Box<str>, value: V) {
        const MOST_BYTES: usize = 512 * 1024;

        if self.bytes >= MOST_BYTES {
            self.before = mem::take(&mut self.now);
            self.bytes = 0;
        }

        self.bytes += text.len();
        self.now.entry(manner).or_default().insert(text, value);
    }
}

#[cfg(test)]
mod tests {
    use super::{Manner, Shelf};

    const PLAIN: Manner = Manner {
        tab: 4,
        is_leftward: false,
        is_bold: false,
    };

    #[test]
    fn what_is_asked_for_stays_and_what_is_not_goes_once_there_is_too_much() {
        let mut shelf = Shelf::default();
        let long = |nth: usize| format!("{nth} {}", "x".repeat(1000));

        shelf.put(PLAIN, "asked for".into(), 0);
        shelf.put(PLAIN, "forgotten".into(), 0);

        for nth in 0..2000 {
            shelf.put(PLAIN, long(nth).into(), nth);

            assert_eq!(shelf.find(PLAIN, "asked for"), Some(0));
        }

        let is_bold = true;

        assert_eq!(shelf.find(PLAIN, "forgotten"), None);
        assert_eq!(shelf.find(PLAIN, &long(0)), None);
        assert_eq!(shelf.find(PLAIN, &long(1999)), Some(1999));
        assert_eq!(shelf.find(Manner { is_bold, ..PLAIN }, &long(1999)), None);
    }
}
