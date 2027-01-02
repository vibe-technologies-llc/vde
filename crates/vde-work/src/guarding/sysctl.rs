use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::{
    guarding::{
        HardeningTrouble,
        hardening::{Hardening, Joined, Key},
        own::Own,
        plan::{OWN_NAME, Plan},
    },
    whole::{gone, held, written_whole},
};

const KEPT_IN: &str = "etc/sysctl.d";
const KERNEL: &str = "proc/sys";
const FOR_ALL: &str = "all";
const FOR_NEW_ONES: &str = "default";

type Result<T> = std::result::Result<T, HardeningTrouble>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stance {
    pub now: Option<i64>,
    pub after_a_restart: Option<i64>,
    pub offered: Vec<i64>,
    pub set_by: Option<PathBuf>,
    pub is_changed: bool,
    pub holds_until_a_restart: bool,
}

#[derive(Clone, Debug)]
pub struct Sysctl {
    root: PathBuf,
}

struct Turning {
    path: String,
    from: i64,
    to: i64,
}

impl Sysctl {
    pub const fn below(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn has_changes(&self) -> bool {
        self.own().is_ok_and(|own| !own.values.is_empty())
    }

    pub fn stance(&self, hardening: Hardening) -> Option<Stance> {
        if self.paths(hardening).is_empty() {
            return None;
        }

        let own = self.own();
        let now = self.joined(hardening, |path| self.now(path));
        let plan = Plan::below(&self.root);

        let after = self.joined(hardening, |path| {
            planned(&plan, path).or_else(|| {
                self.now(path)
                    .filter(|now| !hardening.holds_until_a_restart(*now))
            })
        });
        let set_by = match &own {
            Ok(own) => self.set_by(hardening, own),
            Err(_) => Some(Self::own_file()),
        };
        let own = own.unwrap_or_default();

        Some(Stance {
            now,
            after_a_restart: after.filter(|after| Some(*after) != now),
            offered: self.offered(hardening, now, &own),
            set_by,
            is_changed: own.values.contains_key(&hardening),
            holds_until_a_restart: now.is_some_and(|now| hardening.holds_until_a_restart(now)),
        })
    }

    pub fn sets(&self, hardening: Hardening, value: i64) -> Result<()> {
        let _held = self.held()?;

        if hardening.strength_of(value).is_none() {
            return Err(HardeningTrouble::NotKnown { hardening, value });
        }

        let paths = self.paths(hardening);

        if paths.is_empty() {
            return Err(HardeningTrouble::NotSupported { hardening });
        }

        let before = self.own()?;
        let mut own = before.clone();

        if !own.values.contains_key(&hardening) {
            own.before.extend(
                paths
                    .iter()
                    .filter_map(|path| Some((path.clone(), self.now(path)?))),
            );
        }

        own.values.insert(hardening, value);

        if let Some(file) = self.set_by(hardening, &own) {
            return Err(HardeningTrouble::SetElsewhere { file });
        }

        let plan = self.plan_with(&own);
        let turned = self.turnings(hardening, |path| {
            plan.winner(path)
                .filter(|said| said.file == Self::own_file())
                .map(|_| value)
        });

        self.keeps(&before, &own, turned)
    }

    pub fn gives_back(&self, all: &[Hardening]) -> Result<()> {
        let _held = self.held()?;
        let before = self.own()?;
        let mut own = before.clone();

        own.values.retain(|hardening, _| !all.contains(hardening));

        if own == before {
            return Ok(());
        }

        let stay: Vec<String> = own
            .values
            .keys()
            .flat_map(|hardening| self.paths(*hardening))
            .collect();

        own.before.retain(|path, _| stay.contains(path));

        let plan = self.plan_with(&own);
        let was = |path: &str| {
            before
                .before
                .get(path)
                .or_else(|| before.before.get(&for_new_ones(path)?))
                .copied()
        };

        let turned = before
            .values
            .keys()
            .filter(|hardening| !own.values.contains_key(hardening))
            .flat_map(|hardening| {
                self.turnings(*hardening, |path| {
                    planned(&plan, path).or_else(|| was(path))
                })
            })
            .collect();

        self.keeps(&before, &own, turned)
    }

    fn keeps(&self, before: &Own, own: &Own, turned: Vec<Turning>) -> Result<()> {
        let not_kept = |_| HardeningTrouble::NotKept {
            file: Self::own_file(),
        };
        let mut done: Vec<Turning> = Vec::new();

        self.write(own).map_err(not_kept)?;

        for turning in turned {
            match self.tell_the_kernel(&turning.path, turning.to) {
                Ok(()) => done.push(turning),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}

                Err(_) => {
                    for done in done {
                        let _ = self.tell_the_kernel(&done.path, done.from);
                    }

                    self.write(before).map_err(not_kept)?;
                    return Err(HardeningTrouble::NotTaken { path: turning.path });
                }
            }
        }

        Ok(())
    }

    fn turnings(&self, hardening: Hardening, aim: impl Fn(&str) -> Option<i64>) -> Vec<Turning> {
        self.paths(hardening)
            .into_iter()
            .filter_map(|path| {
                let (from, to) = (self.now(&path)?, aim(&path)?);

                (from != to && !hardening.holds_until_a_restart(from)).then_some(Turning {
                    path,
                    from,
                    to,
                })
            })
            .collect()
    }

    fn set_by(&self, hardening: Hardening, own: &Own) -> Option<PathBuf> {
        let mut asked = own.clone();

        asked.values.entry(hardening).or_default();

        let plan = self.plan_with(&asked);

        self.paths(hardening)
            .iter()
            .filter(|path| for_new_ones(path).is_none_or(|new| new == **path || is_for_all(path)))
            .filter_map(|path| plan.winner(path))
            .map(|said| &said.file)
            .find(|file| **file != Self::own_file())
            .cloned()
    }

    fn plan_with(&self, own: &Own) -> Plan {
        Plan::with_ours_as(&self.root, self.text_of(own))
    }

    fn text_of(&self, own: &Own) -> String {
        own.written(|key| self.is_here(key))
    }

    fn offered(&self, hardening: Hardening, now: Option<i64>, own: &Own) -> Vec<i64> {
        const ONLY_SOME_KERNELS_KNOW: i64 = 3;

        let knows_all = hardening != Hardening::Performance
            || self
                .paths(hardening)
                .iter()
                .filter_map(|path| own.before.get(path).copied())
                .chain(now)
                .any(|value| value >= ONLY_SOME_KERNELS_KNOW);

        hardening
            .values_from_the_weakest()
            .iter()
            .copied()
            .filter(|value| knows_all || *value < ONLY_SOME_KERNELS_KNOW)
            .collect()
    }

    fn joined(&self, hardening: Hardening, value: impl Fn(&str) -> Option<i64>) -> Option<i64> {
        let mut all = Vec::new();

        for key in hardening.keys().iter().filter(|key| self.is_here(key)) {
            match *key {
                Key::One(path) => all.push(value(path)?),

                Key::EachInterface {
                    folder,
                    name,
                    joined,
                } => {
                    let of = |interface: &str| {
                        value(&format!("{folder}/{interface}/{name}")).map(|value| value.max(0))
                    };
                    let for_all = of(FOR_ALL)?;
                    let mut interfaces = self.interfaces(folder);

                    interfaces.retain(|interface| interface != "lo");

                    if interfaces.is_empty() {
                        interfaces.push(FOR_NEW_ONES.to_owned());
                    }

                    for interface in interfaces {
                        let own = of(&interface)?;

                        all.push(match joined {
                            Joined::Most => own.max(for_all),
                            Joined::Least => own.min(for_all),
                            Joined::ByItself => own,
                        });
                    }
                }
            }
        }

        all.into_iter()
            .min_by_key(|value| hardening.strength_of(*value))
    }

    fn paths(&self, hardening: Hardening) -> Vec<String> {
        hardening
            .keys()
            .iter()
            .filter(|key| self.is_here(key))
            .flat_map(|key| match *key {
                Key::One(path) => vec![path.to_owned()],

                Key::EachInterface { folder, name, .. } => {
                    [FOR_ALL.to_owned(), FOR_NEW_ONES.to_owned()]
                        .into_iter()
                        .chain(self.interfaces(folder))
                        .map(|interface| format!("{folder}/{interface}/{name}"))
                        .collect()
                }
            })
            .collect()
    }

    fn is_here(&self, key: &Key) -> bool {
        key.patterns()
            .first()
            .is_some_and(|path| self.in_the_kernel(path).exists())
    }

    fn interfaces(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.in_the_kernel(folder))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name != FOR_ALL && name != FOR_NEW_ONES)
            .collect();

        names.sort();
        names
    }

    fn now(&self, path: &str) -> Option<i64> {
        fs::read_to_string(self.in_the_kernel(path))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn tell_the_kernel(&self, path: &str, value: i64) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(self.in_the_kernel(path))?
            .write_all(format!("{value}\n").as_bytes())
    }

    fn in_the_kernel(&self, path: &str) -> PathBuf {
        self.root.join(KERNEL).join(path)
    }

    fn own(&self) -> Result<Own> {
        let not_ours = || HardeningTrouble::NotOurs {
            file: Self::own_file(),
        };

        match fs::read_to_string(self.kept_in().join(OWN_NAME)) {
            Ok(text) => Own::read(&text).ok_or_else(not_ours),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Own::default()),
            Err(_) => Err(not_ours()),
        }
    }

    fn write(&self, own: &Own) -> io::Result<()> {
        let path = self.kept_in().join(OWN_NAME);

        if own.values.is_empty() {
            gone(&path)
        } else {
            written_whole(&path, &self.text_of(own))
        }
    }

    fn held(&self) -> Result<File> {
        held(&self.kept_in()).map_err(|_| HardeningTrouble::NotKept {
            file: Self::own_file(),
        })
    }

    fn kept_in(&self) -> PathBuf {
        self.root.join(KEPT_IN)
    }

    fn own_file() -> PathBuf {
        Path::new("/").join(KEPT_IN).join(OWN_NAME)
    }
}

fn planned(plan: &Plan, path: &str) -> Option<i64> {
    plan.value(path)
        .or_else(|| plan.value(&for_new_ones(path).filter(|_| !is_for_all(path))?))
}

fn is_for_all(path: &str) -> bool {
    path.split('/').rev().nth(1) == Some(FOR_ALL)
}

fn for_new_ones(path: &str) -> Option<String> {
    let (before, name) = path.rsplit_once('/')?;
    let (folder, _) = before.rsplit_once('/')?;

    folder
        .ends_with("/conf")
        .then(|| format!("{folder}/{FOR_NEW_ONES}/{name}"))
}
