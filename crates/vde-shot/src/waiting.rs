use std::{
    rc::Rc,
    sync::mpsc::{RecvTimeoutError, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use vde_core::Size;
use vde_toolkit::{
    App, Area, Desk, Drawn, Element, Place, Tone, Wide,
    config::{Pictures, Settings},
    widgets::{Icon, Rect},
};

use crate::{
    parts::{self, Word},
    words,
};

pub const UNTIL_THE_COVER_IS_GONE: Duration = Duration::from_millis(200);
const LEAVES_IN: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Now,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Goes,
    Ends(Ended),
}

pub struct Countdown {
    began: Instant,
    over: Instant,
    screen: Option<String>,
    says: Sender<Ended>,
    is_still: bool,
}

impl Countdown {
    fn left(&self) -> u32 {
        let left = self.over.saturating_duration_since(Instant::now());

        (left.as_secs_f32().ceil() as u32).max(1)
    }

    fn share_left(&self) -> f32 {
        let whole = self.over.duration_since(self.began).as_secs_f32();
        let left = self.over.saturating_duration_since(Instant::now());

        (left.as_secs_f32() / whole.max(f32::EPSILON)).clamp(0.0, 1.0)
    }

    fn is_to_be_gone(&self) -> bool {
        Instant::now() + LEAVES_IN >= self.over
    }

    fn rail(&self) -> Element<Message> {
        const WIDE: f32 = 120.0;
        const TALL: f32 = 3.0;

        let share = if self.is_still {
            self.left() as f32 / self.over.duration_since(self.began).as_secs_f32().max(1.0)
        } else {
            self.share_left()
        };

        Element::Drawn(Drawn {
            wide: Some(WIDE),
            tall: TALL,
            draw: Rc::new(move |rect, on| {
                let (rest, filled) = (on.wear.lifted, on.wear.accent);
                let round = rect.height / 2.0;

                on.fill(rect, rest, round);
                on.fill(
                    Rect {
                        width: (rect.width * share.min(1.0)).max(rect.height),
                        ..rect
                    },
                    filled,
                    round,
                );
            }),
        })
    }
}

impl App for Countdown {
    type Message = Message;

    fn title(&self) -> String {
        words::screenshot().to_owned()
    }

    fn place(&self) -> Place {
        Place::Level
    }

    fn screen(&self) -> Option<String> {
        self.screen.clone()
    }

    fn size(&self) -> Size {
        Size {
            width: 640,
            height: 100,
        }
    }

    fn settled(&mut self, settings: &Settings, _desk: &mut Desk<Message>) {
        self.is_still = settings.motion.is_reduced();
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        const OFTEN: Duration = Duration::from_millis(33);

        let post = desk.post();
        let over = self.over;

        thread::spawn(move || {
            while Instant::now() < over && post.send(Message::Goes) {
                thread::sleep(OFTEN);
            }
        });
    }

    fn view(&self) -> Element<Message> {
        const ABOVE: f32 = 16.0;
        const REACHES_TO_THE_TOP: f32 = 2400.0;
        const LEAST: f32 = 28.0;

        let seconds = Element::heading(words::delay_seconds(self.left()));
        let told = Element::apart(4, vec![Element::text(words::capturing_in()), seconds]);
        let now = Area {
            ground: vde_toolkit::Ground::Button,
            wide: Wide::Snug,
            around: (10.0, 0.0),
            least: LEAST,
            means: Some(Message::Ends(Ended::Now)),
            ..Area::of("now", Element::text(words::capture_now()))
        };
        let stops = Word::sign(
            Icon::Close,
            15.0,
            words::take_nothing(),
            Some(Message::Ends(Ended::Stopped)),
        );

        let bar = parts::top_bar(vec![Element::apart(
            10,
            vec![
                parts::sign(Icon::Timer, 16.0, Tone::Accent),
                told,
                self.rail(),
                now.into(),
                stops.element(),
            ],
        )]);

        Element::stacked(vec![
            Element::gap(ABOVE),
            Element::middle(Element::LookedAt(Rc::new(|_| Message::Goes), Box::new(bar))),
            Element::gap(REACHES_TO_THE_TOP),
        ])
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Goes if self.is_to_be_gone() => desk.close(),
            Message::Goes => {}

            Message::Ends(ended) => {
                let _ = self.says.send(ended);

                desk.close();
            }
        }
    }
}

pub fn waits(delay: u32, screen: Option<String>) -> bool {
    const LEAST_COUNTED: u32 = 2;

    let delay = delay.min(Pictures::LONGEST_DELAY);
    let length = Duration::from_secs(delay.into()).max(UNTIL_THE_COVER_IS_GONE);

    let (says, said) = channel();

    if delay >= LEAST_COUNTED {
        let began = Instant::now();
        let countdown = Countdown {
            began,
            over: began + length,
            screen,
            says,
            is_still: false,
        };

        thread::spawn(move || {
            if let Err(error) = vde_toolkit::run(countdown) {
                eprintln!("vde-shot: nobody sees how long it waits: {error}");
            }
        });
    }

    goes_on_after(length, Instant::now() + length, &said)
}

fn goes_on_after(length: Duration, over: Instant, said: &std::sync::mpsc::Receiver<Ended>) -> bool {
    match said.recv_timeout(length) {
        Ok(Ended::Stopped) => false,

        Ok(Ended::Now) => {
            thread::sleep(LEAVES_IN.min(over.saturating_duration_since(Instant::now())));
            true
        }

        Err(RecvTimeoutError::Timeout) => true,

        Err(RecvTimeoutError::Disconnected) => {
            thread::sleep(over.saturating_duration_since(Instant::now()));
            true
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::{
        sync::mpsc::channel,
        time::{Duration, Instant},
    };

    use vde_toolkit::{App, Desk};

    use super::{Countdown, Ended, LEAVES_IN, Message, goes_on_after};

    pub fn countdown(left: Duration) -> (Countdown, std::sync::mpsc::Receiver<Ended>) {
        let (says, said) = channel();
        let now = Instant::now();

        (
            Countdown {
                began: now,
                over: now + left,
                screen: None,
                says,
                is_still: false,
            },
            said,
        )
    }

    #[test]
    fn escape_does_not_end_the_countdown() {
        let (countdown, _said) = countdown(Duration::from_secs(5));

        assert!(countdown.commands().is_empty());
    }

    #[test]
    fn the_countdown_takes_it_now_or_not_at_all_as_it_is_told() {
        for (ended, goes_on) in [(Ended::Now, true), (Ended::Stopped, false)] {
            let (mut countdown, said) = countdown(Duration::from_millis(50));

            countdown.update(Message::Ends(ended), &mut Desk::default());

            let length = Duration::from_secs(60);
            let over = Instant::now() + Duration::from_millis(20);

            assert_eq!(goes_on_after(length, over, &said), goes_on);
        }
    }

    #[test]
    fn what_counts_is_gone_well_before_the_picture_is_taken() {
        let (early, _said) = countdown(Duration::from_secs(5));
        let (late, _said) = countdown(LEAVES_IN);

        assert!(!early.is_to_be_gone());
        assert!(late.is_to_be_gone());
        assert_eq!(early.left(), 5);
    }
}
