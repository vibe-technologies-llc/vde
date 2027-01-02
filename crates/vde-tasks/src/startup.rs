use std::{
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use vde_core::Picture;
use vde_programs::{Beginner, Beginners, Dress, Shelf};
use vde_toolkit::Post;

use crate::app::Message;

#[derive(Clone, Debug)]
pub struct Starter {
    pub id: String,
    pub name: String,
    pub command: String,
    pub is_on: bool,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Look(Dress),
    Turn(String, bool, Dress),
}

#[derive(Default)]
pub struct Startup {
    pub all: Option<Arc<[Starter]>>,
    keeper: Option<Sender<Asked>>,
}

impl Startup {
    pub fn asks(&mut self, asked: Asked, post: impl FnOnce() -> Post<Message>) {
        let keeper = self
            .keeper
            .get_or_insert_with(|| begins(of_the_person, post()));

        let _ = keeper.send(asked);
    }

    #[cfg(test)]
    pub fn kept_in(beginners: Beginners, post: Post<Message>) -> Self {
        Self {
            keeper: Some(begins(move || Some(beginners), post)),
            ..Self::default()
        }
    }

    pub fn is_turned(&mut self, id: &str, is_on: bool) {
        self.all = self.all.as_ref().map(|all| {
            all.iter()
                .cloned()
                .map(|starter| Starter {
                    is_on: if starter.id == id {
                        is_on
                    } else {
                        starter.is_on
                    },
                    ..starter
                })
                .collect()
        });
    }
}

fn of_the_person() -> Option<Beginners> {
    (!cfg!(test)).then(Beginners::of_the_person).flatten()
}

fn begins(
    kept: impl FnOnce() -> Option<Beginners> + Send + 'static,
    post: Post<Message>,
) -> Sender<Asked> {
    let (asks, asked) = channel();

    thread::spawn(move || keeps(kept(), &asked, &post));
    asks
}

fn keeps(beginners: Option<Beginners>, asked: &Receiver<Asked>, post: &Post<Message>) {
    let mut shelf = Shelf::default();

    while let Ok(asked) = asked.recv() {
        let dress = match asked {
            Asked::Look(dress) => dress,

            Asked::Turn(id, is_on, dress) => {
                let turned = beginners
                    .as_ref()
                    .map_or(Ok(()), |beginners| beginners.turn(&id, is_on));

                if let Err(error) = turned {
                    post.send(Message::Failed(error.to_string()));
                }

                dress
            }
        };
        let all = beginners
            .iter()
            .flat_map(Beginners::all)
            .map(|beginner| starter(beginner, &dress, &mut shelf))
            .collect();

        if !post.send(Message::StartupApps(all)) {
            return;
        }
    }
}

fn starter(Beginner { entry, is_on }: Beginner, dress: &Dress, shelf: &mut Shelf) -> Starter {
    const SIDE: u32 = 64;

    let icon = entry.icon.as_deref().unwrap_or(&entry.id);

    Starter {
        picture: shelf.icons(dress).drawn(icon, SIDE),
        id: entry.id,
        name: entry.name,
        command: entry.command,
        is_on,
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process, sync::mpsc::channel, thread, time::Duration};

    use vde_programs::{Beginners, Dress};
    use vde_toolkit::{App, Desk};

    use super::{Asked, Starter, Startup, keeps};
    use crate::app::{Message, Page, Tasks};

    struct Folders(PathBuf);

    impl Folders {
        fn new() -> Self {
            let root = env::temp_dir().join(format!(
                "vde-tasks-startup-{}-{:?}",
                process::id(),
                thread::current().id()
            ));
            let _ = fs::remove_dir_all(&root);

            fs::create_dir_all(root.join("own")).unwrap();
            fs::create_dir_all(root.join("shared")).unwrap();
            fs::write(
                root.join("shared/tidepool.desktop"),
                "[Desktop Entry]\nType=Application\nName=Tidepool\nExec=tidepool --hidden\n",
            )
            .unwrap();
            Self(root)
        }

        fn beginners(&self) -> Beginners {
            Beginners::in_folders(self.0.join("own"), vec![self.0.join("shared")])
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_app_that_is_turned_off_stays_listed_and_is_turned_on_again() {
        let folders = Folders::new();
        let listed = |asked: Vec<Asked>| -> Vec<Starter> {
            let (asks, heard) = channel();
            let desk = Desk::default();
            let many = asked.len();

            for asked in asked {
                asks.send(asked).unwrap();
            }

            drop(asks);
            keeps(Some(folders.beginners()), &heard, &desk.post());

            (0..many)
                .filter_map(|_| match desk.next_posted(Duration::ZERO) {
                    Some(Message::StartupApps(all)) => Some(all.to_vec()),
                    _ => None,
                })
                .next_back()
                .unwrap()
        };
        let dress = Dress::default();

        let first = listed(vec![Asked::Look(dress.clone())]);

        assert_eq!(first.len(), 1);
        assert_eq!(
            (&*first[0].name, &*first[0].command, first[0].is_on),
            ("Tidepool", "tidepool --hidden", true)
        );

        let turn = |is_on| Asked::Turn("tidepool".to_owned(), is_on, dress.clone());

        assert!(!listed(vec![turn(false)])[0].is_on);
        assert!(folders.0.join("own/tidepool.desktop").exists());
        assert!(listed(vec![turn(true)])[0].is_on);
    }

    #[test]
    fn the_page_lists_what_starts_at_login_once_it_is_opened_and_turns_it_off() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let folders = Folders::new();
        let mut desk = Desk::default();
        let mut app = Tasks::default();

        app.startup = Startup::kept_in(folders.beginners(), desk.post());
        app.update(Message::Goes(Page::Startup), &mut desk);

        let listed = desk.next_posted(PATIENCE).unwrap();

        app.update(listed, &mut desk);

        assert!(app.startup.all.as_ref().unwrap()[0].is_on);

        app.update(
            Message::StartsAtLogin("tidepool".to_owned(), false),
            &mut desk,
        );

        assert!(!app.startup.all.as_ref().unwrap()[0].is_on);

        let turned = desk.next_posted(PATIENCE).unwrap();

        app.update(turned, &mut desk);

        assert!(!app.startup.all.as_ref().unwrap()[0].is_on);
    }
}
