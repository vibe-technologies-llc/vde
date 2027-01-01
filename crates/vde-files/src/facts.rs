use std::fs;

use vde_picture::Shot;
use vde_programs::{DoubleClickRuns, Mimes, is_a_program};
use vde_work::{MOUNTED, One, Space, can_be_run};

use crate::{
    drive::{called, mounted_at},
    media::{self, Media},
    origin::{Installed, Program},
};

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub kind_name: Option<String>,
    pub space: Option<Space>,
    pub formatted_as: Option<String>,
    pub shot: Option<Shot>,
    pub media: Option<Media>,
    pub program: Option<Program>,
    pub is_run_by_double_click: Option<bool>,
}

impl Facts {
    pub fn read(
        all: &[One],
        kinds: &[String],
        mimes: &Mimes,
        runs: Option<&DoubleClickRuns>,
    ) -> Self {
        let kind = kinds
            .first()
            .filter(|first| kinds.iter().all(|kind| kind == *first));
        let only = match all {
            [one] => Some(one),
            _ => None,
        };
        let of_a_file = only.filter(|one| !one.is_folder);
        let starts_with = |start| kind.is_some_and(|kind| kind.starts_with(start));

        Self {
            kind_name: kind.map(|kind| mimes.name_of(kind)),
            space: all.first().and_then(|one| Space::at(&one.path)),
            formatted_as: only
                .filter(|one| one.is_folder && one.points_to.is_none())
                .and_then(|one| {
                    let mounts = fs::read_to_string(MOUNTED).ok()?;

                    mounted_at(&mounts, &one.path).map(|mounted| called(&mounted.format))
                }),
            shot: of_a_file
                .filter(|_| starts_with("image/"))
                .and_then(|one| vde_picture::shot(&one.path).ok()),
            media: of_a_file
                .filter(|_| starts_with("audio/") || starts_with("video/"))
                .and_then(|one| media::of(&one.path)),
            program: of_a_file
                .and_then(|one| Installed::here().program(&one.path, can_be_run(one.mode))),
            is_run_by_double_click: of_a_file
                .filter(|_| kind.is_some_and(|kind| is_a_program(mimes, kind)))
                .zip(runs)
                .map(|(one, runs)| runs.holds(&one.path)),
        }
    }
}
