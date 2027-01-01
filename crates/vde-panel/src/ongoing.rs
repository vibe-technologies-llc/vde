use vde_core::Picture;
use vde_status::{AllOngoing, Ongoing};
use vde_toolkit::{
    Element, Leaf, Mark, Post, Quick, Row, RowEnd, Sign, Small, Title, Tone, widgets::Icon,
};
use vde_words::common;

use crate::{Message, words};

pub const NAME: &str = "ongoing";

#[derive(Clone, Debug)]
pub enum Asked {
    Told(Vec<Ongoing>),
    Stop(Ongoing),
    Show(Ongoing),
}

#[derive(Debug, Default)]
pub struct AtWork {
    all: Vec<Ongoing>,
    watched: Option<AllOngoing>,
}

impl AtWork {
    pub fn watch(&mut self, post: &Post<Message>) {
        let post = post.clone();

        self.watched = Some(AllOngoing::watched(move |all| {
            post.send(Message::Ongoing(Asked::Told(all)))
        }));
    }

    pub fn all(&self) -> &[Ongoing] {
        &self.all
    }

    pub fn take(&mut self, asked: Asked) {
        match (asked, &self.watched) {
            (Asked::Told(all), _) => self.all = all,
            (Asked::Stop(ongoing), Some(watched)) => watched.stop(&ongoing),
            (Asked::Show(ongoing), Some(watched)) => watched.show(&ongoing),
            (Asked::Stop(_) | Asked::Show(_), None) => {}
        }
    }

    pub fn sign(&self) -> Option<Small<Message>> {
        let first = self.all.first()?;
        let told = match self.all.len() {
            1 => first.what.clone(),
            count => words::things_going_on(count),
        };

        Some(Small {
            key: NAME.to_owned(),
            sign: Sign {
                tone: Tone::Accent,
                text: self.share().map(percent).unwrap_or_default(),
                ..Sign::of(Icon::Copy)
            },
            told,
            leaf: Some(NAME),
            order: None,
        })
    }

    pub fn leaf(&self, picture_of: impl Fn(&str) -> Option<Picture>) -> Leaf<Message> {
        const WIDE: f32 = 372.0;
        const TALLEST: f32 = 560.0;
        const TALLEST_LIST: f32 = 460.0;
        const AROUND: f32 = 8.0;

        let title = Quick::Title(Title {
            name: words::still_going_on().to_owned(),
            back: None,
            turned: None,
            working: None,
        });
        let all = self
            .all
            .iter()
            .map(|ongoing| view_of(ongoing, picture_of(&ongoing.program)))
            .collect();

        let parts = vec![
            title.into(),
            Element::no_taller_than(TALLEST_LIST, NAME, Element::close(all)),
        ];

        Leaf {
            view: Element::stacked(vec![Element::around(AROUND, AROUND, Element::close(parts))]),
            wide: WIDE,
            tallest: TALLEST,
        }
    }

    fn share(&self) -> Option<f32> {
        let shares: Vec<f32> = self
            .all
            .iter()
            .filter_map(|ongoing| ongoing.share)
            .collect();

        (!shares.is_empty()).then(|| shares.iter().sum::<f32>() / shares.len() as f32)
    }
}

fn view_of(ongoing: &Ongoing, picture: Option<Picture>) -> Element<Message> {
    const PICTURE: f32 = 24.0;
    const BESIDE: f32 = 10.0;
    const BELOW: f32 = 8.0;

    let lead = picture.map_or(Mark::Icon(Icon::Copy), |picture| {
        Mark::Picture(picture, PICTURE)
    });
    let end = if ongoing.can_be_stopped {
        RowEnd::Press(
            common::stop().to_owned(),
            Message::Ongoing(Asked::Stop(ongoing.clone())),
        )
    } else {
        RowEnd::Nothing
    };

    let row = Quick::Row(Row {
        lead: Some(lead),
        about: ongoing.about.clone(),
        end,
        means: Some(Message::Ongoing(Asked::Show(ongoing.clone()))),
        ..Row::of(Icon::Copy, &ongoing.what)
    });
    let progress = ongoing.share.map(|share| {
        let bar = Element::around(BESIDE, 0.0, Element::Progress(share));

        Element::stacked(vec![bar, Element::gap(BELOW)])
    });

    Element::stacked(std::iter::once(row.into()).chain(progress).collect())
}

fn percent(share: f32) -> String {
    const WHOLE: f32 = 100.0;

    words::share((share * WHOLE).floor() as u32)
}

#[cfg(test)]
mod tests {
    use vde_status::Ongoing;

    use super::{Asked, AtWork, NAME};

    fn at(share: Option<f32>) -> Ongoing {
        Ongoing {
            what: "Copying 3 items".to_owned(),
            share,
            ..Ongoing::default()
        }
    }

    #[test]
    fn the_taskbar_tells_how_far_all_work_is_together_and_nothing_once_it_is_done() {
        let mut work = AtWork::default();

        assert!(work.sign().is_none());

        work.take(Asked::Told(vec![at(None)]));

        let sign = work.sign().unwrap();

        assert_eq!(sign.told, "Copying 3 items");
        assert_eq!(sign.sign.text, "");
        assert_eq!(sign.leaf, Some(NAME));

        work.take(Asked::Told(vec![at(Some(0.2)), at(None), at(Some(0.6))]));

        assert!(work.sign().unwrap().sign.text.contains("40"));

        work.take(Asked::Told(Vec::new()));

        assert!(work.sign().is_none());
    }
}
