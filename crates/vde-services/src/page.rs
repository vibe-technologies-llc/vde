#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use vde_asking::{Flaw, Stop, Value, Values};
use vde_core::Secret;
use vde_document::{Action, Document, Ending, Rope};
use vde_syntax::{Colouring, Language};
use vde_toolkit::{
    Desk, Post,
    widgets::{Icon, Question},
};
use vde_words::common;
use vde_work::{Asked as AskedAlong, Choosing, Rule, Sort, Wanted};

use crate::{Checked, Imported, Keeping, Known, Trade, words};

#[derive(Clone, Debug)]
pub enum Asked {
    Listed(Arc<[Listed]>),
    Open(String),
    Add,
    Import,
    Imported(Result<Box<Imported>, String>),
    Back,
    BackWithout,
    Write(Action),
    TypeName(String),
    TypeKey(String, Secret),
    ShowKey(String),
    KeyShown(String, Option<Secret>),
    Save,
    SaveAndLeave,
    Saved(Result<String, String>, Keeping),
    Try,
    Tried(Result<(), String>),
    Export,
    Failed(String),
    Remove,
    RemoveNow(String),
    Turn(String, bool),
    Coloured,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub is_on: bool,
    pub text: Arc<str>,
    pub checked: Result<Checked, Flaw>,
    pub keys: BTreeMap<String, Known>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Tried {
    #[default]
    Not,
    Working,
    Well,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Key {
    pub typed: Option<Secret>,
    pub is_shown: bool,
    pub is_shown_as_kept: bool,
    pub known: Known,
}

pub struct Opened {
    pub id: Option<String>,
    pub document: Document,
    pub checked: Result<Checked, Flaw>,
    pub last_good: Checked,
    pub keys: BTreeMap<String, Key>,
    pub tried: Tried,
    pub colouring: Option<Colouring>,
    pub is_saving: bool,
    pub leaves_once_saved: bool,
    pub said: Option<String>,
    begun: String,
    saved: String,
}

pub struct Services {
    pub trade: Trade,
    pub listed: Option<Arc<[Listed]>>,
    pub opened: Option<Opened>,
    pub said: Option<String>,
}

impl Listed {
    pub fn name(&self) -> &str {
        self.checked
            .as_ref()
            .map_or(&self.id, |checked| &checked.name)
    }

    pub fn lacks_a_key(&self) -> bool {
        self.keys.values().any(|known| *known == Known::Missing)
    }

    pub fn can_be_used(&self) -> bool {
        self.is_on && self.checked.is_ok()
    }
}

impl Key {
    fn forgets_what_was_kept(&mut self) {
        if self.is_shown_as_kept {
            self.typed = None;
            self.is_shown = false;
            self.is_shown_as_kept = false;
        }
    }
}

impl Opened {
    fn of(id: Option<String>, text: &str, trade: &Trade, colouring: Option<Colouring>) -> Self {
        let checked = (trade.checks)(text);

        Self {
            begun: text.to_owned(),
            saved: id.as_ref().map(|_| text.to_owned()).unwrap_or_default(),
            id,
            document: Document::of(Rope::from(text), Ending::default()),
            last_good: checked.clone().unwrap_or_default(),
            checked,
            keys: BTreeMap::new(),
            tried: Tried::Not,
            colouring,
            is_saving: false,
            leaves_once_saved: false,
            said: None,
        }
    }

    pub fn text(&self) -> String {
        let text = self.document.text();

        text.slice(0..text.len())
    }

    pub fn is_changed(&self) -> bool {
        self.text() != self.saved || self.has_typed_keys()
    }

    pub fn would_lose_something(&self) -> bool {
        self.text() != self.begun || self.has_typed_keys()
    }

    fn has_typed_keys(&self) -> bool {
        self.keys
            .values()
            .any(|key| key.typed.is_some() && !key.is_shown_as_kept)
    }

    pub fn can_be_saved(&self) -> bool {
        self.checked.is_ok() && !self.is_saving && self.is_changed()
    }

    pub fn line_of_the_flaw(&self) -> Option<usize> {
        self.checked.as_ref().err()?.line_in(&self.text())
    }

    fn is_checked_anew(&mut self, trade: &Trade) {
        self.checked = (trade.checks)(&self.text());
        self.tried = Tried::Not;
        self.said = None;

        if let Ok(checked) = &self.checked {
            if checked.hosts != self.last_good.hosts {
                for key in self.keys.values_mut() {
                    key.known = Known::Missing;
                    key.forgets_what_was_kept();
                }
            }

            self.last_good = checked.clone();
        }
    }
}

impl Services {
    pub const fn of(trade: Trade) -> Self {
        Self {
            trade,
            listed: None,
            opened: None,
            said: None,
        }
    }

    pub fn reads<M: From<Asked> + Send + 'static>(&self, post: &Post<M>) {
        let (trade, post) = (self.trade.clone(), post.clone());

        thread::spawn(move || post.send(Asked::Listed(listed(&trade)).into()));
    }

    pub fn leaves(&mut self) {
        self.opened = None;
        self.said = None;
    }

    pub fn usable(&self) -> impl Iterator<Item = &Listed> {
        self.listed
            .iter()
            .flat_map(|all| all.iter())
            .filter(|listed| listed.can_be_used())
    }

    pub fn take<M>(&mut self, asked: Asked, desk: &mut Desk<M>)
    where
        M: From<Asked> + Clone + Send + 'static,
    {
        match asked {
            Asked::Listed(listed) => self.hears_the_list(listed),
            Asked::Open(id) => self.opens(&id, &desk.post()),

            Asked::Add => {
                let example = self.trade.example;
                let colouring = coloured_by(desk.post());

                self.opened = Some(Opened::of(None, example, &self.trade, Some(colouring)));
            }

            Asked::Import => self.imports(desk),

            Asked::Imported(Ok(imported)) => {
                let colouring = coloured_by(desk.post());
                let mut opened = Opened::of(None, &imported.text, &self.trade, Some(colouring));

                for (name, secret) in imported.secrets {
                    opened.keys.entry(name).or_default().typed = Some(secret);
                }

                self.said = None;
                self.opened = Some(opened);
            }

            Asked::Imported(Err(why)) => self.said = Some(why),

            Asked::Back => match &self.opened {
                Some(opened) if opened.would_lose_something() => {
                    desk.ask(unsaved(opened));
                }

                _ => self.leaves(),
            },

            Asked::BackWithout => self.leaves(),

            Asked::Write(action) => {
                if let Some(opened) = &mut self.opened {
                    let before = opened.document.text().clone();

                    opened.document.apply(action);

                    if !before.is_the_same_as(opened.document.text()) {
                        opened.is_checked_anew(&self.trade);
                    }
                }
            }

            Asked::TypeName(name) => {
                if let Some(opened) = &mut self.opened
                    && let Ok(checked) = &opened.checked
                {
                    let written = toml::Value::String(name).to_string();

                    opened.document.replace(checked.name_at.clone(), &written);
                    opened.is_checked_anew(&self.trade);
                }
            }

            Asked::TypeKey(name, typed) => {
                if let Some(opened) = &mut self.opened {
                    let key = opened.keys.entry(name).or_default();

                    key.typed = (!typed.is_empty()).then_some(typed);
                    key.is_shown_as_kept = false;
                    opened.tried = Tried::Not;
                }
            }

            Asked::ShowKey(name) => self.shows_a_key(name, desk.post()),

            Asked::KeyShown(name, secret) => {
                if let Some(key) = self
                    .opened
                    .as_mut()
                    .and_then(|opened| opened.keys.get_mut(&name))
                    && key.is_shown
                    && key.typed.is_none()
                {
                    key.is_shown_as_kept = secret.is_some();
                    key.typed = secret;
                }
            }

            Asked::Save => self.saves(false, desk.post()),
            Asked::SaveAndLeave => self.saves(true, desk.post()),
            Asked::Saved(how, keeping) => self.is_saved(how, keeping, desk),
            Asked::Try => self.tries(desk.post()),

            Asked::Tried(how) => {
                if let Some(opened) = &mut self.opened
                    && opened.tried == Tried::Working
                {
                    opened.tried = match how {
                        Ok(()) => Tried::Well,
                        Err(why) => Tried::Failed(why),
                    };
                }
            }

            Asked::Export => self.exports(desk),

            Asked::Failed(why) => match &mut self.opened {
                Some(opened) => opened.said = Some(why),
                None => self.said = Some(why),
            },

            Asked::Remove => {
                if let Some(opened) = &self.opened
                    && let Some(id) = &opened.id
                {
                    desk.ask(
                        Question::new(
                            words::remove_question(&opened.last_good.name),
                            words::remove_about().to_owned(),
                            words::remove(),
                            M::from(Asked::RemoveNow(id.clone())),
                        )
                        .deletes(),
                    );
                }
            }

            Asked::RemoveNow(id) => {
                self.leaves();
                self.does(desk.post(), move |trade| {
                    trade
                        .shelf
                        .removes(&id)
                        .map_err(|error| error.to_string())?;
                    trade.keys.forgets(&id).map_err(|error| error.to_string())
                });
            }

            Asked::Turn(id, is_on) => {
                if let Some(listed) = &self.listed {
                    self.listed = Some(
                        listed
                            .iter()
                            .map(|one| Listed {
                                is_on: if one.id == id { is_on } else { one.is_on },
                                ..one.clone()
                            })
                            .collect(),
                    );
                }

                self.does(desk.post(), move |trade| {
                    trade
                        .shelf
                        .turns(&id, is_on)
                        .map_err(|error| error.to_string())
                });
            }

            Asked::Coloured => {}
        }
    }

    fn hears_the_list(&mut self, listed: Arc<[Listed]>) {
        if let Some(opened) = &mut self.opened
            && let Some(id) = &opened.id
            && let Some(now) = listed.iter().find(|one| one.id == *id)
        {
            for (name, known) in &now.keys {
                opened.keys.entry(name.clone()).or_default().known = *known;
            }
        }

        self.listed = Some(listed);
    }

    fn opens<M: From<Asked> + Send + 'static>(&mut self, id: &str, post: &Post<M>) {
        let Some(one) = self
            .listed
            .iter()
            .flat_map(|all| all.iter())
            .find(|one| one.id == id)
        else {
            return;
        };

        let mut opened = Opened::of(
            Some(one.id.clone()),
            &one.text,
            &self.trade,
            Some(coloured_by(post.clone())),
        );

        opened.keys = one
            .keys
            .iter()
            .map(|(name, known)| {
                let key = Key {
                    known: *known,
                    ..Key::default()
                };

                (name.clone(), key)
            })
            .collect();
        self.said = None;
        self.opened = Some(opened);
    }

    fn shows_a_key<M: From<Asked> + Send + 'static>(&mut self, name: String, post: Post<M>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let (id, hosts) = (opened.id.clone(), opened.last_good.hosts.clone());
        let key = opened.keys.entry(name.clone()).or_default();

        key.is_shown = !key.is_shown;

        if !key.is_shown {
            key.forgets_what_was_kept();
        }

        if key.is_shown
            && key.typed.is_none()
            && key.known != Known::Missing
            && let Some(id) = id
        {
            let keys = self.trade.keys.clone();

            thread::spawn(move || {
                let value = keys.value(&id, &name, &hosts).ok().flatten();

                post.send(Asked::KeyShown(name, value).into())
            });
        }
    }

    fn saves<M: From<Asked> + Send + 'static>(&mut self, leaves: bool, post: Post<M>) {
        let Some(opened) = self.opened.as_mut().filter(|opened| opened.can_be_saved()) else {
            return;
        };

        opened.is_saving = true;
        opened.leaves_once_saved = leaves;

        let (id, text, checked) = (opened.id.clone(), opened.text(), opened.last_good.clone());
        let typed: Vec<(String, Secret)> = opened
            .keys
            .iter()
            .filter(|(name, key)| {
                !key.is_shown_as_kept && checked.secrets.iter().any(|(known, _)| known == *name)
            })
            .filter_map(|(name, key)| Some((name.clone(), key.typed.clone()?)))
            .collect();
        let trade = self.trade.clone();

        thread::spawn(move || {
            let mut keeping = Keeping::InTheKeyring;

            let mut saves = || {
                let shelf = &trade.shelf;
                let id = match &id {
                    Some(id) => shelf.keeps(id, &text).map(|()| id.clone()),
                    None => shelf.adds(&checked.name, &text),
                }
                .map_err(|error| error.to_string())?;

                for (name, secret) in &typed {
                    let label = words::label_of_a_key(&checked.name);

                    keeping = trade
                        .keys
                        .keeps(label, (&id, name, &checked.hosts), secret)
                        .map_err(|_| words::key_not_kept().to_owned())?;
                }

                Ok(id)
            };

            let how = saves();

            post.send(Asked::Saved(how, keeping).into());
            post.send(Asked::Listed(listed(&trade)).into())
        });
    }

    fn is_saved<M>(&mut self, how: Result<String, String>, keeping: Keeping, desk: &mut Desk<M>) {
        let Some(opened) = &mut self.opened else {
            return;
        };

        opened.is_saving = false;

        match how {
            Ok(id) => {
                opened.id = Some(id);
                opened.saved = opened.text();
                opened.begun.clone_from(&opened.saved);

                for key in opened.keys.values_mut() {
                    key.forgets_what_was_kept();

                    if key.typed.take().is_some() {
                        key.is_shown = false;
                        key.known = match keeping {
                            Keeping::InTheKeyring => Known::Kept,
                            Keeping::UntilTheAppCloses => Known::UntilTheAppCloses,
                        };
                    }
                }

                if opened.leaves_once_saved {
                    self.leaves();
                }

                desk.say(words::saved());
            }

            Err(why) => opened.said = Some(why),
        }
    }

    fn tries<M: From<Asked> + Send + 'static>(&mut self, post: Post<M>) {
        let Some(opened) = self
            .opened
            .as_mut()
            .filter(|opened| opened.checked.is_ok() && opened.tried != Tried::Working)
        else {
            return;
        };

        opened.tried = Tried::Working;

        let (text, checked, id) = (
            opened.text(),
            opened.last_good.clone(),
            opened.id.clone().unwrap_or_default(),
        );
        let typed: BTreeMap<String, Secret> = opened
            .keys
            .iter()
            .filter_map(|(name, key)| Some((name.clone(), key.typed.clone()?)))
            .collect();
        let trade = self.trade.clone();

        thread::spawn(move || {
            let values = checked
                .secrets
                .iter()
                .map(|(name, label)| {
                    typed
                        .get(name)
                        .cloned()
                        .or_else(|| trade.keys.value(&id, name, &checked.hosts).ok().flatten())
                        .map(|secret| (name.clone(), Value::Secret(secret)))
                        .ok_or_else(|| words::key_missing(label))
                })
                .collect::<Result<Values, String>>();
            let how = values.and_then(|values| (trade.tries)(&text, &values, &Stop::new()));

            post.send(Asked::Tried(how).into())
        });
    }

    fn imports<M: From<Asked> + Send + 'static>(&self, desk: &Desk<M>) {
        let trade = self.trade.clone();
        let post = desk.post();

        let choosing = Choosing {
            title: (trade.named.add)().to_owned(),
            accept: Some(words::import().to_owned()),
            wanted: Wanted::Files { several: false },
            sorts: vec![Sort {
                name: (trade.named.imports)().to_owned(),
                rules: trade
                    .endings
                    .iter()
                    .map(|ending| Rule::Named(format!("*.{ending}")))
                    .collect(),
            }],
            parent: post.name_of_the_window(),
            ..Choosing::default()
        };

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&AskedAlong::default())
                && let Some(path) = chosen.paths.first()
            {
                post.send(Asked::Imported(imported(&trade, path).map(Box::new)).into());
            }
        });
    }

    fn exports<M: From<Asked> + Send + 'static>(&self, desk: &Desk<M>) {
        let Some(opened) = &self.opened else {
            return;
        };
        let text = opened.text();
        let post = desk.post();

        let choosing = Choosing {
            title: words::export().to_owned(),
            accept: Some(common::save().to_owned()),
            wanted: Wanted::ANewFile {
                name: format!("{}.toml", opened.last_good.name.replace('/', "-")),
            },
            parent: post.name_of_the_window(),
            ..Choosing::default()
        };

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&AskedAlong::default())
                && let Some(path) = chosen.paths.first()
                && vde_programs::written_whole(path, &text).is_err()
            {
                post.send(Asked::Failed(words::not_written(path.display())).into());
            }
        });
    }

    fn does<M: From<Asked> + Send + 'static>(
        &self,
        post: Post<M>,
        deed: impl FnOnce(&Trade) -> Result<(), String> + Send + 'static,
    ) {
        let trade = self.trade.clone();

        thread::spawn(move || {
            if let Err(why) = deed(&trade) {
                post.send(Asked::Failed(why).into());
            }

            post.send(Asked::Listed(listed(&trade)).into())
        });
    }
}

fn unsaved<M: From<Asked>>(opened: &Opened) -> Question<M> {
    let question = |asked, about: &str, yes: &str, means: Asked| {
        Question::new(asked, about.to_owned(), yes, M::from(means))
    };

    if opened.checked.is_err() {
        return question(
            words::leave_question(&opened.last_good.name),
            words::leave_about(),
            words::leave(),
            Asked::BackWithout,
        )
        .destroys(Icon::Warning);
    }

    question(
        words::save_question(&opened.last_good.name),
        "",
        common::save(),
        Asked::SaveAndLeave,
    )
    .or_else(words::do_not_save(), Asked::BackWithout.into())
}

pub fn listed(trade: &Trade) -> Arc<[Listed]> {
    let mut all: Vec<Listed> = trade
        .shelf
        .all()
        .into_iter()
        .map(|kept| {
            let checked = (trade.checks)(&kept.text);
            let keys = checked.as_ref().map_or_else(
                |_| BTreeMap::new(),
                |checked| {
                    checked
                        .secrets
                        .iter()
                        .map(|(name, _)| {
                            let known = trade.keys.known(&kept.id, name, &checked.hosts);

                            (name.clone(), known)
                        })
                        .collect()
                },
            );

            Listed {
                id: kept.id,
                is_on: kept.is_on,
                text: kept.text.into(),
                checked,
                keys,
            }
        })
        .collect();

    all.sort_by_cached_key(|one| one.name().to_lowercase());
    all.into()
}

fn imported(trade: &Trade, path: &Path) -> Result<Imported, String> {
    const LARGEST: u64 = 256 * 1024;

    let not_read = || words::not_read(path.display());
    let known = fs::metadata(path).map_err(|_: io::Error| not_read())?;

    if !known.is_file() || known.len() > LARGEST {
        return Err(not_read());
    }

    let bytes = fs::read(path).map_err(|_| not_read())?;
    let name = PathBuf::from(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    (trade.imports)(&name, &bytes)
}

fn coloured_by<M: From<Asked> + Send + 'static>(post: Post<M>) -> Colouring {
    Colouring::new(Language::Toml, move |colouring| {
        let post = post.clone();

        thread::spawn(move || {
            colouring.catch_up();
            post.send(Asked::Coloured.into())
        });
    })
}
