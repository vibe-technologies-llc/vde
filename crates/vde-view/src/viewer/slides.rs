use std::{rc::Rc, thread, time::Duration};

use vde_toolkit::{
    Afloat, BarButton, Desk, Element, Leads, Tone,
    widgets::{Icon, Measure, Rect},
};
use vde_work::name_of;

use super::{Message, Viewer, commands::checked};
use crate::{seen_as::plain_button, words};

const FROM_THE_FOOT: f32 = 24.0;

#[derive(Debug)]
pub(super) struct Slides {
    pub number: u64,
    pub is_paused: bool,
    pub lasts: u64,
    pub moves: u64,
    pub shows_its_bar: bool,
}

impl Slides {
    const USUALLY_LASTS: u64 = 5;

    const fn new() -> Self {
        Self {
            number: 0,
            is_paused: false,
            lasts: Self::USUALLY_LASTS,
            moves: 0,
            shows_its_bar: true,
        }
    }
}

impl Viewer {
    pub(super) fn show_one_after_another(&mut self, desk: &mut Desk<Message>) {
        if let Some(slides) = &mut self.slides {
            slides.is_paused = !slides.is_paused;
        } else {
            self.enters(self.at);
            self.shows_the_details = false;
            self.slides = Some(Slides::new());
            self.fill_the_screen(true, desk);
            self.hides_the_bar_later(desk);
        }

        self.await_the_next(desk);
    }

    pub(super) fn shows_each_for(&mut self, seconds: u64, desk: &Desk<Message>) {
        if let Some(slides) = &mut self.slides {
            slides.lasts = seconds;
        }

        self.await_the_next(desk);
    }

    pub(super) fn await_the_next(&mut self, desk: &Desk<Message>) {
        let Some(slides) = self.slides.as_mut().filter(|slides| !slides.is_paused) else {
            return;
        };

        self.slid += 1;
        slides.number = self.slid;

        let (number, lasts, post) = (self.slid, slides.lasts, desk.post());

        thread::spawn(move || {
            thread::sleep(Duration::from_secs(lasts));
            post.send(Message::Tick(number))
        });
    }

    pub(super) fn tick(&mut self, number: u64, desk: &Desk<Message>) {
        let is_due = self
            .slides
            .as_ref()
            .is_some_and(|slides| slides.number == number && !slides.is_paused);

        if is_due {
            let next = (self.at + 1) % self.all.len().max(1);

            self.go_to(next);
            self.await_the_next(desk);
        }
    }

    pub(super) fn has_moved_over_the_slides(&mut self, desk: &Desk<Message>) -> bool {
        let Some(slides) = &mut self.slides else {
            return false;
        };

        slides.moves += 1;

        if std::mem::replace(&mut slides.shows_its_bar, true) {
            return false;
        }

        self.hides_the_bar_later(desk);
        true
    }

    pub(super) fn hides_the_bar_later(&self, desk: &Desk<Message>) {
        const SHOWN_FOR: Duration = Duration::from_millis(2500);

        let Some(moves) = self.slides.as_ref().map(|slides| slides.moves) else {
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            thread::sleep(SHOWN_FOR);
            post.send(Message::HidesTheBar(moves))
        });
    }

    pub(super) fn hides_the_bar(&mut self, moves: u64, desk: &Desk<Message>) {
        match &mut self.slides {
            Some(slides) if slides.moves == moves => slides.shows_its_bar = false,
            Some(_) => self.hides_the_bar_later(desk),
            None => {}
        }
    }

    pub(super) fn bar_of_the_slides(&self) -> Option<Afloat<Message>> {
        const LASTS: [u64; 5] = [2, 3, 5, 10, 30];
        const ALONG: f32 = 0.6;

        let slides = self.slides.as_ref().filter(|slides| slides.shows_its_bar)?;
        let path = self.shown()?;
        let now = slides.lasts;
        let does = |icon, told: &str, means| {
            plain_button(Some(icon), String::new(), means).told(told.to_owned())
        };
        let (icon, told) = if slides.is_paused {
            (Icon::Play, words::play())
        } else {
            (Icon::Pause, words::pause())
        };
        let lasts = Element::BarButton(BarButton {
            icon: None,
            swatch: None,
            text: words::seconds(now),
            is_chosen: false,
            is_main: false,
            is_small: true,
            leads: Leads::ToAList,
            means: None,
            menu: Some(Rc::new(move || {
                vec![
                    LASTS
                        .map(|lasts| {
                            checked(lasts == now, words::seconds(lasts), Message::Every(lasts))
                        })
                        .into(),
                ]
            })),
        });
        let place = words::place_of(self.all.len() as u64, (self.at + 1).to_string());

        let mut all = vec![
            does(Icon::Previous, words::previous(), Message::Step(-1)),
            does(icon, told, Message::ShowOneAfterAnother),
            does(Icon::Next, words::next(), Message::Step(1)),
            Element::Fence(ALONG),
            lasts,
            Element::Fence(ALONG),
        ];

        if !self.is_narrow() {
            all.extend([
                Element::blank(6.0, 1.0),
                Element::at_most(320.0, Element::toned(name_of(path), Tone::Faint)),
                Element::blank(8.0, 1.0),
                Element::toned(place, Tone::Faint),
                Element::blank(6.0, 1.0),
            ]);
        }

        all.push(does(Icon::Close, words::end_slide_show(), Message::Leave));

        Some(Afloat {
            place: Rc::new(|over: Rect, size: (f32, f32), measure: &Measure| {
                (
                    over.x + (over.width - size.0) / 2.0,
                    over.bottom() - measure.of(FROM_THE_FOOT) - size.1,
                )
            }),
            inner: Element::Bar(all),
        })
    }
}
