use std::{
    iter,
    path::PathBuf,
    sync::mpsc::{Sender, channel},
    thread,
};

use vde_toolkit::{
    config::{self, Settings},
    syntax::Language,
};

use crate::{recent::Recent, remembered::Remembered, words};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keep {
    Settings {
        before: config::Editor,
        now: config::Editor,
    },
    Language {
        path: PathBuf,
        language: Option<Language>,
    },
    Opened {
        path: PathBuf,
        at: i64,
    },
}

#[derive(Debug)]
pub struct Keeper(Sender<Keep>);

impl Keeper {
    pub fn started(
        remembered_at: Option<PathBuf>,
        recent_at: Option<PathBuf>,
        settings_at: Option<PathBuf>,
        failed: impl Fn(String) + Send + 'static,
    ) -> Self {
        let (chosen, to_keep) = channel::<Keep>();

        thread::spawn(move || {
            while let Ok(first) = to_keep.recv() {
                let mut editor: Option<(config::Editor, config::Editor)> = None;

                for keep in iter::once(first).chain(to_keep.try_iter()) {
                    match keep {
                        Keep::Settings { before, now } => {
                            editor = Some((editor.map_or(before, |(first, _)| first), now));
                        }

                        Keep::Language { path, language } => {
                            let Some(place) = &remembered_at else {
                                continue;
                            };
                            let mut remembered = Remembered::load_from(place);

                            remembered.remember(&path, language);

                            if let Err(error) = remembered.save_to(place) {
                                failed(words::language_not_kept(vde_words::reason(&error)));
                            }
                        }

                        Keep::Opened { path, at } => {
                            let Some(place) = &recent_at else {
                                continue;
                            };
                            let mut recent = Recent::load_from(place);

                            recent.add(&path, at);

                            if let Err(error) = recent.save_to(place) {
                                failed(words::recent_not_kept(vde_words::reason(&error)));
                            }
                        }
                    }
                }

                let kept = editor.map(|(before, now)| {
                    let change = |settings: &mut Settings| {
                        settings.editor = with_what_changed(settings.editor, before, now);
                    };

                    match &settings_at {
                        Some(place) => Settings::change_at(place, change),
                        None => Settings::change(change),
                    }
                });

                if let Some(Err(error)) = kept {
                    failed(words::this_not_kept(vde_words::reason(&error)));
                }
            }
        });

        Self(chosen)
    }

    #[cfg(test)]
    pub const fn over(sender: Sender<Keep>) -> Self {
        Self(sender)
    }

    pub fn keep(&self, keep: Keep) -> bool {
        self.0.send(keep).is_ok()
    }
}

fn with_what_changed(
    kept: config::Editor,
    before: config::Editor,
    now: config::Editor,
) -> config::Editor {
    fn newest<T: PartialEq>(kept: T, before: &T, now: T) -> T {
        if now == *before { kept } else { now }
    }

    config::Editor {
        wraps: newest(kept.wraps, &before.wraps, now.wraps),
        is_numbered: newest(kept.is_numbered, &before.is_numbered, now.is_numbered),
        zoom: newest(kept.zoom, &before.zoom, now.zoom),
        tab_width: newest(kept.tab_width, &before.tab_width, now.tab_width),
        uses_spaces: newest(kept.uses_spaces, &before.uses_spaces, now.uses_spaces),
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::config;

    use super::with_what_changed;

    #[test]
    fn a_window_that_knows_an_older_size_does_not_take_back_the_new_one() {
        let usual = config::Editor::default();
        let larger = config::Editor { zoom: 150, ..usual };
        let wrapped = config::Editor {
            wraps: !usual.wraps,
            ..usual
        };

        assert_eq!(
            with_what_changed(larger, usual, wrapped),
            config::Editor {
                zoom: 150,
                ..wrapped
            }
        );
    }
}
