use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use hayro::{
    hayro_interpret::TransformExt,
    hayro_syntax::{
        Pdf,
        object::{Array, Dict, MaybeRef, Name, Object, ObjectIdentifier, Rect, String as Written},
        page::Page,
    },
    kurbo::{self, Point},
};

use crate::said::{Chapter, Goal, Link, Spot};

pub(crate) struct Leads<'a> {
    pdf: &'a Pdf,
    catalog: Dict<'a>,
    places: HashMap<ObjectIdentifier, u32>,
    named: OnceLock<HashMap<Vec<u8>, Goal>>,
}

impl<'a> Leads<'a> {
    pub fn of(pdf: &'a Pdf) -> Self {
        let catalog = pdf.xref().get(pdf.xref().root_id()).unwrap_or_default();
        let places = (0..)
            .zip(pdf.pages().iter())
            .filter_map(|(place, page)| Some((page.raw().obj_id()?, place)))
            .collect();

        Self {
            pdf,
            catalog,
            places,
            named: OnceLock::new(),
        }
    }

    pub fn chapters(&self) -> Vec<Chapter> {
        const MOST: usize = 20_000;
        const DEEPEST: u16 = 24;

        let mut chapters = Vec::new();
        let mut seen: HashSet<ObjectIdentifier> = HashSet::new();
        let first_of = |parent: &Dict<'a>| parent.get::<Dict<'_>>(b"First");

        let Some(first) = self
            .catalog
            .get::<Dict<'_>>(b"Outlines")
            .and_then(|outlines| first_of(&outlines))
        else {
            return chapters;
        };
        let mut ahead = vec![(first, 0_u16)];

        while let Some((chapter, depth)) = ahead.pop() {
            let is_new = chapter.obj_id().is_none_or(|known| seen.insert(known));

            if !is_new {
                continue;
            }

            if chapters.len() == MOST {
                break;
            }

            let goal = self.goal_of_what_leads(&chapter);
            let (page, top) = match goal {
                Some(Goal::Page { page, top }) => (Some(page), top),
                _ => (None, None),
            };
            let title = chapter
                .get::<Written<'_>>(b"Title")
                .map(|title| said_in(title.as_bytes()))
                .unwrap_or_default();

            chapters.push(Chapter {
                title,
                depth,
                page,
                top,
            });

            if let Some(next) = chapter.get::<Dict<'_>>(b"Next") {
                ahead.push((next, depth));
            }

            if let Some(below) = first_of(&chapter).filter(|_| depth < DEEPEST) {
                ahead.push((below, depth + 1));
            }
        }

        chapters
    }

    pub fn links_of(&self, page: &Page<'a>) -> Vec<Link> {
        const MOST: usize = 5000;

        let Some(notes) = page.raw().get::<Array<'_>>(b"Annots") else {
            return Vec::new();
        };
        let placed = page.initial_transform(true).to_kurbo();

        notes
            .filter_iter::<Dict<'_>>()
            .filter(|note| {
                note.get::<Name<'_>>(b"Subtype")
                    .is_some_and(|kind| kind.as_ref() == b"Link")
            })
            .filter_map(|note| {
                let rect = note.get::<Rect>(b"Rect")?;
                let goal = self.goal_of_what_leads(&note)?;
                let seen = placed
                    .transform_rect_bbox(kurbo::Rect::new(rect.x0, rect.y0, rect.x1, rect.y1));

                Some(Link {
                    spot: Spot {
                        left: seen.x0 as f32,
                        top: seen.y0 as f32,
                        right: seen.x1 as f32,
                        bottom: seen.y1 as f32,
                    },
                    goal,
                })
            })
            .take(MOST)
            .collect()
    }

    fn goal_of_what_leads(&self, from: &Dict<'a>) -> Option<Goal> {
        if let Some(goal) = from.get::<Object<'_>>(b"Dest") {
            return self.goal_of(&goal);
        }

        let action = from.get::<Dict<'_>>(b"A")?;

        match action.get::<Name<'_>>(b"S")?.as_ref() {
            b"GoTo" => self.goal_of(&action.get::<Object<'_>>(b"D")?),

            b"URI" => {
                const LONGEST: usize = 4096;

                let address = action.get::<Written<'_>>(b"URI")?;
                let address = said_in(address.as_bytes());

                (address.len() <= LONGEST).then_some(Goal::Address(address))
            }

            _ => None,
        }
    }

    fn goal_of(&self, goal: &Object<'a>) -> Option<Goal> {
        match goal {
            Object::Name(name) => self.named().get(name.as_ref()).cloned(),
            Object::String(name) => self.named().get(name.as_bytes()).cloned(),
            other => self.place_of(other),
        }
    }

    fn place_of(&self, goal: &Object<'a>) -> Option<Goal> {
        let parts = match goal {
            Object::Array(parts) => parts.clone(),
            Object::Dict(holder) => holder.get::<Array<'_>>(b"D")?,
            _ => return None,
        };
        let page = match parts.raw_iter().next()? {
            MaybeRef::Ref(page) => *self.places.get(&page.into())?,
            MaybeRef::NotRef(Object::Number(number)) => u32::try_from(number.as_i64()).ok()?,
            MaybeRef::NotRef(_) => return None,
        };
        let shown = self.pdf.pages().get(page as usize)?;

        let number = |place: usize| match parts.raw_iter().nth(place) {
            Some(MaybeRef::NotRef(Object::Number(number))) => Some(number.as_f64()),
            _ => None,
        };
        let kind = match parts.raw_iter().nth(1) {
            Some(MaybeRef::NotRef(Object::Name(name))) => name.as_ref().to_vec(),
            _ => Vec::new(),
        };

        let at = match kind.as_slice() {
            b"XYZ" => number(3).map(|top| (number(2).unwrap_or_default(), top)),
            b"FitH" | b"FitBH" => number(2).map(|top| (0.0, top)),
            b"FitR" => number(5).map(|top| (number(2).unwrap_or_default(), top)),
            _ => None,
        };

        let top = at.map(|(left, top)| {
            let seen = shown.initial_transform(true).to_kurbo() * Point::new(left, top);

            seen.y.clamp(0.0, shown.render_dimensions().1.into()) as f32
        });

        Some(Goal::Page { page, top })
    }

    fn named(&self) -> &HashMap<Vec<u8>, Goal> {
        self.named.get_or_init(|| {
            let mut named = HashMap::new();

            if let Some(old) = self.catalog.get::<Dict<'_>>(b"Dests") {
                for name in old.keys() {
                    if let Some(goal) = old
                        .get::<Object<'_>>(name.as_ref())
                        .and_then(|goal| self.place_of(&goal))
                    {
                        named.insert(name.as_ref().to_vec(), goal);
                    }
                }
            }

            if let Some(tree) = self
                .catalog
                .get::<Dict<'_>>(b"Names")
                .and_then(|names| names.get::<Dict<'_>>(b"Dests"))
            {
                self.gathers_the_named(tree, &mut named);
            }

            named
        })
    }

    fn gathers_the_named(&self, tree: Dict<'a>, named: &mut HashMap<Vec<u8>, Goal>) {
        const MOST: usize = 200_000;

        let mut seen: HashSet<ObjectIdentifier> = HashSet::new();
        let mut ahead = vec![tree];

        while let Some(branch) = ahead.pop() {
            let is_new = branch.obj_id().is_none_or(|known| seen.insert(known));

            if !is_new || named.len() >= MOST || seen.len() >= MOST {
                continue;
            }

            if let Some(below) = branch.get::<Array<'_>>(b"Kids") {
                ahead.extend(below.filter_iter::<Dict<'_>>().take(MOST));
            }

            if let Some(pairs) = branch.get::<Array<'_>>(b"Names") {
                let mut pairs = pairs.iter::<Object<'_>>();

                while let (Some(name), Some(goal)) = (pairs.next(), pairs.next()) {
                    if let Object::String(name) = name
                        && let Some(goal) = self.place_of(&goal)
                    {
                        named.insert(name.as_bytes().to_vec(), goal);
                    }
                }
            }
        }
    }
}

pub(crate) fn title_of(pdf: &Pdf) -> Option<String> {
    let title = said_in(pdf.metadata().title.as_ref()?);

    (!title.is_empty()).then_some(title)
}

fn said_in(bytes: &[u8]) -> String {
    const LONGEST: usize = 4096;
    const HIGH_IN_THE_DOCUMENTS_OWN_LETTERS: [char; 33] = [
        '\u{2022}', '\u{2020}', '\u{2021}', '\u{2026}', '\u{2014}', '\u{2013}', '\u{192}',
        '\u{2044}', '\u{2039}', '\u{203a}', '\u{2212}', '\u{2030}', '\u{201e}', '\u{201c}',
        '\u{201d}', '\u{2018}', '\u{2019}', '\u{201a}', '\u{2122}', '\u{fb01}', '\u{fb02}',
        '\u{141}', '\u{152}', '\u{160}', '\u{178}', '\u{17d}', '\u{131}', '\u{142}', '\u{153}',
        '\u{161}', '\u{17e}', '\u{fffd}', '\u{20ac}',
    ];

    let in_pairs = |bytes: &[u8], of: fn([u8; 2]) -> u16| {
        let pairs: Vec<u16> = bytes.as_chunks::<2>().0.iter().copied().map(of).collect();

        String::from_utf16_lossy(&pairs)
    };

    let text = match bytes {
        [0xfe, 0xff, rest @ ..] => in_pairs(rest, u16::from_be_bytes),
        [0xff, 0xfe, rest @ ..] => in_pairs(rest, u16::from_le_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),

        _ => bytes
            .iter()
            .map(|byte| match byte {
                0x80..=0xa0 => HIGH_IN_THE_DOCUMENTS_OWN_LETTERS[usize::from(byte - 0x80)],
                byte => char::from(*byte),
            })
            .collect(),
    };

    let text: String = text
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .take(LONGEST)
        .collect();

    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::said_in;

    #[test]
    fn titles_are_read_in_every_way_they_are_written() {
        assert_eq!(said_in(b"Harbour\x85 \x80"), "Harbour\u{2013} \u{2022}");
        assert_eq!(said_in(b"\xfe\xff\x00H\x6c\x34"), "H\u{6c34}");
        assert_eq!(said_in(b"\xff\xfeH\x00"), "H");
        assert_eq!(said_in("\u{feff}Été".as_bytes()), "Été");
        assert_eq!(said_in(b" two\nlines "), "two lines");
    }
}
