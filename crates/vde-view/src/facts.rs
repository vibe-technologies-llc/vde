use std::{fs, path::PathBuf};

use jiff::{ZonedDateTime, civil};
use vde_dates::Dates;
use vde_picture::{Shot, Taken};
use vde_programs::Mimes;
use vde_toolkit::{Element, Leaf, Text, Tone, widgets};
use vde_words::{numbers, sized};
use vde_work::name_of;

use crate::{viewer::Message, words};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub path: PathBuf,
    kind: String,
    told: Vec<(String, String)>,
}

impl Facts {
    pub fn of(path: PathBuf, size: Option<(i32, i32)>, mimes: &Mimes, dates: &Dates) -> Self {
        let shot = vde_picture::shot(&path).unwrap_or_default();
        let about = fs::metadata(&path).ok();
        let kind = mimes.name_of(&mimes.of_a_file(&path));
        let weight = about.as_ref().map(|about| sized(about.len()));

        Self {
            kind: [Some(kind), weight]
                .into_iter()
                .flatten()
                .filter(|told| !told.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            told: told(&shot, size, dates),
            path,
        }
    }

    pub fn leaf(&self) -> Leaf<Message> {
        let mut parts = vec![Element::close(vec![
            Element::heading(name_of(&self.path)),
            Element::Text(Text {
                text: self.kind.clone(),
                size: widgets::Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ])];

        if !self.told.is_empty() {
            parts.push(Element::Facts(self.told.clone()));
        }

        parts.push(Element::answers(vec![Element::button(
            words::show_in_folder(),
            Message::ShowInItsFolder,
        )]));

        Leaf {
            view: Element::column(parts),
            wide: 320.0,
            tallest: 420.0,
        }
    }
}

fn told(shot: &Shot, size: Option<(i32, i32)>, dates: &Dates) -> Vec<(String, String)> {
    let tenths = |number: f64| numbers().shortest((number * 10.0).round() / 10.0, 1);

    [
        (
            words::fact_taken(),
            shot.taken.and_then(|taken| when(taken, dates)),
        ),
        (
            words::fact_size(),
            size.map(|(across, down)| format!("{across} × {down}")),
        ),
        (words::fact_camera(), shot.camera()),
        (words::fact_lens(), shot.lens.clone()),
        (words::fact_exposure(), shot.exposed(tenths)),
    ]
    .into_iter()
    .filter_map(|(name, told)| Some((name.to_owned(), told?)))
    .collect()
}

fn when(taken: Taken, dates: &Dates) -> Option<String> {
    let day = civil::Date::new(
        i16::try_from(taken.year).ok()?,
        i8::try_from(taken.month).ok()?,
        i8::try_from(taken.day).ok()?,
    )
    .ok()?;
    let time = civil::Time::new(
        i8::try_from(taken.hour).ok()?,
        i8::try_from(taken.minute).ok()?,
        0,
        0,
    )
    .ok()?;
    let day_told = if day == ZonedDateTime::now().date() {
        vde_words::common::today().to_owned()
    } else {
        dates.date_in_full(day)
    };

    Some(words::date_at(day_told, dates.time(time)))
}

#[cfg(test)]
mod tests {
    use vde_dates::Dates;
    use vde_picture::{Shot, Taken};

    use super::told;

    #[test]
    fn only_what_is_known_is_told() {
        let dates = Dates::default();
        let mut shot = Shot::default();

        shot.iso = Some(200);
        shot.taken = Some(Taken {
            year: 2026,
            month: 8,
            day: 12,
            hour: 19,
            minute: 42,
        });

        let names = |shot: &Shot, size| {
            told(shot, size, &dates)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            names(&shot, Some((3, 2))),
            ["Date taken", "Size", "Exposure"]
        );
        assert!(names(&Shot::default(), None).is_empty());
    }
}
