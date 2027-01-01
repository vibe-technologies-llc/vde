use std::{path::PathBuf, sync::Arc, thread};

use vde_toolkit::{Desk, Element, Said, Setting, widgets::Icon};
use vde_work::{Algorithm, Checksum, Error, Going, checksums_of};

use crate::{
    doing::Deed,
    files::{Files, Message},
    properties::{Asked, Properties},
    words,
};

#[derive(Clone, Debug)]
pub enum Sum {
    Work,
    IsAt(u64, f32),
    Are(u64, Vec<Checksum>),
    Failed(u64, String),
    Copy(Algorithm),
}

#[derive(Debug, Default)]
pub enum Sums {
    #[default]
    NotYet,
    Working(f32),
    Known(Vec<Checksum>),
}

impl Sums {
    fn of(&self, algorithm: Algorithm) -> Option<&str> {
        let Self::Known(sums) = self else {
            return None;
        };

        sums.iter()
            .find(|sum| sum.algorithm == algorithm)
            .map(|sum| sum.said.as_str())
    }
}

impl Files {
    pub fn work_with_the_sums(&mut self, asked: Sum, desk: &mut Desk<Message>) {
        let number = self.doing.about.number;
        let Some(Properties { sums, .. }) = &mut self.doing.properties else {
            return;
        };

        match asked {
            Sum::Work => {
                if let [one] = self.doing.about.all.as_slice() {
                    *sums = Sums::Working(0.0);
                    self.doing.summing = Some(worked_out(one.path.clone(), number, desk));
                }
            }

            Sum::IsAt(of, share) if of == number => {
                if matches!(sums, Sums::Working(_)) {
                    *sums = Sums::Working(share);
                }
            }

            Sum::Are(of, known) if of == number => *sums = Sums::Known(known),

            Sum::Failed(of, why) if of == number => {
                *sums = Sums::NotYet;
                desk.say(why);
            }

            Sum::Copy(algorithm) => {
                if let Some(said) = sums.of(algorithm) {
                    desk.copy(said);
                    self.doing.note_copied();
                }
            }

            Sum::IsAt(..) | Sum::Are(..) | Sum::Failed(..) => {}
        }
    }
}

fn worked_out(path: PathBuf, number: u64, desk: &Desk<Message>) -> Arc<Going> {
    let (says, ends) = (desk.post(), desk.post());
    let going = Arc::new(Going::new(move |told| {
        let share = told.done as f32 / told.whole.max(1) as f32;

        says.send(means(Sum::IsAt(number, share)));
    }));
    let goes = Arc::clone(&going);

    thread::spawn(move || match checksums_of(&path, &goes) {
        Ok(sums) => ends.send(means(Sum::Are(number, sums))),
        Err(Error::Stopped) => true,
        Err(error) => ends.send(means(Sum::Failed(number, error.told()))),
    });
    going
}

const fn means(sum: Sum) -> Message {
    Message::Do(Deed::Properties(Asked::Sum(sum)))
}

pub fn rows(sums: &Sums) -> Element<Message> {
    Element::Properties(match sums {
        Sums::NotYet => vec![Element::setting(
            words::checksum_heading(),
            words::checksum_kinds(),
            Setting::Press {
                text: words::checksum_work_out().to_owned(),
                means: Some(means(Sum::Work)),
            },
            None,
        )],

        Sums::Working(share) => vec![Element::close(vec![
            Element::setting(
                words::checksum_heading(),
                words::checksum_kinds(),
                Setting::Said(Said {
                    is_working: true,
                    ..Said::of(words::checksum_working())
                }),
                None,
            ),
            Element::Progress(*share),
        ])],

        Sums::Known(sums) => sums
            .iter()
            .map(|sum| {
                Element::setting(
                    sum.algorithm.name(),
                    "",
                    Setting::Said(Said {
                        is_code: true,
                        beside: Some((Icon::Copy, means(Sum::Copy(sum.algorithm)))),
                        ..Said::of(sum.said.clone())
                    }),
                    None,
                )
            })
            .collect(),
    })
}
