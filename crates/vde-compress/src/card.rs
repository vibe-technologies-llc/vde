use std::time::{Duration, Instant};

use vde_core::Picture;
use vde_toolkit::{Element, Room};
use vde_words::{common, numbers};

use crate::{
    view::{small, strong},
    words,
};

const AS_WIDE_AS_IT_MAY: f32 = 4000.0;
const PICTURE: f32 = 24.0;
const RAIL: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct Ongoing {
    pub name: String,
    pub picture: Option<Picture>,
    pub done: u64,
    pub whole: u64,
    pub began: Instant,
}

impl Ongoing {
    fn share(&self) -> f32 {
        (self.done as f64 / self.whole.max(1) as f64).clamp(0.0, 1.0) as f32
    }

    fn told(&self, now: Instant) -> String {
        let percent = numbers().whole((self.share() * 100.0).floor() as u64);

        match self.left(now).map(|left| left.as_secs_f64().ceil() as u64) {
            None => words::left_unknown(percent),
            Some(seconds @ ..60) => words::left_seconds(seconds, percent),
            Some(seconds @ ..3600) => words::left_minutes(seconds.div_ceil(60), percent),
            Some(seconds) => words::left_hours(seconds.div_ceil(3600), percent),
        }
    }

    fn left(&self, now: Instant) -> Option<Duration> {
        const BEFORE_ONE_CAN_TELL: Duration = Duration::from_secs(2);
        const MOST: f64 = 86_400.0;

        let gone = now.saturating_duration_since(self.began);

        if gone < BEFORE_ONE_CAN_TELL || self.done == 0 || self.done >= self.whole {
            return None;
        }

        let to_do = (self.whole - self.done) as f64 / self.done as f64;
        let left = gone.as_secs_f64() * to_do;

        (left < MOST).then(|| Duration::from_secs_f64(left))
    }
}

pub fn card<M>(ongoing: &Ongoing, stops: M) -> Element<M> {
    let words = Element::stacked(vec![
        Element::row(vec![
            strong(ongoing.name.clone()),
            Element::Spread,
            small(ongoing.told(Instant::now())),
        ])
        .as_tall(18.0),
        Element::gap(5.0),
        Element::Progress(ongoing.share())
            .as_tall(RAIL)
            .called(ongoing.name.clone()),
    ]);
    let mut parts = Vec::new();

    parts.extend(
        ongoing
            .picture
            .clone()
            .map(|picture| Element::Picture(picture, PICTURE)),
    );
    parts.push(words);
    parts.push(Element::button(common::cancel(), stops));

    let room = Room {
        before: 10.0,
        after: 6.0,
        above: 6.0,
        below: 6.0,
    };

    Element::Floating(
        AS_WIDE_AS_IT_MAY,
        Box::new(Element::with_room(room, Element::row(parts))),
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Ongoing;

    fn told(done: u64, whole: u64, gone: u64) -> String {
        let began = Instant::now();
        let ongoing = Ongoing {
            name: String::new(),
            picture: None,
            done,
            whole,
            began,
        };

        ongoing.told(began + Duration::from_secs(gone))
    }

    #[test]
    fn the_time_that_is_left_is_told_once_it_can_be_known() {
        assert_eq!(told(0, 100, 10), "0 %");
        assert_eq!(told(50, 100, 1), "50 %");
        assert_eq!(told(61, 100, 14), "61 %, 9 seconds left");
        assert_eq!(told(50, 100, 1000), "50 %, 17 minutes left");
        assert_eq!(told(50, 100, 3600), "50 %, 1 hour left");
        assert_eq!(told(100, 100, 9), "100 %");
        assert_eq!(told(0, 0, 9), "0 %");
    }
}
