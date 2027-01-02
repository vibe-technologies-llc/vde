use std::{collections::HashMap, thread};

use vde_config::{Session, SessionPart};
use vde_core::Picture;
use vde_programs::{Beginner, Beginners, Entry};
use vde_toolkit::{
    Desk, Element, Item, Leaf, Post, Resting, Setting, Tone, in_a_card, widgets::Icon,
};

use crate::{
    Message, SettingsApp,
    faces::Faces,
    pages::parts::Part,
    sheet::{Change, Row, Sheet, to_choose_from},
    words,
    writing::Write,
};

pub const PROGRAM: &str = "program to start up";

struct Spoken {
    name: &'static str,
    gives: &'static str,
    lacks: &'static str,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Turn(String, bool),
    TakeAway(String),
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
    kept: Option<Beginners>,
    under_way: usize,
}

impl Beginning {
    #[cfg(test)]
    pub fn showing(all: Vec<Beginner>, programs: Vec<Entry>) -> Self {
        Self {
            all,
            programs,
            ..Self::default()
        }
    }

    pub fn look(&mut self, post: &Post<Message>) {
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

            Asked::Turn(id, is_on) => {
                if let Some(one) = self.all.iter_mut().find(|one| one.entry.id == *id) {
                    one.is_on = *is_on;
                }
            }

            Asked::TakeAway(id) => self.all.retain(|one| one.entry.id != *id),

            Asked::Add(entry) => {
                desk.leave_the_leaf();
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

    pub fn leaf(&self, faces: &Faces, sought: &str) -> Leaf<Message> {
        let options = self
            .to_add()
            .map(|entry| {
                let means = Message::Beginning(Asked::Add(Box::new(entry.clone())));

                (entry.name.clone(), (faces.of(Some(entry)), means))
            })
            .map(|(name, (picture, means))| (name, means, picture))
            .collect::<Vec<_>>();
        let pictures: HashMap<String, Option<Picture>> = options
            .iter()
            .map(|(name, _, picture)| (name.clone(), picture.clone()))
            .collect();
        let options = options
            .into_iter()
            .map(|(name, means, _)| (name, means))
            .collect();

        to_choose_from(
            options,
            sought,
            Some(Message::SeekInTheLeaf),
            |text, means| {
                Element::Item(Item {
                    icon: None,
                    picture: pictures.get(&text).cloned().flatten(),
                    text,
                    tone: Tone::Plain,
                    about: String::new(),
                    is_chosen: false,
                    means: Some(means),
                    menu: None,
                })
            },
        )
    }

    fn rows(&self, faces: &Faces) -> Vec<Row> {
        let all = self.all.iter().map(|one| self.row_of(one, faces));

        all.chain([Row::of(
            words::beginning_add_program(),
            words::beginning_add(),
            in_a_card::adding("add a startup app", words::beginning_add_program(), PROGRAM),
        )])
        .collect()
    }

    fn row_of(&self, Beginner { entry, is_on }: &Beginner, faces: &Faces) -> Row {
        const SIDE: f32 = 20.0;
        const BETWEEN: u16 = 12;

        let turned = Message::Beginning(Asked::Turn(entry.id.clone(), !is_on));
        let is_ones_own = self
            .kept
            .as_ref()
            .is_some_and(|kept| kept.can_be_taken_away(&entry.id));
        let take_away = is_ones_own.then(|| Message::Beginning(Asked::TakeAway(entry.id.clone())));
        let told = if is_ones_own {
            words::beginning_take_off()
        } else {
            words::beginning_of_the_system()
        };

        let parts = vec![
            in_a_card::pictured(faces.of(Some(entry)), Icon::Window, SIDE),
            Element::setting(
                entry.name.clone(),
                "",
                Setting::Switch {
                    is_on: *is_on,
                    turned,
                },
                None,
            ),
            in_a_card::taking_away(told, take_away),
        ];

        Row::of(&entry.name, &entry.about, Element::apart(BETWEEN, parts))
    }

    fn to_add(&self) -> impl Iterator<Item = &Entry> {
        self.programs.iter().filter(|entry| {
            self.all
                .iter()
                .all(|beginner| beginner.entry.id != entry.id)
        })
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, part: Option<Part>) {
    if part == Some(Part::Components) {
        fill_the_parts(sheet);
        return;
    }

    let again = sheet.switch(
        words::beginning_opens_again(),
        words::beginning_opens_again_about(),
        |settings| &mut settings.windows.come_back,
    );

    sheet.group("", app.beginning.rows(&app.faces));
    sheet.group("", vec![again]);
}

fn fill_the_parts(sheet: &mut Sheet) {
    let session = sheet.now(|settings| &mut settings.session);
    let rows = SessionPart::ALL
        .into_iter()
        .map(|part| row_of_a_part(&session, part).with_a_sign(sign_of(part)))
        .collect();

    sheet.group("", rows);
    sheet.note(words::beginning_parts_always());
}

const fn sign_of(part: SessionPart) -> Icon {
    match part {
        SessionPart::Panel => Icon::Window,
        SessionPart::Launcher => Icon::Search,
        SessionPart::Wallpaper => Icon::Image,
        SessionPart::Notifications => Icon::Bell,
        SessionPart::Clipboard => Icon::Paste,
        SessionPart::Keyring => Icon::Key,
        SessionPart::DriveHealth => Icon::Drive,
        SessionPart::Phones => Icon::Phone,
        SessionPart::X11 => Icon::Windows,
    }
}

fn row_of_a_part(session: &Session, part: SessionPart) -> Row {
    let Spoken { name, gives, lacks } = spoken_of(part);

    if session.is_needed(part) {
        let about = words::part_launcher_is_needed();
        let stays = Setting::Told(words::part_stays_on().to_owned());

        return Row::of(name, about, Element::setting(name, about, stays, None));
    }

    let is_on = session.begins(part);
    let about = if is_on { gives } else { lacks };
    let turned = Change::by(move |settings| settings.session.turn(part));

    let undo = (!is_on).then(|| turned.clone().into());
    let control = Setting::Switch {
        is_on,
        turned: turned.into(),
    };

    Row::of(
        name,
        &format!("{gives} {lacks}"),
        Element::setting(name, about, control, undo),
    )
}

fn spoken_of(part: SessionPart) -> Spoken {
    let (name, gives, lacks) = match part {
        SessionPart::Panel => (
            words::part_taskbar(),
            words::part_taskbar_gives(),
            words::part_taskbar_lacks(),
        ),
        SessionPart::Launcher => (
            words::part_launcher(),
            words::part_launcher_gives(),
            words::part_launcher_lacks(),
        ),
        SessionPart::Wallpaper => (
            words::part_wallpaper(),
            words::part_wallpaper_gives(),
            words::part_wallpaper_lacks(),
        ),
        SessionPart::Notifications => (
            words::part_notifications(),
            words::part_notifications_gives(),
            words::part_notifications_lacks(),
        ),
        SessionPart::Clipboard => (
            words::part_clipboard(),
            words::part_clipboard_gives(),
            words::part_clipboard_lacks(),
        ),
        SessionPart::Keyring => (
            words::part_keyring(),
            words::part_keyring_gives(),
            words::part_keyring_lacks(),
        ),
        SessionPart::DriveHealth => (
            words::part_drive_health(),
            words::part_drive_health_gives(),
            words::part_drive_health_lacks(),
        ),
        SessionPart::Phones => (
            words::part_phones(),
            words::part_phones_gives(),
            words::part_phones_lacks(),
        ),
        SessionPart::X11 => (
            words::part_x11(),
            words::part_x11_gives(),
            words::part_x11_lacks(),
        ),
    };

    Spoken { name, gives, lacks }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, sync::mpsc::channel, thread, time::Duration};

    use rustix::fs::{CWD, FileType, Mode, mknodat};
    use vde_config::{Session, SessionPart};
    use vde_programs::{Beginner, Beginners, Entry};
    use vde_toolkit::{Desk, Element, Resting};

    use super::{Asked, Beginning, row_of_a_part, spoken_of};
    use crate::{Message, words, writing::Write};

    fn said_in_the_row_of(part: SessionPart, without: &[SessionPart]) -> String {
        let session = Session {
            without: without.to_vec(),
        };

        match row_of_a_part(&session, part).element {
            Element::Setting { about, .. } => about,
            _ => panic!("a part is a setting"),
        }
    }

    #[test]
    fn a_part_that_is_off_says_what_is_missing_without_it() {
        for part in SessionPart::ALL {
            let spoken = spoken_of(part);

            assert_ne!(spoken.gives, spoken.lacks);
            assert_eq!(said_in_the_row_of(part, &[]), spoken.gives);
            assert_eq!(said_in_the_row_of(part, &[part]), spoken.lacks);
        }

        assert_eq!(
            said_in_the_row_of(SessionPart::Launcher, &[SessionPart::Panel]),
            words::part_launcher_is_needed()
        );
    }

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
    fn a_program_that_starts_already_is_not_offered_again() {
        let program = |name: &str| Entry::of_a_command(name.to_owned(), name.to_owned());
        let beginning = Beginning {
            all: vec![Beginner {
                entry: program("Chat"),
                is_on: true,
            }],
            programs: ["Chat", "Chart", "Mail"].map(program).into(),
            ..Beginning::default()
        };
        let offered: Vec<&str> = beginning
            .to_add()
            .map(|entry| entry.name.as_str())
            .collect();

        assert_eq!(offered, ["Chart", "Mail"]);
    }
}
