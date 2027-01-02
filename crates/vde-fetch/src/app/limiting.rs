use super::FetchApp;
use crate::fetches::{Number, Speeds, Wish};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limiting {
    pub downloads: Vec<(Number, Speeds)>,
    pub name: String,
    pub sends: bool,
}

impl Limiting {
    pub fn down(&self) -> Option<u32> {
        self.shared(|speeds| speeds.down)
    }

    pub fn up(&self) -> Option<u32> {
        self.shared(|speeds| speeds.up)
    }

    fn shared(&self, of: fn(Speeds) -> u32) -> Option<u32> {
        let mut all = self.downloads.iter().map(|(_, speeds)| of(*speeds));

        let first = all.next()?;

        all.all(|other| other == first).then_some(first)
    }
}

impl FetchApp {
    pub fn can_be_limited(&self) -> bool {
        self.chosen_downloads()
            .iter()
            .any(|download| download.stand.can_be_limited())
    }

    pub fn shared_limit(&self) -> Option<u32> {
        let chosen = self.chosen_downloads();
        let mut limits = chosen
            .iter()
            .filter(|download| download.stand.can_be_limited())
            .map(|download| download.limits.down);

        let first = limits.next()?;

        limits.all(|other| other == first).then_some(first)
    }

    pub(super) fn limits_to(&self, down: u32) {
        let all: Vec<(Number, Speeds)> = self
            .chosen_downloads()
            .iter()
            .filter(|download| download.stand.can_be_limited())
            .map(|download| {
                let limits = Speeds {
                    down,
                    ..download.limits
                };

                (download.number, limits)
            })
            .collect();

        if !all.is_empty() {
            self.behind.wishes(Wish::LimitEach(all));
        }
    }

    pub(super) fn asks_for_a_limit(&mut self) {
        let chosen: Vec<_> = self
            .chosen_downloads()
            .into_iter()
            .filter(|download| download.stand.can_be_limited())
            .collect();

        let Some(first) = chosen.first() else {
            return;
        };

        self.limiting = Some(Limiting {
            downloads: chosen
                .iter()
                .map(|download| (download.number, download.limits))
                .collect(),
            name: first.name.clone(),
            sends: chosen.iter().any(|download| download.is_torrent),
        });
    }

    pub(super) fn limits_the_chosen(&mut self, change: impl Fn(&mut Speeds)) {
        let Some(limiting) = &mut self.limiting else {
            return;
        };

        for (_, speeds) in &mut limiting.downloads {
            change(speeds);
        }

        self.behind
            .wishes(Wish::LimitEach(limiting.downloads.clone()));
    }

    pub(super) fn removes_the_limits(&mut self) {
        if self.limiting.is_some() {
            self.limits_the_chosen(|speeds| *speeds = Speeds::default());
            return;
        }

        let all: Vec<(Number, Speeds)> = self
            .chosen_downloads()
            .iter()
            .filter(|download| download.stand.can_be_limited())
            .map(|download| (download.number, Speeds::default()))
            .collect();

        if !all.is_empty() {
            self.behind.wishes(Wish::LimitEach(all));
        }
    }
}
