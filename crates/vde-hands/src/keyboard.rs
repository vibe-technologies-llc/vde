use vde_core::Size;
use vde_keys::{Board, ROWS, Strike, UNITS_ACROSS, name};
use vde_toolkit::{
    App, Choice, Desk, Element, Heeded, Input, Place, Ready, Stroke, Tone,
    config::{KeyboardSize, Settings},
    wayland::{ForTheHands, Hands, WritesInto},
    widgets::{Icon, Measure, Rect, Sketch},
};

use crate::{
    deeds::{self, Deed, Does},
    error::Result,
    places::{self, Lies},
    proposals::Proposals,
    words,
};

const NAME: &str = "keyboard";
const BOTTOM: Lies = (500, 1000);
const SHADE: i32 = 12;
const AROUND: i32 = 10;
const HEAD: i32 = 32;
const BETWEEN: i32 = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    floats: bool,
    unit: f32,
    proposes: bool,
}

pub struct OnScreen {
    board: Board,
    form: Form,
    lies: Lies,
    does: Does,
    hands: Option<Hands>,
    proposals: Proposals,
    writes_into: WritesInto,
}

#[derive(Clone, Debug)]
pub enum Message {
    Told(ForTheHands),
    Stroked(Stroke),
    Takes(String),
    IsCarried(Stroke),
    Floats(bool),
    TurnsOff,
}

impl Form {
    pub fn of(settings: &Settings) -> Self {
        const SMALL: f32 = 42.0;
        const USUAL: f32 = 50.0;
        const LARGE: f32 = 62.0;

        let unit = match settings.ease.keyboard_size {
            KeyboardSize::Small => SMALL,
            KeyboardSize::Usual => USUAL,
            KeyboardSize::Large => LARGE,
        };

        Self {
            floats: settings.ease.does_the_keyboard_float,
            unit: (unit * settings.text.size.max(1.0) as f32).round(),
            proposes: settings.ease.proposes_words,
        }
    }

    fn keys_wide(self) -> i32 {
        (self.unit * UNITS_ACROSS).round() as i32
    }

    fn keys_tall(self) -> i32 {
        const AS_TALL_AS_WIDE: f32 = 0.92;

        (self.unit * AS_TALL_AS_WIDE * ROWS).round() as i32
    }

    fn outside(self) -> i32 {
        if self.floats { SHADE } else { 0 }
    }

    pub fn size(self) -> Size {
        let outside = self.outside();

        Size {
            width: self.keys_wide() + 2 * (AROUND + outside),
            height: self.keys_tall() + HEAD + BETWEEN + 2 * (AROUND + outside),
        }
    }
}

impl OnScreen {
    pub fn new(does: Does, hands: Option<Hands>, form: Form, lies: Lies) -> Self {
        Self {
            board: Board::default(),
            form,
            lies,
            does,
            hands,
            proposals: Proposals::of_the_language(),
            writes_into: WritesInto::default(),
        }
    }

    fn strikes(&mut self, stroke: Stroke) {
        const BACKSPACE: u32 = 14;
        const LAST_THAT_ONLY_HOLDS: [u32; 6] = [42, 29, 125, 56, 100, 58];

        for Strike { code, is_pressed } in self.board.stroked(stroke) {
            (self.does)(Deed::Strikes(Strike { code, is_pressed }));

            let is_kept_out = self.writes_into == WritesInto::ASecret;

            if is_kept_out || !is_pressed || LAST_THAT_ONLY_HOLDS.contains(&code) {
                continue;
            }

            match self.board.is_written_with(code) {
                Some(letter) => self
                    .proposals
                    .is_typed(letter, self.writes_into == WritesInto::Text),
                None if code == BACKSPACE => self.proposals.is_taken_back(),
                None => self.proposals.begins_anew(),
            }
        }
    }

    fn proposed(&self) -> Vec<String> {
        if self.form.proposes && self.writes_into != WritesInto::ASecret {
            self.proposals.all()
        } else {
            Vec::new()
        }
    }

    fn hears(&mut self, told: ForTheHands) {
        match told {
            ForTheHands::Keymap(keymap) => self.board.reads(&keymap),
            ForTheHands::Layout { layout, locked } => self.board.uses(layout, locked),

            ForTheHands::WritesInto(what) => {
                self.writes_into = what;
                self.proposals.begins_anew();
            }

            ForTheHands::Laid { name, across, down } if name == NAME => {
                self.lies = (across, down);
                places::keep(NAME, self.lies);
            }

            ForTheHands::Laid { .. } | ForTheHands::ClicksNext { .. } => {}
        }
    }

    fn head(&self) -> Element<Message> {
        const WIDEST: f32 = 480.0;
        const BESIDE_THE_KEYS: f32 = 2.0;

        let words: Vec<Choice<Message>> = self
            .proposed()
            .into_iter()
            .map(|word| Choice {
                text: word.clone(),
                tone: Tone::Plain,
                means: Message::Takes(word),
            })
            .collect();
        let handle = Element::Spread.stroked(Message::IsCarried);
        let (icon, told) = if self.form.floats {
            (Icon::Below, words::dock())
        } else {
            (Icon::Window, words::float())
        };
        let mut head = vec![Element::at_most(WIDEST, Element::Tiles(words, None))];

        head.extend([
            handle,
            Element::icon(icon, Some(Message::Floats(!self.form.floats))).told(told),
            Element::icon(Icon::Close, Some(Message::TurnsOff)).told(words::turn_off()),
        ]);
        Element::around(
            BESIDE_THE_KEYS,
            0.0,
            Element::as_tall_as(HEAD as f32, Element::row(head)),
        )
    }
}

impl App for OnScreen {
    type Message = Message;

    fn title(&self) -> String {
        name().to_owned()
    }

    fn place(&self) -> Place {
        Place::Keyboard {
            name: NAME,
            kept_free: if self.form.floats {
                0
            } else {
                self.form.size().height.unsigned_abs()
            },
            lies: self.lies,
        }
    }

    fn size(&self) -> Size {
        self.form.size()
    }

    fn size_within(&self, most: Size) -> Size {
        let Size { width, height } = self.form.size();

        Size {
            width: if self.form.floats {
                width.min(most.width)
            } else {
                most.width
            },
            height: height.min(most.height),
        }
    }

    fn card(&self, whole: Rect, measure: &Measure) -> Option<Rect> {
        let outside = measure.of(self.form.outside() as f32);

        Some(whole.inset(outside))
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        const CORNER: f32 = 12.0;

        let wear = *on.wear;

        if self.form.floats {
            let outside = on.of(self.form.outside() as f32);
            let corner = on.of(CORNER);

            on.card(whole.inset(outside), wear.ground, corner);
        } else {
            let thin = on.thin();

            on.fill(whole, wear.bar, 0.0);
            on.fill(
                Rect {
                    height: thin,
                    ..whole
                },
                wear.line,
                0.0,
            );
        }
    }

    fn view(&self) -> Element<Message> {
        let around = (AROUND + self.form.outside()) as f32;
        let keys = self
            .board
            .drawn(self.form.keys_tall() as f32, Message::Stroked);
        let all = Element::Flowing(0.0, vec![self.head(), Element::gap(BETWEEN as f32), keys]);

        Element::around(
            around,
            around,
            Element::page_as_wide_as(self.form.keys_wide() as f32, all),
        )
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if let Some(hands) = self.hands.take() {
            deeds::hear(hands, desk.post(), Message::Told);
        }
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        if Form::of(settings) != self.form || !settings.ease.types_on_the_screen {
            desk.close();
        }
    }

    fn hears(&mut self, input: Input<'_>, _: Rect, _: &Measure, _: &mut Desk<Message>) -> Heeded {
        if input == Input::Pointed(None) && self.board.leaves() {
            Heeded::Anew
        } else {
            Heeded::Not
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Told(told) => self.hears(told),
            Message::Stroked(stroke) => self.strikes(stroke),

            Message::Takes(word) => {
                if let Some(left) = self.proposals.takes(&word) {
                    (self.does)(Deed::Writes(left));
                }
            }

            Message::IsCarried(Stroke::Begins { .. }) if self.form.floats => {
                desk.carries_the_keyboard();
            }

            Message::IsCarried(_) => {}
            Message::Floats(floats) => set(|ease| ease.does_the_keyboard_float = floats),
            Message::TurnsOff => set(|ease| ease.types_on_the_screen = false),
        }
    }
}

fn set(change: impl FnOnce(&mut vde_toolkit::config::Ease)) {
    if let Err(error) = Settings::change(|settings| change(&mut settings.ease)) {
        eprintln!("vde-hands: the settings are as they were: {error}");
    }
}

pub fn shown() -> Result<()> {
    let ready = Ready::new()?;

    while ready.settings().ease.types_on_the_screen {
        let (does, hands) = deeds::taken()?;
        let form = Form::of(&ready.settings());

        ready.run(OnScreen::new(
            does,
            Some(hands),
            form,
            places::of(NAME, BOTTOM),
        ))?;
    }

    Ok(())
}
