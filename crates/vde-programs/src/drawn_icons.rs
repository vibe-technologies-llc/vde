use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, OnceLock},
    thread,
};

use parking_lot::{Condvar, Mutex};
use vde_core::{Picture, Pixels, Size};

use crate::{
    icons::{Dress, Shelf},
    mimes::{FOLDER, Mimes},
};

pub const FINER: u32 = 2;

pub type Kinds = LazyLock<Mimes>;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WantedIcon {
    pub name: String,
    pub side: u32,
}

#[derive(Debug, Default)]
struct Asked {
    icons: Vec<WantedIcon>,
    dress: Dress,
    is_over: bool,
}

#[derive(Debug, Default)]
struct Asks(Arc<(Mutex<Asked>, Condvar)>);

#[derive(Debug, Default)]
struct Kept {
    known: HashMap<WantedIcon, Option<Picture>>,
    drawn_last: HashMap<String, WantedIcon>,
    on_their_way: HashSet<WantedIcon>,
}

#[derive(Debug, Default)]
pub struct DrawnIcons {
    kept: RefCell<Kept>,
    asked: Asks,
}

impl WantedIcon {
    pub fn at(name: impl Into<String>, side: u32) -> Self {
        Self {
            name: name.into(),
            side: side * FINER,
        }
    }
}

impl Kept {
    fn meanwhile(&self, wanted: &WantedIcon) -> Option<Picture> {
        let last = self.drawn_last.get(&wanted.name)?;

        self.known.get(last)?.clone()
    }

    fn nothing_yet(&self, wanted: &WantedIcon) -> Option<Picture> {
        static UNSEEN: OnceLock<Picture> = OnceLock::new();
        const SIZE: Size = Size {
            width: 1,
            height: 1,
        };

        self.on_their_way
            .contains(wanted)
            .then(|| UNSEEN.get_or_init(|| Pixels::clear(SIZE).into()).clone())
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        self.0.0.lock().is_over = true;
        self.0.1.notify_all();
    }
}

impl DrawnIcons {
    pub fn drawn_by(
        mimes: &Arc<Kinds>,
        told: impl Fn(WantedIcon, Option<Picture>) -> bool + Send + 'static,
    ) -> Self {
        let icons = Self::default();
        let (asked, mimes) = (Arc::clone(&icons.asked.0), Arc::clone(mimes));

        thread::spawn(move || draw(&asked, &mimes, &told));
        icons
    }

    pub fn dress(&self, dress: Dress) {
        let mut asked = self.asked.0.0.lock();

        if asked.dress != dress {
            asked.dress = dress;
            *self.kept.borrow_mut() = Kept::default();
        }
    }

    pub fn of(&self, wanted: WantedIcon) -> Option<Picture> {
        let mut kept = self.kept.borrow_mut();

        if let Some(picture) = kept.known.get(&wanted).cloned() {
            return picture
                .or_else(|| kept.meanwhile(&wanted))
                .or_else(|| kept.nothing_yet(&wanted));
        }

        kept.on_their_way.insert(wanted.clone());
        kept.known.insert(wanted.clone(), None);

        let meanwhile = kept
            .meanwhile(&wanted)
            .or_else(|| kept.nothing_yet(&wanted));

        self.asked.0.0.lock().icons.push(wanted);
        self.asked.0.1.notify_one();
        meanwhile
    }

    pub fn learn(&self, wanted: WantedIcon, picture: Option<Picture>) {
        let mut kept = self.kept.borrow_mut();

        kept.on_their_way.remove(&wanted);

        if picture.is_some() {
            kept.drawn_last.insert(wanted.name.clone(), wanted.clone());
        }

        kept.known.insert(wanted, picture);
    }
}

fn draw(
    asked: &(Mutex<Asked>, Condvar),
    mimes: &Mimes,
    told: &impl Fn(WantedIcon, Option<Picture>) -> bool,
) {
    let mut icons = Shelf::default();

    loop {
        let (wanted, dress) = {
            let mut asking = asked.0.lock();

            loop {
                if asking.is_over {
                    return;
                }

                if let Some(wanted) = asking.icons.pop() {
                    break (wanted, asking.dress.clone());
                }

                asked.1.wait(&mut asking);
            }
        };
        let icons = icons.icons(&dress);
        let sides = [wanted.side / FINER, wanted.side];

        let picture = names_of(&wanted.name, mimes)
            .iter()
            .find_map(|name| icons.drawn_for(None, name, &sides));

        if !told(wanted, picture) {
            return;
        }
    }
}

fn names_of(name: &str, mimes: &Mimes) -> Vec<String> {
    if name == FOLDER {
        vec!["folder".to_owned(), "inode-directory".to_owned()]
    } else if name.contains('/') && !name.starts_with('/') {
        mimes.icons_of(name)
    } else {
        vec![name.to_owned()]
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Picture, Pixels, Size};

    use super::{DrawnIcons, WantedIcon};
    use crate::icons::Dress;

    fn drawn(side: i32) -> Picture {
        Pixels::clear(Size {
            width: side,
            height: side,
        })
        .into()
    }

    fn icon(side: u32) -> WantedIcon {
        WantedIcon {
            name: "folder".to_owned(),
            side,
        }
    }

    #[test]
    fn an_icon_is_asked_for_once_and_kept_until_the_theme_changes() {
        let icons = DrawnIcons::default();
        let width = || icons.of(icon(1)).map(|picture| picture.size.width);

        assert_eq!(width(), Some(1));
        assert_eq!(width(), Some(1));
        assert_eq!(icons.asked.0.0.lock().icons.len(), 1);

        icons.learn(icon(1), Some(drawn(2)));

        assert_eq!(width(), Some(2));

        icons.dress(Dress {
            theme: Some("other".to_owned()),
            ..Dress::default()
        });

        assert_eq!(width(), Some(1));
    }

    #[test]
    fn the_place_of_an_icon_stays_empty_until_it_is_known_that_there_is_none() {
        let icons = DrawnIcons::default();

        assert!(icons.of(icon(32)).is_some());

        icons.learn(icon(32), None);

        assert_eq!(icons.of(icon(32)), None);
    }

    #[test]
    fn an_icon_wanted_at_a_new_size_is_shown_at_the_old_one_until_it_is_drawn() {
        let icons = DrawnIcons::default();
        let width = |side| icons.of(icon(side)).map(|picture| picture.size.width);

        assert_eq!(width(4), Some(1));

        icons.learn(icon(4), Some(drawn(4)));

        assert_eq!(width(2), Some(4));
        assert_eq!(width(2), Some(4));
        assert_eq!(icons.asked.0.0.lock().icons.len(), 2);

        icons.learn(icon(2), Some(drawn(2)));

        assert_eq!(width(2), Some(2));
    }
}
