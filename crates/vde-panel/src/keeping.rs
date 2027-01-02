use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    path::Path,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use vde_core::Picture;
use vde_picture::write_a_png;
use vde_toolkit::config::SeenIcon;

type Here = Vec<(SeenIcon, Option<Picture>)>;

#[derive(Default)]
pub struct Keeping {
    asks: Option<Sender<Here>>,
    kept_with_a_picture: HashMap<String, bool>,
}

impl Keeping {
    pub fn keep(&mut self, here: Here) {
        if !self.learns_from(&here) || cfg!(test) {
            return;
        }

        let asks = self.asks.get_or_insert_with(|| {
            let (asks, asked) = channel();

            thread::spawn(move || write_as_asked(&asked));
            asks
        });
        let _ = asks.send(here);
    }

    fn learns_from(&mut self, here: &Here) -> bool {
        let mut has_learned = false;

        for (seen, picture) in here {
            let had = self.kept_with_a_picture.get(&seen.id).copied();

            if had.is_none() || had == Some(false) && picture.is_some() {
                self.kept_with_a_picture
                    .insert(seen.id.clone(), picture.is_some());
                has_learned = true;
            }
        }

        has_learned
    }
}

fn write_as_asked(asked: &Receiver<Here>) {
    for here in asked {
        let Some(list) = SeenIcon::place() else {
            return;
        };

        if let Err(error) = written(&list, &here) {
            eprintln!("vde-panel: the icons on the taskbar are not remembered: {error}");
        }
    }
}

fn written(list: &Path, here: &Here) -> io::Result<()> {
    if let Some(folder) = list.parent() {
        fs::create_dir_all(folder)?;
    }

    for (seen, picture) in here {
        if let Some(picture) = picture {
            picture_written(&SeenIcon::picture_beside(list, &seen.id), picture)?;
        }
    }

    let seen: Vec<SeenIcon> = here.iter().map(|(seen, _)| seen.clone()).collect();

    SeenIcon::remember_at(list, &seen)
}

fn picture_written(path: &Path, picture: &Picture) -> io::Result<()> {
    let beside = path.with_added_extension("new");

    File::create(&beside)
        .and_then(|file| write_a_png(picture, file))
        .and_then(|()| fs::rename(&beside, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&beside);
        })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_core::{Picture, Pixels, Size};
    use vde_toolkit::config::SeenIcon;

    use super::{Keeping, picture_written};

    #[test]
    fn the_picture_of_an_icon_stays_whole_where_the_new_one_cannot_be_written() {
        let folder = env::temp_dir().join(format!("vde-panel-icons-{}", process::id()));
        let path = folder.join("chat.png");
        let picture = |side| {
            Picture::from(Pixels::clear(Size {
                width: side,
                height: side,
            }))
        };

        fs::create_dir_all(&folder).unwrap();
        picture_written(&path, &picture(4)).unwrap();

        let before = fs::read(&path).unwrap();

        fs::create_dir(path.with_added_extension("new")).unwrap();

        assert!(picture_written(&path, &picture(8)).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_program_is_written_down_once_and_again_once_its_picture_came() {
        let mut keeping = Keeping::default();
        let picture = Picture::from(Pixels::clear(Size {
            width: 1,
            height: 1,
        }));
        let chat = |name: &str, picture: Option<&Picture>| {
            let seen = SeenIcon {
                id: "chat".to_owned(),
                name: name.to_owned(),
            };

            vec![(seen, picture.cloned())]
        };

        assert!(keeping.learns_from(&chat("Parley", None)));
        assert!(!keeping.learns_from(&chat("Parley, 2 new", None)));
        assert!(keeping.learns_from(&chat("Parley", Some(&picture))));
        assert!(!keeping.learns_from(&chat("Parley", Some(&picture))));
        assert!(!keeping.learns_from(&chat("Parley", None)));
    }
}
