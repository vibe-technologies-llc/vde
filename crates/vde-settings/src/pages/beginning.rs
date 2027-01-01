use std::{rc::Rc, thread};

use vde_programs::{Beginner, Beginners, Entry};
use vde_toolkit::{Before, Desk, Element, Post, Resting, Setting, Tone, Typing, widgets::Icon};
use vde_words::common;

use crate::{Message, faces::Faces, sheet::heading, words, writing::Write};

#[derive(Clone, Debug)]
pub enum Asked {
    Turn(String, bool),
    TakeAway(String),
    Look(String),
    Add(Box<Entry>),
    Found(Box<Found>),
    Done(Vec<Beginner>, Option<String>),
}

#[derive(Clone, Debug)]
pub struct Found {
    kept: Option<Beginners>,
    all: Vec<Beginner>,
    programs: Vec<Entry>,
}

#[derive(Default)]
pub struct Beginning {
    all: Vec<Beginner>,
    programs: Vec<Entry>,
    sought: String,
    kept: Option<Beginners>,
    under_way: usize,
}

impl Beginning {
    pub fn look(&mut self, post: &Post<Message>) {
        self.sought.clear();
        Self::look_in(Beginners::of_the_person, post);
    }

    fn look_in(kept: impl FnOnce() -> Option<Beginners> + Send + 'static, post: &Post<Message>) {
        let post = post.clone();

        thread::spawn(move || {
            let kept = kept();
            let found = Found {
                all: kept.as_ref().map(Beginners::all).unwrap_or_default(),
                programs: vde_programs::all(),
                kept,
            };

            post.send(Message::Beginning(Asked::Found(Box::new(found))))
        });
    }

    pub fn take(
        &mut self,
        asked: Asked,
        keeper: Option<&Resting<Write>>,
        desk: &mut Desk<Message>,
    ) {
        match &asked {
            Asked::Found(found) => {
                self.kept.clone_from(&found.kept);
                self.programs.clone_from(&found.programs);

                if self.under_way == 0 {
                    self.all.clone_from(&found.all);
                }

                return;
            }

            Asked::Done(all, why) => {
                self.under_way = self.under_way.saturating_sub(1);

                if self.under_way == 0 {
                    self.all.clone_from(all);
                }

                if let Some(why) = why {
                    desk.say(why.clone());
                }

                return;
            }

            Asked::Look(sought) => {
                self.sought.clone_from(sought);
                return;
            }

            Asked::Turn(id, is_on) => {
                if let Some(one) = self.all.iter_mut().find(|one| one.entry.id == *id) {
                    one.is_on = *is_on;
                }
            }

            Asked::TakeAway(id) => self.all.retain(|one| one.entry.id != *id),

            Asked::Add(entry) => {
                self.sought.clear();
                self.all.push(Beginner {
                    entry: (**entry).clone(),
                    is_on: true,
                });
            }
        }

        if let Some((kept, keeper)) = self.kept.clone().zip(keeper) {
            self.under_way += 1;
            keeper.keep(Write::Beginning(kept, asked));
        }
    }

    pub fn view(&self, faces: &Faces) -> Element<Message> {
        const ABOVE_A_NAME: f32 = 4.0;

        let search = Element::Typing(Typing {
            key: "beginning".to_owned(),
            text: self.sought.clone(),
            unless_typed: words::beginning_add_program().to_owned(),
            icon: Some(Icon::Search),
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(|sought| Message::Beginning(Asked::Look(sought))),
            entered: None,
        });
        let found: Vec<Element<Message>> = self
            .found()
            .map(|entry| {
                let means = Message::Beginning(Asked::Add(Box::new(entry.clone())));

                let row = Element::setting(
                    &entry.name,
                    &entry.about,
                    Setting::Press {
                        text: words::beginning_add().to_owned(),
                        means: Some(means),
                    },
                    None,
                );

                faces.beside(Some(entry), row)
            })
            .collect();
        let mut parts = vec![search];

        if !found.is_empty() {
            parts.push(Element::Rows(found));
        }

        parts.push(Element::gap(ABOVE_A_NAME));
        parts.push(heading(words::beginning_starts_by_itself()));
        parts.push(if self.all.is_empty() {
            Element::toned(common::none(), Tone::Faint)
        } else {
            Element::Rows(
                self.all
                    .iter()
                    .map(|one| self.line_of(one, faces))
                    .collect(),
            )
        });
        Element::column(parts)
    }

    fn line_of(&self, Beginner { entry, is_on }: &Beginner, faces: &Faces) -> Element<Message> {
        let turned = Message::Beginning(Asked::Turn(entry.id.clone(), !is_on));
        let switch = Setting::Switch {
            is_on: *is_on,
            turned,
        };
        let is_ones_own = self
            .kept
            .as_ref()
            .is_some_and(|kept| kept.can_be_taken_away(&entry.id));

        let row = if is_ones_own {
            let means = Message::Beginning(Asked::TakeAway(entry.id.clone()));

            let take_away = Before {
                icon: Icon::Trash,
                told: words::beginning_take_off().to_owned(),
                means,
            };

            Element::setting_after(take_away, &entry.name, &entry.about, switch)
        } else {
            Element::setting(&entry.name, &entry.about, switch, None)
        };

        faces.beside(Some(entry), row)
    }

    fn found(&self) -> impl Iterator<Item = &Entry> {
        const MOST: usize = 8;

        let sought = self.sought.trim().to_lowercase();
        let is_sought = !sought.is_empty();

        self.programs
            .iter()
            .filter(move |entry| is_sought && entry.name.to_lowercase().contains(&sought))
            .filter(|entry| {
                self.all
                    .iter()
                    .all(|beginner| beginner.entry.id != entry.id)
            })
            .take(MOST)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, sync::mpsc::channel, thread, time::Duration};

    use rustix::fs::{CWD, FileType, Mode, mknodat};
    use vde_programs::{Beginner, Beginners, Entry};
    use vde_toolkit::{Desk, Resting};

    use super::{Asked, Beginning};
    use crate::{Message, writing::Write};

    #[test]
    fn what_begins_is_read_and_written_off_the_thread_that_draws() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let folder = env::temp_dir().join(format!("vde-settings-begins-{}", process::id()));
        let file = folder.join("chat.desktop");
        let entry = "[Desktop Entry]\nType=Application\nName=Chat\nExec=true\n";

        fs::create_dir_all(&folder).unwrap();
        mknodat(CWD, &file, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();

        let mut desk = Desk::<Message>::default();

        let post = desk.post();
        let kept = Beginners::in_folders(folder.clone(), Vec::new());
        let (done, is_done) = channel();

        thread::spawn(move || {
            Beginning::look_in(|| Some(kept), &post);
            done.send(())
        });

        assert_eq!(is_done.recv_timeout(PATIENCE), Ok(()));

        fs::write(&file, entry).unwrap();

        let mut beginning = Beginning::default();
        let Some(Message::Beginning(found @ Asked::Found(_))) = desk.next_posted(PATIENCE) else {
            panic!("nothing was found");
        };

        fs::remove_file(&file).unwrap();
        fs::write(&file, entry).unwrap();
        beginning.take(found, None, &mut desk);

        assert_eq!(beginning.all.len(), 1);

        let keeper = Resting::after(PATIENCE * 60, |waiting: Vec<Write>| {
            for write in waiting {
                if let Write::Beginning(kept, Asked::Turn(id, is_on)) = write {
                    kept.turn(&id, is_on).unwrap();
                }
            }
        });

        beginning.take(
            Asked::Turn("chat".to_owned(), false),
            Some(&keeper),
            &mut desk,
        );

        assert!(!beginning.all[0].is_on);
        assert_eq!(fs::read_to_string(&file).unwrap(), entry);

        drop(keeper);

        assert_ne!(fs::read_to_string(&file).unwrap(), entry);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_program_is_found_by_its_name_unless_it_begins_already() {
        let program = |name: &str| Entry::of_a_command(name.to_owned(), name.to_owned());
        let mut beginning = Beginning {
            all: vec![Beginner {
                entry: program("Chat"),
                is_on: true,
            }],
            programs: ["Chat", "Chart", "Mail"].map(program).into(),
            ..Beginning::default()
        };
        let found = |beginning: &Beginning| {
            beginning
                .found()
                .map(|entry| entry.name.clone())
                .collect::<Vec<_>>()
        };

        assert!(found(&beginning).is_empty());

        beginning.sought = " cha".to_owned();

        assert_eq!(found(&beginning), ["Chart"]);
    }
}
