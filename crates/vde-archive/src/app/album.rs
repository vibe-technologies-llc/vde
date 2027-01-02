use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use vde_core::Picture;
use vde_dates::Dates;
use vde_toolkit::{Album, Day, Desk};

use super::{Archive, ArchiveApp, Message, archive::Stop};
use crate::{
    tree::{Node, is_photo_previewable},
    words, worker,
};

pub const TALL: f32 = 150.0;

#[derive(Debug)]
pub struct Photos {
    pub id: u64,
    pub album: Rc<Album>,
    pub seen: Rc<RefCell<HashMap<usize, Picture>>>,
    folder: PathBuf,
    _stop: Stop,
}

impl Archive {
    pub fn is_an_album(&self) -> bool {
        const FEWEST: usize = 4;
        const MOST: usize = 300;

        if self.folder.as_os_str().is_empty()
            || !self.search.trim().is_empty()
            || self.making.is_some()
            || self.locked.is_some()
            || self.scanning
            || !self.looks_into_one_at_once()
        {
            return false;
        }

        let within = self.tree.within(&self.folder);
        let photos = within
            .iter()
            .filter(|id| is_a_photo(&self.tree.nodes[**id]))
            .count();

        (FEWEST..=MOST).contains(&photos) && photos * 10 >= within.len() * 6
    }

    fn places_of_the_photos(&self) -> Vec<PathBuf> {
        self.tree
            .shown
            .iter()
            .map(|id| &self.tree.nodes[*id])
            .filter(|node| is_a_photo(node))
            .map(|node| node.path.clone())
            .collect()
    }

    pub(super) fn lays_out_its_photos(&mut self, dates: &Dates, desk: &Desk<Message>) {
        if !self.is_an_album() {
            self.photos = None;
            return;
        }

        let is_the_same = self
            .photos
            .as_ref()
            .is_some_and(|photos| photos.folder == self.folder);

        if is_the_same {
            self.lays_out_anew(dates);
            return;
        }

        let Some(path) = self.path.clone() else {
            return;
        };
        let (id, stop) = (worker::next_work_number(), Stop::default());

        worker::look_at_the_photos(
            id,
            path,
            self.places_of_the_photos(),
            self.password.clone(),
            stop.shared(),
            desk.post(),
        );
        self.photos = Some(Photos {
            id,
            album: Rc::default(),
            seen: Rc::default(),
            folder: self.folder.clone(),
            _stop: stop,
        });
        self.lays_out_anew(dates);
    }

    pub(super) fn lays_out_anew(&mut self, dates: &Dates) {
        const USUAL_SHAPE: f32 = 1.5;
        const SHAPE_OF_A_SIGN: f32 = 1.0;

        let Some(photos) = &mut self.photos else {
            return;
        };
        let zone = TimeZone::system();
        let seen = photos.seen.borrow();

        let mut days: Vec<((bool, Option<Date>), usize)> = Vec::new();
        let mut shapes = Vec::with_capacity(self.tree.shown.len());

        for id in self.tree.shown.iter() {
            let node = &self.tree.nodes[*id];
            let day = (
                node.is_folder,
                day_of(node, &zone).filter(|_| !node.is_folder),
            );

            match days.last_mut() {
                Some((last, count)) if *last == day => *count += 1,
                _ => days.push((day, 1)),
            }

            shapes.push(match seen.get(id) {
                Some(picture) => {
                    picture.size.width.max(1) as f32 / picture.size.height.max(1) as f32
                }

                None if is_a_photo(node) => USUAL_SHAPE,
                None => SHAPE_OF_A_SIGN,
            });
        }

        let this_year = Timestamp::now()
            .to_zoned_datetime(zone.clone())
            .date()
            .year();
        let told = |day: Date| {
            if day.year() == this_year {
                dates.day(day)
            } else {
                dates.date(day)
            }
        };
        let days = days
            .into_iter()
            .map(|((is_of_folders, day), count)| Day {
                name: match day {
                    Some(day) => told(day),
                    None if is_of_folders => words::folders().to_owned(),
                    None => words::no_date().to_owned(),
                },
                count,
            })
            .collect();

        photos.album = Rc::new(Album::of(days, Arc::from(shapes), TALL));
    }
}

impl ArchiveApp {
    pub(super) fn photos_were_seen(&mut self, id: u64, pictures: Vec<(PathBuf, Picture)>) {
        let dates = self.dates;
        let waiting = self.open.values_mut().find(|archive| {
            archive
                .photos
                .as_ref()
                .is_some_and(|photos| photos.id == id)
        });
        let Some(archive) = waiting else {
            return;
        };

        if let Some(photos) = &archive.photos {
            let found = pictures
                .into_iter()
                .filter_map(|(path, picture)| Some((archive.tree.id_of(&path)?, picture)));

            photos.seen.borrow_mut().extend(found);
        }

        archive.lays_out_anew(&dates);
    }
}

pub fn is_a_photo(node: &Node) -> bool {
    !node.is_folder && is_photo_previewable(&node.name)
}

fn day_of(node: &Node, zone: &TimeZone) -> Option<Date> {
    let changed = Timestamp::from_second(node.last_changed()?).ok()?;

    Some(changed.to_zoned_datetime(zone.clone()).date())
}

pub fn name_of_the_page(folder: &Path) -> String {
    format!("photos of {}", folder.display())
}
