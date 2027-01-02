use vde_core::Size;
use vde_toolkit::{
    App, Choice, Desk, Element, Place, Ready, Stroke, Tone,
    config::Settings,
    wayland::{Click, ForTheHands, Hands},
    widgets::{Icon, Measure, Rect, Sketch},
};

use crate::{
    deeds::{self, Deed, Does},
    error::Result,
    places::{self, Lies},
    words,
};

const NAME: &str = "clicks";
const TOP: Lies = (500, 0);
const SHADE: f32 = 12.0;
const AROUND: f32 = 6.0;
const ALL: [Click; 4] = [Click::Left, Click::Right, Click::Double, Click::Drag];

pub struct Bar {
    does: Does,
    hands: Option<Hands>,
    next: Click,
    is_holding: bool,
    lies: Lies,
}

#[derive(Clone, Debug)]
pub enum Message {
    Told(ForTheHands),
    Next(Click),
    IsCarried(Stroke),
}

impl Bar {
    pub fn new(does: Does, hands: Option<Hands>, lies: Lies) -> Self {
        Self {
            does,
            hands,
            next: Click::Left,
            is_holding: false,
            lies,
        }
    }
}

impl App for Bar {
    type Message = Message;

    fn title(&self) -> String {
        words::click_bar().to_owned()
    }

    fn place(&self) -> Place {
        Place::Keyboard {
            name: NAME,
            kept_free: 0,
            lies: self.lies,
        }
    }

    fn size(&self) -> Size {
        Size {
            width: 340,
            height: 68,
        }
    }

    fn card(&self, whole: Rect, measure: &Measure) -> Option<Rect> {
        let outside = measure.of(SHADE);

        Some(whole.inset(outside))
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        const CORNER: f32 = 12.0;

        let (outside, corner) = (on.of(SHADE), on.of(CORNER));
        let ground = on.wear.ground;

        on.card(whole.inset(outside), ground, corner);
    }

    fn view(&self) -> Element<Message> {
        const TALL: f32 = 32.0;
        const SIGN: f32 = 16.0;

        let choices = ALL
            .into_iter()
            .map(|click| Choice {
                text: name_of(click).to_owned(),
                tone: if self.is_holding && click != Click::Drag {
                    Tone::Faint
                } else {
                    Tone::Plain
                },
                means: Message::Next(click),
            })
            .collect();
        let chosen = ALL.iter().position(|click| *click == self.next);
        let handle = Element::Alone(Icon::Grip, SIGN)
            .stroked(Message::IsCarried)
            .told(words::move_it());

        Element::around(
            SHADE + AROUND,
            SHADE + AROUND,
            Element::as_tall_as(
                TALL,
                Element::row(vec![handle, Element::Tiles(choices, chosen)]),
            ),
        )
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if let Some(hands) = self.hands.take() {
            deeds::hear(hands, desk.post(), Message::Told);
        }
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        if !settings.ease.clicks_by_resting {
            desk.close();
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Told(ForTheHands::ClicksNext { click, is_holding }) => {
                self.next = click;
                self.is_holding = is_holding;
            }

            Message::Told(ForTheHands::Laid { name, across, down }) if name == NAME => {
                self.lies = (across, down);
                places::keep(NAME, self.lies);
            }

            Message::Next(click) => (self.does)(Deed::ClicksNext(click)),
            Message::IsCarried(Stroke::Begins { .. }) => desk.carries_the_keyboard(),
            Message::Told(_) | Message::IsCarried(_) => {}
        }
    }
}

fn name_of(click: Click) -> &'static str {
    match click {
        Click::Left => words::click_left(),
        Click::Right => words::click_right(),
        Click::Double => words::click_double(),
        Click::Drag => words::click_drag(),
    }
}

pub fn shown() -> Result<()> {
    let ready = Ready::new()?;
    let (does, hands) = deeds::taken()?;

    ready.run(Bar::new(does, Some(hands), places::of(NAME, TOP)))?;
    Ok(())
}
