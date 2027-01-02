use std::time::Instant;

use vde_core::Picture;
use vde_status::{AllOngoing, Ongoing};
use vde_taskbar::{Pace, running};
use vde_toolkit::{
    Docked, Element, Leaf, Mark, Menus, Post, Quick, Row, RowEnd, Sign, Small, Title, Tone,
    config::taskbar::ProgressLook, widgets::Icon,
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

#[derive(Default)]
pub struct AtWork {
    all: Vec<Ongoing>,
    pace: Pace,
    watched: Option<AllOngoing>,
}

impl AtWork {
    pub fn watch(&mut self, post: &Post<Message>) {
        let post = post.clone();

        self.watched = Some(AllOngoing::watched(move |all| {
            post.send(Message::Ongoing(Asked::Told(all)))
        }));
    }

    #[cfg(test)]
    pub fn goes_on_as(&mut self, shares: &[f32]) {
        self.pace = Pace::gone_on(shares);
    }

    pub fn all(&self) -> &[Ongoing] {
        &self.all
    }

    pub fn take(&mut self, asked: Asked) {
        match (asked, &self.watched) {
            (Asked::Told(all), _) => {
                self.all = all;
                self.pace.hears(self.share(), Instant::now());
            }

            (Asked::Stop(ongoing), Some(watched)) => watched.stop(&ongoing),
            (Asked::Show(ongoing), Some(watched)) => watched.show(&ongoing),
            (Asked::Stop(_) | Asked::Show(_), None) => {}
        }
    }

    pub fn item(&self, look: ProgressLook, menu: Menus<Message>) -> Option<Docked<Message>> {
        let first = self.all.first()?;
        let told = match self.all.len() {
            1 => first.what.clone(),
            count => words::things_going_on(count),
        };
        let Some(share) = self.share() else {
            return Some(Docked::Small(Box::new(Small {
                key: NAME.to_owned(),
                sign: Sign {
                    tone: Tone::Accent,
                    menu: Some(menu),
                    ..Sign::of(Icon::Copy)
                },
                told,
                leaf: Some(NAME),
                order: None,
            })));
        };

        Some(running(
            look,
            (told, percent(share)),
            self.pace.graph(),
            NAME,
            Some(menu),
        ))
    }

    pub fn rows(&self, picture_of: impl Fn(&str) -> Option<Picture>) -> Vec<Element<Message>> {
        const SIDE: f32 = 20.0;

        self.all
            .iter()
            .enumerate()
            .map(|(place, ongoing)| {
                let lead = picture_of(&ongoing.program).map_or(Mark::Icon(Icon::Copy), |picture| {
                    Mark::Picture(picture, SIDE)
                });
                let end = match ongoing.share {
                    Some(_) if place == 0 => RowEnd::Curve(Box::new(self.pace.graph())),
                    Some(share) => RowEnd::Told(percent(share)),
                    None => RowEnd::Working,
                };

                Quick::Row(Row {
                    lead: Some(lead),
                    about: ongoing.about.clone(),
                    end,
                    means: Some(Message::Ongoing(Asked::Show(ongoing.clone()))),
                    ..Row::of(Icon::Copy, &ongoing.what)
                })
                .into()
            })
            .collect()
    }

    pub fn leaf(&self, picture_of: impl Fn(&str) -> Option<Picture>) -> Leaf<Message> {
        const WIDE: f32 = 372.0;
        const TALLEST: f32 = 560.0;
        const TALLEST_LIST: f32 = 460.0;
        const AROUND: f32 = 10.0;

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
    use std::rc::Rc;

    use vde_status::Ongoing;
    use vde_toolkit::{Docked, config::taskbar::ProgressLook};

    use super::{Asked, AtWork, NAME};
    use crate::Message;

    fn at(share: Option<f32>) -> Ongoing {
        Ongoing {
            what: "Copying 3 items".to_owned(),
            share,
            ..Ongoing::default()
        }
    }

    fn item(work: &AtWork, look: ProgressLook) -> Option<Docked<Message>> {
        work.item(look, Rc::new(Vec::new))
    }

    #[test]
    fn the_taskbar_tells_how_far_all_work_is_together_and_nothing_once_it_is_done() {
        let mut work = AtWork::default();

        assert!(item(&work, ProgressLook::default()).is_none());

        work.take(Asked::Told(vec![at(None)]));

        let Some(Docked::Small(sign)) = item(&work, ProgressLook::default()) else {
            panic!("work that does not say how far it is has no sign");
        };

        assert_eq!(sign.told, "Copying 3 items");
        assert_eq!(sign.leaf, Some(NAME));

        work.take(Asked::Told(vec![at(Some(0.2)), at(None), at(Some(0.6))]));

        for (look, has_a_curve, has_a_text) in [
            (ProgressLook::CurveAndPercent, true, true),
            (ProgressLook::Curve, true, false),
            (ProgressLook::Percent, false, true),
        ] {
            let Some(Docked::Running(running)) = item(&work, look) else {
                panic!("how far the work is is not told");
            };

            assert_eq!(running.curve.is_some(), has_a_curve);
            assert_eq!(running.text.contains("40"), has_a_text);
        }

        work.take(Asked::Told(Vec::new()));

        assert!(item(&work, ProgressLook::default()).is_none());
    }
}
