use std::{
    env,
    process::{Child, Command},
    sync::Arc,
    time::Duration,
};

use vde_config::{Lock, Screen, Settings, Trial};
use vde_programs::{Beginners, Mimes, Openers};
use vde_toolkit::{Post, Resting};

use crate::{
    Message,
    colour_profiles::{self, Checked},
    keeping,
    pages::{
        beginning,
        defaults::{self, Kind},
    },
    sheet::Change,
    words,
};

#[derive(Debug)]
pub enum Write {
    Change(Change),
    ColourProfile(String, Checked),
    ReadAgain,
    Usual(Kind, String),
    UsualType(String, String),
    ForgetType(String, Arc<Mimes>),
    Terminal(String),
    Beginning(Beginners, beginning::Asked),
}

enum Asked {
    Change(Change),
    ColourProfile(String, Checked),
}

struct Writer<L> {
    lock: L,
    asking: Option<Child>,
    post: Post<Message>,
}

impl<L: Fn() -> vde_config::Result<Lock>> Writer<L> {
    fn write(&mut self, waiting: Vec<Write>) {
        let mut changes = Vec::new();
        let mut reads_again = false;

        for write in waiting {
            match write {
                Write::Change(change) => changes.push(Asked::Change(change)),

                Write::ColourProfile(screen, profile) => {
                    changes.push(Asked::ColourProfile(screen, profile));
                }

                Write::ReadAgain => reads_again = true,
                Write::Usual(kind, id) => self
                    .tell_of_the_defaults(Openers::default().make_usual_for(kind.written(), &id)),

                Write::UsualType(mime, id) => {
                    self.tell_of_the_defaults(Openers::default().make_usual(&mime, &id));
                }

                Write::ForgetType(mime, mimes) => {
                    self.tell_of_the_defaults(Openers::default().take_back(&mime, &mimes));
                }

                Write::Terminal(id) => {
                    self.tell_of_the_defaults(vde_programs::choose_the_terminal(&id));
                }

                Write::Beginning(kept, asked) => self.begin_with(&kept, asked),
            }
        }

        if reads_again || !changes.is_empty() {
            self.keep(changes);
        }
    }

    fn change_of(&self, asked: Asked, lock: &Lock) -> Option<Change> {
        match asked {
            Asked::Change(change) => Some(change),

            Asked::ColourProfile(screen, profile) => {
                match colour_profiles::kept_in(&lock.profiles_folder(), &profile) {
                    Ok(name) => Some(Change::by(move |settings| {
                        settings.screens.entry(screen.clone()).or_default().profile =
                            Some(name.clone());
                    })),

                    Err(error) => {
                        self.post
                            .send(Message::Failed(words::not_saved(vde_words::reason(&error))));
                        None
                    }
                }
            }
        }
    }

    fn keep(&mut self, asked: Vec<Asked>) {
        let count = asked.len();

        let kept = (self.lock)().and_then(|lock| {
            if count == 0 {
                return self.tell_what_is_kept(count, lock.read());
            }

            let changes: Vec<Change> = asked
                .into_iter()
                .filter_map(|asked| self.change_of(asked, &lock))
                .collect();
            let all = Change::by(move |settings| {
                for change in &changes {
                    change.make(settings);
                }
            });

            let (settings, trial) = keep_under(&lock, &all)?;
            let Some(trial) = trial else {
                return self.tell_what_is_kept(count, Ok(settings));
            };

            end(self.asking.take());

            let asking =
                env::current_exe().and_then(|own| Command::new(own).arg(keeping::ASKED_BY).spawn());

            match asking {
                Ok(asking) => {
                    self.asking = Some(asking);
                    self.tell_what_is_kept(count, Ok(settings))
                }

                Err(error) => {
                    eprintln!("vde-settings: nobody asks about the screens: {error}");
                    drop(lock);
                    trial.take_back()?;
                    self.tell_what_is_kept(count, (self.lock)().and_then(|lock| lock.read()))
                }
            }
        });

        if let Err(error) = kept {
            let told = words::not_saved(vde_words::reason(&error));

            self.post.send(Message::Kept(count, Err(told)));
        }
    }

    fn tell_what_is_kept(
        &self,
        count: usize,
        kept: vde_config::Result<Settings>,
    ) -> vde_config::Result<()> {
        let settings = Box::new(kept?);

        self.post.send(Message::Kept(count, Ok(settings)));
        Ok(())
    }

    fn tell_of_the_defaults(&self, kept: vde_programs::Result<()>) {
        if let Err(error) = kept {
            self.post
                .send(Message::Failed(words::not_saved(vde_words::reason(&error))));
            self.post
                .send(Message::Defaults(defaults::Defaults::loaded()));
        }
    }

    fn begin_with(&self, kept: &Beginners, asked: beginning::Asked) {
        let done = match asked {
            beginning::Asked::Turn(id, is_on) => kept.turn(&id, is_on),
            beginning::Asked::TakeAway(id) => kept.take_away(&id),
            beginning::Asked::Add(entry) => kept.add(&entry),
            _ => Ok(()),
        };
        let why = done.err().map(|error| error.to_string());

        self.post
            .send(Message::Beginning(beginning::Asked::Done(kept.all(), why)));
    }
}

pub fn writing(
    lock: impl Fn() -> vde_config::Result<Lock> + Send + 'static,
    post: Post<Message>,
) -> Resting<Write> {
    const PACE: Duration = Duration::from_millis(30);

    let mut writer = Writer {
        lock,
        asking: None,
        post,
    };

    Resting::paced(PACE, move |waiting| writer.write(waiting))
}

fn keep_under(lock: &Lock, change: &Change) -> vde_config::Result<(Settings, Option<Trial>)> {
    let mut settings = lock.read()?;

    let before = settings.screens.clone();

    change.make(&mut settings);

    let usual = Screen::default();
    let may_not_be_seen = settings
        .screens
        .iter()
        .any(|(name, screen)| screen.may_not_be_seen_as(before.get(name).unwrap_or(&usual)));
    let trial = if may_not_be_seen {
        let trial = lock.trial();

        trial.begin(&before)?;
        Some(trial)
    } else {
        None
    };

    lock.write(&settings)?;

    if let Ok(held) = lock.trial().held() {
        colour_profiles::drop_the_unnamed(
            &lock.profiles_folder(),
            &before,
            &[&settings.screens, &held],
        );
    }
    Ok((settings, trial))
}

pub fn end(child: Option<Child>) {
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_config::{Lock, Screen, Settings, Stands};
    use vde_core::{Edge, Point};
    use vde_theme::Appearance;

    use super::keep_under;
    use crate::sheet::Change;

    #[test]
    fn a_change_by_another_between_two_changes_survives() {
        let folder = env::temp_dir().join(format!("vde-settings-keep-{}", process::id()));
        let path = folder.join("settings.toml");
        let first = Change::by(|settings| settings.appearance = Appearance::Light);
        let second = Change::by(|settings| settings.desks.count = 6);

        let (after_first, trial) = keep_under(&Lock::on(&path).unwrap(), &first).unwrap();

        assert!(trial.is_none());
        assert_eq!(after_first.appearance, Appearance::Light);

        Settings::change_at(&path, |settings| settings.panel.edge = Edge::Top).unwrap();

        let (after_second, trial) = keep_under(&Lock::on(&path).unwrap(), &second).unwrap();

        assert!(trial.is_none());
        assert_eq!(after_second.appearance, Appearance::Light);
        assert_eq!(after_second.panel.edge, Edge::Top);
        assert_eq!(after_second.desks.count, 6);
        assert_eq!(Settings::read(&path).unwrap(), after_second);

        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_trial_keeps_the_screens_from_the_file_not_an_older_copy() {
        let folder = env::temp_dir().join(format!("vde-settings-trial-{}", process::id()));
        let path = folder.join("settings.toml");
        let scaled = Screen {
            scale: Some(1.5),
            ..Screen::default()
        };

        Settings::change_at(&path, |settings| {
            settings.screens.insert("DP-1".to_owned(), scaled.clone());
        })
        .unwrap();

        let turn_off = Change::by(|settings| {
            settings.screens.entry("DP-1".to_owned()).or_default().is_on = false;
        });
        let (after, trial) = keep_under(&Lock::on(&path).unwrap(), &turn_off).unwrap();
        let trial = trial.expect("a trial for turning off a screen");

        assert!(!after.screens["DP-1"].is_on);
        assert!(trial.is_on());

        trial.take_back().unwrap();

        assert_eq!(Settings::read(&path).unwrap().screens["DP-1"], scaled);

        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn screens_that_stand_elsewhere_are_asked_about_and_go_back_together() {
        let folder = env::temp_dir().join(format!("vde-settings-stands-{}", process::id()));
        let path = folder.join("settings.toml");
        let arrange = Change::by(|settings| {
            for (name, x) in [("DP-1", 2560), ("DP-2", 0)] {
                settings.screens.entry(name.to_owned()).or_default().stands =
                    Some(Stands::At(Point { x, y: 0 }));
            }
        });

        let (after, trial) = keep_under(&Lock::on(&path).unwrap(), &arrange).unwrap();
        let trial = trial.expect("a trial for screens that stand elsewhere");

        assert_eq!(Settings::read(&path).unwrap().screens, after.screens);

        trial.take_back().unwrap();

        let screens = Settings::read(&path).unwrap().screens;

        assert!(screens.values().all(|screen| screen.stands.is_none()));

        let (_, trial) = keep_under(&Lock::on(&path).unwrap(), &arrange).unwrap();

        trial.unwrap().keep().unwrap();

        let (_, trial) = keep_under(&Lock::on(&path).unwrap(), &arrange).unwrap();

        assert!(trial.is_none());

        let _ = fs::remove_dir_all(&folder);
    }
}
