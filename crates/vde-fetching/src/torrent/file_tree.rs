use super::{bencode::Value, merkle::Sum};

const DEEPEST_FOLDER: usize = 32;
const MOST_FILES: usize = 1_000_000;
const MOST_ROOM_FOR_PATHS: usize = 128 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Leaf<'a> {
    pub(crate) steps: Vec<&'a [u8]>,
    pub(crate) size: u64,
    pub(crate) root: Option<Sum>,
}

#[derive(Default)]
struct Walk<'a> {
    steps: Vec<&'a [u8]>,
    leaves: Vec<Leaf<'a>>,
    room_taken: usize,
}

pub(crate) fn leaves_of<'a>(tree: &Value<'a>) -> Option<Vec<Leaf<'a>>> {
    let mut walk = Walk::default();

    walk.through(tree)?;

    (!walk.leaves.is_empty()).then_some(walk.leaves)
}

impl<'a> Walk<'a> {
    fn through(&mut self, folder: &Value<'a>) -> Option<()> {
        if self.steps.len() >= DEEPEST_FOLDER {
            return None;
        }

        for (name, entry) in folder.table()? {
            if name.is_empty() {
                return None;
            }

            let inside = entry.table()?;

            self.steps.push(name);

            match inside.get(&b""[..]) {
                Some(file) if inside.len() == 1 => self.keep(file)?,
                Some(_) => return None,
                None => self.through(entry)?,
            }

            self.steps.pop();
        }

        Some(())
    }

    fn keep(&mut self, file: &Value<'a>) -> Option<()> {
        let is_padding = file
            .get("attr")
            .and_then(Value::bytes)
            .is_some_and(|attributes| attributes.contains(&b'p'));
        let size = file.get("length")?.amount()?;
        let root = if size > 0 {
            let root = Sum::try_from(file.get("pieces root")?.bytes()?).ok()?;

            Some(root).filter(|root| *root != Sum::default())?.into()
        } else {
            None
        };

        self.room_taken += self
            .steps
            .iter()
            .map(|step| step.len() + size_of::<&[u8]>())
            .sum::<usize>();

        if is_padding || self.leaves.len() >= MOST_FILES || self.room_taken > MOST_ROOM_FOR_PATHS {
            return None;
        }

        self.leaves.push(Leaf {
            steps: self.steps.clone(),
            size,
            root,
        });

        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrent::bencode::Writer;

    fn leaf(writer: &mut Writer, name: &str, size: i64) {
        writer.text(name).table().text("").table();
        writer.text("length").number(size);

        if size > 0 {
            writer.text("pieces root").bytes(&[7; 32]);
        }

        writer.end().end();
    }

    fn read(writer: &Writer) -> Option<usize> {
        leaves_of(&Value::read(&writer.0)?).map(|leaves| leaves.len())
    }

    #[test]
    fn a_tree_gives_its_files_in_order_with_their_folders() {
        let mut writer = Writer::default();

        writer.table();
        leaf(&mut writer, "a", 5);
        writer.text("b").table();
        leaf(&mut writer, "c", 0);
        writer.end().end();

        let value = Value::read(&writer.0).expect("a value");
        let leaves = leaves_of(&value).expect("files");

        assert_eq!(
            leaves,
            [
                Leaf {
                    steps: vec![b"a"],
                    size: 5,
                    root: Some([7; 32]),
                },
                Leaf {
                    steps: vec![b"b", b"c"],
                    size: 0,
                    root: None,
                },
            ]
        );
    }

    #[test]
    fn a_tree_too_deep_is_refused() {
        let nested = |depth: usize| {
            let mut writer = Writer::default();

            writer.table();

            for _ in 1..depth {
                writer.text("d").table();
            }

            leaf(&mut writer, "a", 1);

            for _ in 0..depth {
                writer.end();
            }

            writer
        };

        assert_eq!(read(&nested(DEEPEST_FOLDER)), Some(1));
        assert_eq!(read(&nested(DEEPEST_FOLDER + 1)), None);
    }

    #[test]
    fn a_tree_of_too_many_files_is_refused() {
        let mut writer = Writer::default();

        writer.table();

        for number in 0..=MOST_FILES {
            leaf(&mut writer, &format!("{number:07}"), 0);
        }

        writer.end();

        assert_eq!(read(&writer), None);
    }

    #[test]
    fn a_tree_whose_paths_take_more_room_than_the_torrent_itself_is_refused() {
        let mut writer = Writer::default();
        let long = "x".repeat(1_000_000);

        writer.table();

        for _ in 0..30 {
            writer.text(&long).table();
        }

        for number in 0..10 {
            leaf(&mut writer, &number.to_string(), 0);
        }

        for _ in 0..=30 {
            writer.end();
        }

        assert_eq!(read(&writer), None);
    }

    #[test]
    fn files_without_a_root_or_with_something_beside_them_are_refused() {
        for broken in [
            &b"d1:ad0:d6:lengthi5eeee"[..],
            b"d1:ad0:d6:lengthi5e11:pieces root3:abceee",
            b"d1:ad0:d6:lengthi-5eeee",
            b"d1:ad0:de1:bd0:d6:lengthi0eeeee",
            b"d0:d6:lengthi0eee",
            b"d1:ad6:lengthi0eee",
            b"d1:ad0:d4:attr1:p6:lengthi0eeee",
            b"d1:ai5ee",
            b"de",
        ] {
            let value = Value::read(broken).expect("a value");

            assert_eq!(leaves_of(&value), None, "{broken:?}");
        }
    }
}
