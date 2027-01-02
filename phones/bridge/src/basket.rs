use std::{
    fs::File,
    io,
    os::unix::fs::FileExt as _,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use filedescriptor::FileDescriptor;
use parking_lot::Mutex;
use vde_tether::{Item, ItemKind, Reading, Source, gathered, words::FileOffer};

use crate::errors::FileError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SendAs {
    Files,
    ClipboardPicture,
}

#[derive(Debug, Default, uniffi::Object)]
pub struct Basket {
    inside: Mutex<Vec<Arc<Put>>>,
}

#[derive(Debug)]
struct Put {
    item: Item,
    from: From,
}

#[derive(Debug)]
enum From {
    Path(PathBuf),
    Open(File),
}

#[derive(Debug)]
pub(crate) struct Inside(Vec<Arc<Put>>);

#[derive(Debug)]
struct Held(Arc<Put>);

#[uniffi::export]
impl Basket {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    pub fn add_path(&self, path: &str) -> Result<(), FileError> {
        let (items, from) = gathered(&[Path::new(path)])?;

        self.inside.lock().extend(
            items
                .into_iter()
                .zip(from.into_paths())
                .map(|(item, path)| {
                    Arc::new(Put {
                        item,
                        from: From::Path(path),
                    })
                }),
        );
        Ok(())
    }

    pub fn add_open(
        &self,
        name: &str,
        descriptor: i32,
        modified_ms: Option<i64>,
    ) -> Result<(), FileError> {
        let file = taken_from(descriptor)?;
        let about = file.metadata()?;

        if !about.is_file() {
            return Err(FileError::NotAFile);
        }

        self.inside.lock().push(Arc::new(Put {
            item: Item {
                path: vec![name.to_owned()],
                kind: ItemKind::File { size: about.len() },
                modified: modified_ms.and_then(time),
            },
            from: From::Open(file),
        }));
        Ok(())
    }

    pub fn count(&self) -> u32 {
        self.inside.lock().len() as u32
    }

    pub fn bytes(&self) -> u64 {
        self.inside.lock().iter().map(|put| put.item.size()).sum()
    }
}

impl Basket {
    pub(crate) fn looked_into(&self) -> (Vec<Item>, Inside) {
        let inside = self.inside.lock().clone();
        let items = inside.iter().map(|put| put.item.clone()).collect();

        (items, Inside(inside))
    }
}

impl Source for Inside {
    fn open(&mut self, index: u32, _: &Item) -> io::Result<Box<dyn Reading>> {
        let put = self.0.get(index as usize).ok_or(io::ErrorKind::NotFound)?;

        match &put.from {
            From::Open(_) => Ok(Box::new(Held(Arc::clone(put)))),

            From::Path(path) => {
                let file = File::open(path)?;

                if file.metadata()?.len() != put.item.size() {
                    return Err(io::ErrorKind::InvalidData.into());
                }

                Ok(Box::new(file))
            }
        }
    }
}

impl Reading for Held {
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize> {
        let From::Open(file) = &self.0.from else {
            return Err(io::ErrorKind::NotFound.into());
        };

        loop {
            match file.read_at(into, at) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                read => return read,
            }
        }
    }
}

impl std::convert::From<SendAs> for FileOffer {
    fn from(sent_as: SendAs) -> Self {
        match sent_as {
            SendAs::Files => Self::Files,
            SendAs::ClipboardPicture => Self::ClipboardPicture,
        }
    }
}

pub(crate) fn taken_from(descriptor: i32) -> Result<File, FileError> {
    FileDescriptor::dup(&descriptor)
        .and_then(|held| held.as_file())
        .map_err(|_| FileError::NotThere)
}

fn time(milliseconds: i64) -> Option<SystemTime> {
    let since = Duration::from_millis(u64::try_from(milliseconds).ok()?);

    SystemTime::UNIX_EPOCH.checked_add(since)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File},
        os::fd::AsRawFd as _,
    };

    use vde_tether::Source as _;

    use super::Basket;
    use crate::errors::FileError;

    #[test]
    fn a_file_that_is_handed_over_open_stays_readable_after_the_app_closed_its_own() {
        let path = std::env::temp_dir().join(format!("vde-basket-{}", std::process::id()));

        fs::write(&path, "eight of them").unwrap();

        let basket = Basket::new();
        let own = File::open(&path).unwrap();

        basket
            .add_open("note.txt", own.as_raw_fd(), Some(-5))
            .unwrap();
        drop(own);
        fs::remove_file(&path).unwrap();

        let (items, mut inside) = basket.looked_into();
        let mut bytes = [0; 64];

        let length = inside
            .open(0, &items[0])
            .unwrap()
            .read_at(6, &mut bytes)
            .unwrap();

        assert_eq!((basket.count(), basket.bytes()), (1, 13));
        assert_eq!(items[0].modified, None);
        assert_eq!(&bytes[..length], b"of them");
    }

    #[test]
    fn what_cannot_be_gone_back_in_is_refused() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let basket = Basket::new();

        assert_eq!(
            basket.add_open("pipe", reader.as_raw_fd(), None),
            Err(FileError::NotAFile)
        );
        assert_eq!(basket.add_open("gone", -1, None), Err(FileError::NotThere));
        assert_eq!(basket.add_path("/nowhere/at/all"), Err(FileError::NotThere));
    }
}
