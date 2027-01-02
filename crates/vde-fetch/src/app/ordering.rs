use std::{
    cmp::{Ordering, Reverse},
    time::{Duration, SystemTime},
};

use crate::fetches::{Download, Peer, Server, Stand};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Group {
    Downloading,
    Waiting,
    Failed,
    Finished,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Row {
    Heading(Group, usize),
    Download(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Name,
    Size,
    Progress,
    Speed,
    TimeLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sorted {
    pub by: Column,
    pub is_falling: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Name,
    Program,
    Connections,
    Held,
    Down,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DetailsSorted {
    pub by: Detail,
    pub is_falling: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub size: u64,
    pub share: Option<f32>,
    pub speed: u64,
    pub time_left: Option<Duration>,
}

impl Group {
    pub const ALL: [Self; 4] = [
        Self::Downloading,
        Self::Waiting,
        Self::Failed,
        Self::Finished,
    ];

    pub const fn of(stand: &Stand) -> Self {
        if stand.is_finished() {
            Self::Finished
        } else if stand.has_failed() {
            Self::Failed
        } else if stand.is_waiting() {
            Self::Waiting
        } else {
            Self::Downloading
        }
    }
}

impl Row {
    pub const fn download(self) -> Option<usize> {
        match self {
            Self::Download(at) => Some(at),
            Self::Heading(..) => None,
        }
    }
}

impl Column {
    const fn begins_falling(self) -> bool {
        !matches!(self, Self::Name | Self::TimeLeft)
    }

    fn compared(self, one: &Download, other: &Download) -> Ordering {
        match self {
            Self::Name => one.name.cmp(&other.name),
            Self::Size => one.size.cmp(&other.size),
            Self::Speed => one.speed.cmp(&other.speed),

            Self::Progress => one
                .share()
                .unwrap_or_default()
                .total_cmp(&other.share().unwrap_or_default()),

            Self::TimeLeft => {
                let left = |download: &Download| {
                    (
                        download.time_left.unwrap_or(Duration::MAX),
                        Reverse(finished_at(download)),
                    )
                };

                left(one).cmp(&left(other))
            }
        }
    }
}

impl Sorted {
    pub fn after(before: Option<Self>, by: Column) -> Option<Self> {
        let first = Self {
            by,
            is_falling: by.begins_falling(),
        };

        match before {
            Some(sorted) if sorted == first => Some(Self {
                is_falling: !first.is_falling,
                ..first
            }),
            Some(sorted) if sorted.by == by => None,
            _ => Some(first),
        }
    }
}

impl Default for DetailsSorted {
    fn default() -> Self {
        Self {
            by: Detail::Down,
            is_falling: true,
        }
    }
}

impl DetailsSorted {
    pub fn after(self, by: Detail) -> Self {
        Self {
            by,
            is_falling: if self.by == by {
                !self.is_falling
            } else {
                !matches!(by, Detail::Name | Detail::Program)
            },
        }
    }

    pub fn falls(self, by: Detail) -> Option<bool> {
        (self.by == by).then_some(self.is_falling)
    }

    fn order_of(self, order: Ordering) -> Ordering {
        if self.is_falling {
            order.reverse()
        } else {
            order
        }
    }

    pub fn servers(self, servers: &[Server]) -> Vec<(usize, &Server)> {
        let mut all: Vec<_> = servers.iter().enumerate().collect();

        all.sort_by(|(_, one), (_, other)| {
            self.order_of(match self.by {
                Detail::Name => one.host.cmp(&other.host),
                Detail::Connections => one.connections.cmp(&other.connections),
                _ => one.speed.cmp(&other.speed),
            })
        });
        all
    }

    pub fn peers(self, peers: &[Peer]) -> Vec<Peer> {
        let mut all = peers.to_vec();

        all.sort_by(|one, other| {
            self.order_of(match self.by {
                Detail::Name => one.address.cmp(&other.address),
                Detail::Program => one.program.cmp(&other.program),
                Detail::Held => one.percent_held.cmp(&other.percent_held),
                Detail::Up => one.up.cmp(&other.up),
                Detail::Down | Detail::Connections => one.down.cmp(&other.down),
            })
        });
        all
    }
}

impl Totals {
    pub fn of<'a>(downloads: impl Iterator<Item = &'a Download> + Clone) -> Self {
        let unfinished = downloads
            .clone()
            .filter(|download| !download.stand.is_finished());
        let (done, to_do) = unfinished.clone().fold((0, 0), |(done, size), download| {
            (
                done + download.done,
                size + download.size.unwrap_or(download.done),
            )
        });

        if to_do == 0 {
            return Self {
                size: downloads.filter_map(|download| download.size).sum(),
                ..Self::default()
            };
        }

        Self {
            size: to_do,
            share: Some((done as f64 / to_do as f64).clamp(0.0, 1.0) as f32),
            speed: unfinished.clone().map(|download| download.speed).sum(),
            time_left: unfinished
                .filter(|download| download.stand.is_running())
                .filter_map(|download| download.time_left)
                .max(),
        }
    }
}

pub fn put_in_order(
    places: &mut [usize],
    (group, sorted): (Group, Option<Sorted>),
    all: &[impl AsRef<Download>],
) {
    let Some(Sorted { by, is_falling }) = sorted else {
        if group == Group::Finished {
            places.sort_by_key(|at| Reverse(finished_at(all[*at].as_ref())));
        }

        return;
    };

    if by == Column::Name {
        places.sort_by_cached_key(|at| all[*at].as_ref().name.to_lowercase());

        if is_falling {
            places.reverse();
        }

        return;
    }

    places.sort_by(|one, other| {
        let order = by.compared(all[*one].as_ref(), all[*other].as_ref());

        if is_falling { order.reverse() } else { order }
    });
}

fn finished_at(download: &Download) -> SystemTime {
    const LATER_THAN_ALL: Duration = Duration::from_secs(1 << 36);

    match download.stand {
        Stand::Finished { at } => at,
        Stand::Sharing => SystemTime::UNIX_EPOCH + LATER_THAN_ALL,
        _ => SystemTime::UNIX_EPOCH,
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use super::{Column, Detail, DetailsSorted, Group, Sorted, Totals, put_in_order};
    use crate::{
        fetches::Download,
        made_up::{told, usual},
    };

    fn in_order(group: Group, sorted: Option<Sorted>) -> Vec<u64> {
        let all: Vec<Arc<Download>> = told(usual()).downloads.to_vec();
        let mut places: Vec<usize> = (0..all.len())
            .filter(|at| Group::of(&all[*at].stand) == group)
            .collect();

        put_in_order(&mut places, (group, sorted), &all);
        places.iter().map(|at| all[*at].number).collect()
    }

    #[test]
    fn a_head_sorts_one_way_then_the_other_and_then_gives_back_the_order() {
        let first = Sorted::after(None, Column::Size);
        let second = Sorted::after(first, Column::Size);

        assert!(first.unwrap().is_falling && !second.unwrap().is_falling);
        assert_eq!(Sorted::after(second, Column::Size), None);
        assert!(!Sorted::after(second, Column::Name).unwrap().is_falling);
    }

    #[test]
    fn peers_and_servers_are_sorted_by_what_is_pressed_and_the_other_way_when_pressed_again() {
        let peers = crate::made_up::peers();
        let first = |sorted: DetailsSorted| sorted.peers(&peers)[0].address.clone();
        let usual = DetailsSorted::default();

        let by_name = usual.after(Detail::Name);

        assert_eq!(first(usual), "81.2.69.0");
        assert_eq!(first(usual.after(Detail::Up)), "198.51.100.7");
        assert_eq!(first(by_name), "192.0.2.118");
        assert_eq!(first(by_name.after(Detail::Name)), "81.2.69.0");
        assert_eq!(by_name.falls(Detail::Name), Some(false));
        assert_eq!(by_name.falls(Detail::Down), None);
    }

    #[test]
    fn each_group_is_sorted_within_itself() {
        let by = |by, is_falling| Some(Sorted { by, is_falling });

        assert_eq!(in_order(Group::Downloading, None), [1, 2, 3]);
        assert_eq!(
            in_order(Group::Downloading, by(Column::Size, true)),
            [3, 2, 1]
        );
        assert_eq!(
            in_order(Group::Downloading, by(Column::TimeLeft, false)),
            [1, 2, 3]
        );
        assert_eq!(
            in_order(Group::Finished, by(Column::Name, false)),
            [8, 7, 9, 10]
        );
        assert_eq!(in_order(Group::Finished, None), [7, 8, 9, 10]);
    }

    #[test]
    fn the_totals_are_of_what_is_not_finished_and_of_the_rest_only_where_nothing_else_is() {
        let all = told(usual());
        let whole = Totals::of(all.downloads.iter().map(Arc::as_ref));

        assert_eq!(whole.speed, all.speed);
        assert_eq!(whole.time_left, Some(Duration::from_secs(1000)));
        assert!((0.3..0.45).contains(&whole.share.unwrap()));

        let finished = Totals::of(
            all.downloads
                .iter()
                .map(Arc::as_ref)
                .filter(|download| download.stand.is_finished()),
        );

        assert_eq!(finished.size, 81_100_000);
        assert_eq!((finished.share, finished.time_left), (None, None));
    }
}
