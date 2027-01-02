use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, mpsc::Sender},
};

use parking_lot::Mutex;
use vde_core::{Chord, Key, Modifiers, Picture, Rect as Area, Size};
use vde_toolkit::{
    Afloat, App, Command, Desk, Drawn, Element, Heeded, Input, Place, Post, Stroke, Tone,
    config::{ColourFormat, ColourSample},
    page_head::parting,
    widgets::{Icon, Measure, Rect, Sketch},
};

use crate::{
    bar,
    colours::{self, Colour},
    hidden::Hidden,
    light::Unclipped,
    loupe::{self, Glass},
    marks::At,
    part::{colour_at, mean_around},
    parts::{self, Choice},
    screens::Screens,
    signs::Signs,
    steering, words,
};

pub type Shared = Arc<Mutex<Aiming>>;
pub type Others = Arc<Mutex<Vec<(usize, Post<Message>)>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aim {
    pub screen: usize,
    pub pixel: (i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aiming {
    pub sample: ColourSample,
    pub format: Option<ColourFormat>,
    aim: Option<Aim>,
    pointer: Option<(usize, f32, f32)>,
    led_by_keys_on: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picked {
    pub colour: Colour,
    pub screen: usize,
    pub at: (f32, f32),
}

#[derive(Clone, Debug, PartialEq)]
enum Found<'a> {
    Colour(Colour),
    Hidden(&'a str),
}

pub struct Covers {
    pub screens: Screens,
    pub pictures: Vec<Picture>,
    pub light: Vec<Option<Unclipped>>,
    pub hidden: Hidden,
}

#[derive(Clone, Debug)]
pub enum Message {
    Stroke(Stroke),
    Move(i32, i32),
    Sample(ColourSample),
    Format(ColourFormat),
    Take,
    Changed,
    Over,
    Nothing,
}

pub struct Cover {
    screen: usize,
    covers: Arc<Covers>,
    aiming: Shared,
    says: Sender<Option<Picked>>,
    others: Others,
    signs: Signs,
    wheeled: f32,
    bar_at: Rc<Cell<Rect>>,
}

impl Aiming {
    pub const fn new(sample: ColourSample, format: Option<ColourFormat>) -> Self {
        Self {
            sample,
            format,
            aim: None,
            pointer: None,
            led_by_keys_on: None,
        }
    }

    fn written_in(&self) -> ColourFormat {
        self.format.unwrap_or_default()
    }
}

impl Covers {
    fn found(&self, aim: Aim, sample: ColourSample) -> Option<Found<'_>> {
        let picture = self.pictures.get(aim.screen)?;
        let name = &self.screens.get(aim.screen).name;

        let hidden = self
            .hidden
            .at(name, aim.pixel, colour_at(picture, aim.pixel)?);

        if let Some(program) = hidden {
            return Some(Found::Hidden(program));
        }

        let near = mean_around(picture, aim.pixel, sample.reach())?;
        let light = self.light.get(aim.screen).and_then(Option::as_ref);
        let signal = light.and_then(|light| light.mean_around(aim.pixel, sample.reach()));

        Some(Found::Colour(Colour::seen(near, signal)))
    }

    fn share_of(&self, aim: Aim) -> (f32, f32) {
        let Size { width, height } = self.screens.get(aim.screen).pixels;
        let along = |at: i32, length: i32| (at as f32 + 0.5) / length.max(1) as f32;

        (along(aim.pixel.0, width), along(aim.pixel.1, height))
    }

    fn middle_of(&self, screen: usize) -> Aim {
        let Size { width, height } = self.screens.get(screen).pixels;

        Aim {
            screen,
            pixel: (width / 2, height / 2),
        }
    }

    fn under(&self, screen: usize, (across, down): (f32, f32)) -> Aim {
        let Size { width, height } = self.screens.get(screen).pixels;
        let along = |share: f32, length: i32| {
            ((share * length as f32) as i32).clamp(0, (length - 1).max(0))
        };

        Aim {
            screen,
            pixel: (along(across, width), along(down, height)),
        }
    }

    fn stepped(&self, aim: Aim, (across, down): (i32, i32)) -> Aim {
        let (x, y) = (aim.pixel.0 + across, aim.pixel.1 + down);
        let within = |screen: usize, (x, y): (i32, i32)| {
            let Size { width, height } = self.screens.get(screen).pixels;

            Aim {
                screen,
                pixel: (x.clamp(0, width - 1), y.clamp(0, height - 1)),
            }
        };

        let here = within(aim.screen, (x, y));

        if here.pixel == (x, y) {
            return here;
        }

        let beyond = self.screens.on_the_desk(aim.screen, Area::new(x, y, 1, 1));
        let corner = At::new(beyond.origin.x as f32, beyond.origin.y as f32);

        match self.screens.holding(corner) {
            Some(screen) if screen != aim.screen => {
                let (_, seen) = self.screens.seen_on(beyond);

                within(screen, (seen.origin.x, seen.origin.y))
            }

            _ => here,
        }
    }
}

impl Cover {
    pub fn over(
        (screen, covers): (usize, Arc<Covers>),
        aiming: Shared,
        says: Sender<Option<Picked>>,
        others: Others,
    ) -> Self {
        Self {
            screen,
            covers,
            aiming,
            says,
            others,
            signs: Signs::default(),
            wheeled: 0.0,
            bar_at: Rc::default(),
        }
    }

    #[must_use]
    pub fn naming(self, signs: Signs) -> Self {
        Self { signs, ..self }
    }

    fn say(&self, picked: Option<Picked>, desk: &mut Desk<Message>) {
        self.tell_the_others(&Message::Over);

        let _ = self.says.send(picked);

        desk.close();
    }

    fn tell_the_others(&self, message: &Message) {
        for (screen, other) in self.others.lock().iter() {
            if *screen != self.screen {
                other.send(message.clone());
            }
        }
    }

    fn take(&self, desk: &mut Desk<Message>) {
        let Aiming { aim, sample, .. } = *self.aiming.lock();

        let Some(aim) = aim else {
            return;
        };

        if let Some(Found::Colour(colour)) = self.covers.found(aim, sample) {
            let picked = Picked {
                colour,
                screen: aim.screen,
                at: self.covers.share_of(aim),
            };

            self.say(Some(picked), desk);
        }
    }

    fn points(&self, (across, down): (f32, f32)) {
        let pointer = Some((self.screen, across, down));
        let mut aiming = self.aiming.lock();

        if aiming.pointer != pointer {
            aiming.pointer = pointer;
            aiming.led_by_keys_on = None;
            aiming.aim = Some(self.covers.under(self.screen, (across, down)));
        }
    }

    fn changes(&self, change: impl FnOnce(&mut Aiming)) {
        let (before, after) = {
            let mut aiming = self.aiming.lock();

            let before = *aiming;

            change(&mut aiming);
            (before, *aiming)
        };
        let of = |aiming: Aiming| aiming.aim.map(|aim| aim.screen);

        let concerns_the_others = before.sample != after.sample
            || before.format != after.format
            || [of(before), of(after)]
                .into_iter()
                .flatten()
                .any(|screen| screen != self.screen);

        if concerns_the_others {
            self.tell_the_others(&Message::Changed);
        }
    }

    fn told(&self, aiming: &Aiming) -> String {
        let aim = aiming
            .aim
            .filter(|_| aiming.led_by_keys_on == Some(self.screen));
        let Some((aim, found)) =
            aim.and_then(|aim| Some((aim, self.covers.found(aim, aiming.sample)?)))
        else {
            return String::new();
        };

        match found {
            Found::Hidden(program) => words::hidden_here(self.name_of(program)),

            Found::Colour(colour) => words::color_at(
                aim.pixel.0,
                colours::written(colour, aiming.written_in()),
                aim.pixel.1,
            ),
        }
    }

    fn name_of(&self, program: &str) -> String {
        self.signs
            .of(program)
            .map_or_else(|| program.to_owned(), |sign| sign.name.clone())
    }

    fn what_is_hidden(&self, aiming: &Aiming) -> Option<String> {
        let aim = aiming.aim.filter(|aim| aim.screen == self.screen)?;

        match self.covers.found(aim, aiming.sample)? {
            Found::Hidden(program) => Some(words::hidden_here(self.name_of(program))),
            Found::Colour(_) => None,
        }
    }

    fn bar(aiming: &Aiming) -> Element<Message> {
        let samples = ColourSample::ALL
            .into_iter()
            .map(|sample| {
                Choice::checked(
                    name_of_a_sample(sample),
                    sample == aiming.sample,
                    Message::Sample(sample),
                )
            })
            .collect();
        let sample = parts::value(
            ("sample", &format!("{}\tS", words::sample_size())),
            None,
            name_of_a_sample(aiming.sample),
            parts::list(samples),
        );
        let format = aiming.format.map(|format| {
            let formats = ColourFormat::ALL
                .into_iter()
                .map(|other| {
                    Choice::checked(
                        colours::name_of(other),
                        other == format,
                        Message::Format(other),
                    )
                })
                .collect();

            parts::value(
                ("format", &format!("{}\tF", words::color_format())),
                None,
                colours::name_of(format),
                parts::list(formats),
            )
        });

        parts::top_bar(
            [
                parts::sign(Icon::Palette, 16.0, Tone::Accent),
                Element::blank(6.0, 1.0),
                Element::text(words::click_a_colour()),
                Element::blank(2.0, 1.0),
                parting(),
                sample,
            ]
            .into_iter()
            .chain(format)
            .chain([parting(), bar::leaving(Message::Nothing)])
            .collect(),
        )
    }
}

impl App for Cover {
    type Message = Message;

    fn title(&self) -> String {
        words::color_picker().to_owned()
    }

    fn place(&self) -> Place {
        Place::Cover
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        self.others.lock().push((self.screen, desk.post()));
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        measure: &Measure,
        _: &mut Desk<Message>,
    ) -> Heeded {
        const A_NOTCH: f32 = 99.0;

        let Input::Wheeled(_, by) = input else {
            return Heeded::Not;
        };

        self.wheeled += by / measure.of(A_NOTCH);

        if self.wheeled.abs() < 0.5 {
            return Heeded::AsBefore;
        }

        let is_larger = self.wheeled < 0.0;

        self.wheeled -= self.wheeled.signum();
        self.changes(|aiming| aiming.sample = aiming.sample.grown(is_larger));
        Heeded::Anew
    }

    fn view(&self) -> Element<Message> {
        const FROM_THE_TOP: f32 = 16.0;

        let aiming = *self.aiming.lock();
        let covers = Arc::clone(&self.covers);
        let (screen_of_this, kept_clear) = (self.screen, Rc::clone(&self.bar_at));
        let bar_at = Rc::clone(&self.bar_at);
        let hidden = self.what_is_hidden(&aiming);

        let about_what_is_hidden = hidden.map(|hidden| Afloat {
            place: Rc::new(|screen, (width, height), measure| {
                const FROM_THE_FOOT: f32 = 72.0;

                (
                    (screen.x + (screen.width - width) / 2.0).round(),
                    (screen.bottom() - measure.of(FROM_THE_FOOT) - height).round(),
                )
            }),
            inner: parts::note(&hidden),
        });

        let picture = Element::Drawn(Drawn {
            wide: None,
            tall: 0.0,
            draw: Rc::new(move |screen, on| {
                let picture = &covers.pictures[screen_of_this];

                on.picture(screen, picture);

                let Some(aim) = aiming.aim.filter(|aim| aim.screen == screen_of_this) else {
                    return;
                };
                let Some(found) = covers.found(aim, aiming.sample) else {
                    return;
                };

                let (colour, written, below) = match found {
                    Found::Hidden(_) => (
                        [0; 3],
                        words::hidden().to_owned(),
                        format!("{}, {}", aim.pixel.0, aim.pixel.1),
                    ),

                    Found::Colour(colour) => (
                        colour.near,
                        colours::in_the_glass(colour, aiming.written_in()),
                        below(colour, aiming.written_in()),
                    ),
                };

                let along = |at: i32, length: i32| (at as f32 + 0.5) / length.max(1) as f32;
                let aimed = (
                    screen.x + along(aim.pixel.0, picture.size.width) * screen.width,
                    screen.y + along(aim.pixel.1, picture.size.height) * screen.height,
                );
                let is_led_by_keys = aiming.led_by_keys_on.is_some();
                let is_on_the_bar = kept_clear.get().holds(aimed.0, aimed.1);

                if is_on_the_bar && !is_led_by_keys {
                    return;
                }

                if is_led_by_keys {
                    draw_where_it_aims(aimed, on);
                }

                let glass = Glass {
                    picture,
                    pixel: aim.pixel,
                    is_wide: true,
                    reach: aiming.sample.reach(),
                    colour,
                    written,
                    below,
                };

                loupe::draw(screen, on, glass, aimed);
            }),
        });

        let bar = Afloat {
            place: Rc::new(move |screen, (width, height), measure| {
                let left = (screen.x + (screen.width - width) / 2.0).round();
                let top = screen.y + measure.of(FROM_THE_TOP).round();

                bar_at.set(Rect::new(left, top, width, height));
                (left, top)
            }),
            inner: Self::bar(&aiming),
        };

        picture
            .stroked(Message::Stroke)
            .called(words::color_picker())
            .spoken(self.told(&aiming))
            .under([bar].into_iter().chain(about_what_is_hidden).collect())
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Stroke(
                Stroke::Over { across, down }
                | Stroke::Begins { across, down }
                | Stroke::Goes { across, down },
            ) => {
                let before = self.aiming.lock().aim.map(|aim| aim.screen);

                self.points((across, down));

                if before.is_some_and(|screen| screen != self.screen) {
                    self.tell_the_others(&Message::Changed);
                }
            }

            Message::Stroke(Stroke::Ends) | Message::Take => self.take(desk),

            Message::Move(across, down) => {
                let (covers, screen) = (&self.covers, self.screen);

                self.changes(|aiming| {
                    let from = aiming.aim.unwrap_or_else(|| covers.middle_of(screen));

                    aiming.led_by_keys_on = Some(screen);
                    aiming.aim = Some(if aiming.aim.is_none() {
                        from
                    } else {
                        covers.stepped(from, (across, down))
                    });
                });
            }

            Message::Sample(sample) => self.changes(|aiming| aiming.sample = sample),
            Message::Format(format) => self.changes(|aiming| aiming.format = Some(format)),
            Message::Changed => {}
            Message::Over => desk.close(),
            Message::Nothing => self.say(None, desk),
        }
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.say(None, desk);
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let plain = |key| Chord::new(Modifiers::NONE, key);
        let aiming = *self.aiming.lock();

        let format = aiming.format.map(|format| {
            Command::new(
                Icon::Letters,
                words::color_format(),
                Message::Format(format.next()),
            )
            .on(plain(Key::Letter('f')))
        });

        [
            Command::new(Icon::Close, words::take_nothing(), Message::Nothing)
                .on(plain(Key::Escape)),
            Command::new(Icon::Check, words::pick_it(), Message::Take).on(plain(Key::Enter)),
            Command::new(Icon::Check, words::pick_it(), Message::Take).on(plain(Key::Letter(' '))),
            Command::new(
                Icon::Checkers,
                words::sample_size(),
                Message::Sample(aiming.sample.next()),
            )
            .on(plain(Key::Letter('s'))),
        ]
        .into_iter()
        .chain(format)
        .chain(steering::steps(Message::Move))
        .collect()
    }
}

fn name_of_a_sample(sample: ColourSample) -> String {
    match sample {
        ColourSample::One => words::one_pixel().to_owned(),
        _ => words::mean_of_pixels(sample.across()),
    }
}

fn below(colour: Colour, above: ColourFormat) -> String {
    if colour.is_past_srgb() {
        return words::outside_srgb().to_owned();
    }

    match above {
        ColourFormat::Rgb | ColourFormat::Css => colours::written(colour, ColourFormat::Hex),
        _ => format!("rgb {}", colours::written(colour, ColourFormat::Rgb)),
    }
}

fn draw_where_it_aims((x, y): (f32, f32), on: &mut Sketch<'_>) {
    const ARM: f32 = 9.0;
    const GAP: f32 = 3.0;

    let (arm, gap, thin) = (on.of(ARM).round(), on.of(GAP).round(), on.thin().round());
    let (x, y) = (x.floor(), y.floor());
    let (ink, rim) = (on.wear.text, on.wear.ground);

    for (across, down) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        let (from, to): (f32, f32) = (gap, gap + arm);
        let near = (x + across * from, y + down * from);
        let far = (x + across * to, y + down * to);

        let line = Rect::new(
            near.0.min(far.0),
            near.1.min(far.1),
            (far.0 - near.0).abs().max(thin),
            (far.1 - near.1).abs().max(thin),
        );

        on.fill(line.inset(-thin), rim, 0.0);
        on.fill(line, ink, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            mpsc::{Receiver, channel},
        },
        time::Duration,
    };

    use parking_lot::Mutex;
    use vde_core::{Pixels, Rect, Size};
    use vde_toolkit::{
        App, Desk, Heeded, Input, Offscreen, Stroke,
        config::{ColourFormat, ColourSample, Settings},
        wayland::Pointed,
        widgets::{self, Measure},
    };

    use super::{Aim, Aiming, Cover, Covers, Message, Others, Picked, Shared};
    use crate::{
        hidden::Hidden,
        light::Unclipped,
        screens::{Screens, Seen},
    };

    const SIDE: i32 = 100;

    struct Rig {
        covers: Vec<Cover>,
        aiming: Shared,
        said: Receiver<Option<Picked>>,
        desk: Desk<Message>,
    }

    impl Rig {
        fn of(screens: i32) -> Self {
            Self::with(screens, None, Hidden::default())
        }

        fn with(screens: i32, light: Option<Unclipped>, hidden: Hidden) -> Self {
            let seen: Vec<_> = (0..screens)
                .map(|screen| Seen {
                    name: format!("DP-{screen}"),
                    at: Rect::new(screen * SIDE, 0, SIDE, SIDE),
                    pixels: Size {
                        width: SIDE,
                        height: SIDE,
                    },
                })
                .collect();
            let pictures = (0..screens)
                .map(|screen| {
                    let pixels = Pixels {
                        size: Size {
                            width: SIDE,
                            height: SIDE,
                        },
                        bytes: (0..SIDE * SIDE)
                            .flat_map(|at| {
                                [screen as u8, (at / SIDE) as u8, (at % SIDE) as u8, 255]
                            })
                            .collect(),
                    };

                    pixels.into()
                })
                .collect();

            let covers = Arc::new(Covers {
                screens: Screens::laid_out(&seen),
                pictures,
                light: vec![light],
                hidden,
            });
            let aiming = Arc::new(Mutex::new(Aiming::new(
                ColourSample::One,
                Some(ColourFormat::Hex),
            )));
            let (says, said) = channel();
            let others = Others::default();

            Self {
                covers: (0..screens as usize)
                    .map(|screen| {
                        Cover::over(
                            (screen, Arc::clone(&covers)),
                            Arc::clone(&aiming),
                            says.clone(),
                            Arc::clone(&others),
                        )
                    })
                    .collect(),
                aiming,
                said,
                desk: Desk::default(),
            }
        }

        fn hears(&mut self, screen: usize, message: Message) {
            self.covers[screen].update(message, &mut self.desk);
        }

        fn took(&self) -> Option<[u8; 3]> {
            self.said
                .try_recv()
                .unwrap()
                .map(|picked| picked.colour.near)
        }

        fn aim(&self) -> Option<Aim> {
            self.aiming.lock().aim
        }
    }

    const fn over(across: f32, down: f32) -> Message {
        Message::Stroke(Stroke::Over { across, down })
    }

    const fn begins(across: f32, down: f32) -> Message {
        Message::Stroke(Stroke::Begins { across, down })
    }

    #[test]
    fn a_colour_is_that_of_the_pixel_and_escape_takes_none() {
        let mut rig = Rig::of(1);

        rig.hears(0, begins(1.0, 0.305));
        rig.hears(0, Message::Stroke(Stroke::Ends));

        assert_eq!(rig.took(), Some([99, 30, 0]));

        rig.hears(0, Message::Nothing);

        assert_eq!(rig.took(), None);
    }

    #[test]
    fn the_arrows_go_pixel_by_pixel_and_a_click_where_the_pointer_rests_takes_what_they_found() {
        let mut rig = Rig::of(1);

        rig.hears(0, over(0.5, 0.5));
        rig.hears(0, Message::Move(1, 0));
        rig.hears(0, Message::Move(0, -10));
        rig.hears(0, begins(0.5, 0.5));
        rig.hears(0, Message::Stroke(Stroke::Ends));

        assert_eq!(rig.took(), Some([51, 40, 0]));

        rig.hears(0, over(0.1, 0.5));
        rig.hears(0, Message::Take);

        assert_eq!(rig.took(), Some([10, 50, 0]));
    }

    #[test]
    fn the_first_arrow_begins_in_the_middle_and_none_leaves_the_screens() {
        let mut rig = Rig::of(1);

        rig.hears(0, Message::Move(1, 0));

        assert_eq!(
            rig.aim(),
            Some(Aim {
                screen: 0,
                pixel: (50, 50)
            })
        );

        rig.hears(0, Message::Move(-400, 400));

        assert_eq!(
            rig.aim(),
            Some(Aim {
                screen: 0,
                pixel: (0, 99)
            })
        );
    }

    #[test]
    fn the_arrows_go_on_over_to_the_screen_beside_and_only_one_screen_shows_the_glass() {
        let mut rig = Rig::of(2);

        rig.hears(0, over(0.995, 0.2));
        rig.hears(0, Message::Move(1, 0));

        assert_eq!(
            rig.aim(),
            Some(Aim {
                screen: 1,
                pixel: (0, 20)
            })
        );

        rig.hears(0, Message::Take);

        assert_eq!(rig.took(), Some([0, 20, 1]));
    }

    #[test]
    fn a_larger_sample_takes_the_mean_of_what_lies_around() {
        let mut rig = Rig::of(1);

        rig.hears(0, over(0.0, 0.0));
        rig.hears(0, Message::Sample(ColourSample::Five));
        rig.hears(0, Message::Take);

        assert_eq!(rig.took(), Some([1, 1, 0]));
    }

    #[test]
    fn what_the_arrows_found_is_spoken_and_what_the_pointer_found_is_not() {
        let mut rig = Rig::of(1);

        rig.hears(0, over(0.5, 0.5));

        let told = |rig: &Rig| rig.covers[0].told(&rig.aiming.lock());

        assert!(told(&rig).is_empty());

        rig.hears(0, Message::Move(1, 0));

        assert_eq!(told(&rig), "#333200 at 51, 50");
    }

    #[test]
    fn where_a_colour_was_picked_is_told_with_it() {
        let mut rig = Rig::of(2);

        rig.hears(1, over(0.255, 0.505));
        rig.hears(1, Message::Take);

        let picked = rig.said.try_recv().unwrap().unwrap();

        assert_eq!(picked.screen, 1);
        assert!((picked.at.0 - 0.255).abs() < 0.001 && (picked.at.1 - 0.505).abs() < 0.001);
    }

    #[test]
    fn a_colour_past_srgb_is_told_as_one_and_has_the_nearest_within_it_too() {
        let size = Size {
            width: SIDE,
            height: SIDE,
        };
        let red = Unclipped::holding(size, [0x3ce6, 0xa963, 0xa507, 0x3c00]);
        let mut rig = Rig::with(1, Some(red), Hidden::default());

        rig.hears(0, over(0.995, 0.005));
        rig.hears(0, Message::Take);

        let picked = rig.said.try_recv().unwrap().unwrap();

        assert!(picked.colour.is_past_srgb());
        assert_eq!(picked.colour.near, [99, 0, 0]);
    }

    #[test]
    fn a_window_that_hides_from_screenshots_gives_no_colour_and_is_named() {
        let hidden = Hidden::one("DP-0", "org.example.Bank", Rect::new(0, 0, SIDE, SIDE));
        let mut rig = Rig::with(1, None, hidden);

        rig.hears(0, over(0.0, 0.0));
        rig.hears(0, Message::Take);

        assert!(rig.said.try_recv().is_err());
        assert_eq!(
            rig.covers[0].what_is_hidden(&rig.aiming.lock()).as_deref(),
            Some("org.example.Bank is hidden from screenshots")
        );

        rig.hears(0, over(0.5, 0.5));

        assert_eq!(rig.covers[0].what_is_hidden(&rig.aiming.lock()), None);
    }

    #[test]
    fn a_mouse_wheel_turned_over_the_picture_changes_the_sample_by_one_step() {
        let mut rig = Rig::of(1);

        let aiming = Arc::clone(&rig.aiming);
        let mut window = Offscreen::of(
            rig.covers.remove(0),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        window.points(Pointed::Moved { x: 200.0, y: 300.0 });

        let mut turns = |down| {
            window.points(Pointed::Scrolled {
                across: 0.0,
                down,
                is_smooth: false,
            });

            for passed in 1..=60 {
                window.waits(Duration::from_millis(16 * passed));
            }

            aiming.lock().sample
        };

        assert_eq!(turns(-3.0), ColourSample::Three);
        assert_eq!(turns(-3.0), ColourSample::Five);
        assert_eq!(turns(3.0), ColourSample::Three);
    }

    #[test]
    fn a_notch_of_the_wheel_changes_the_sample_once_however_many_steps_it_glides_in() {
        let mut rig = Rig::of(1);

        let mut wheels = |by: f32| {
            let heeded = rig.covers[0].hears(
                Input::Wheeled((0.0, 0.0), by),
                widgets::Rect::default(),
                &Measure::like(1.0, 8.0, 17.0),
                &mut Desk::default(),
            );

            (heeded == Heeded::Anew, rig.aiming.lock().sample)
        };

        assert_eq!(wheels(-33.0), (false, ColourSample::One));
        assert_eq!(wheels(-33.0), (true, ColourSample::Three));
        assert_eq!(wheels(-33.0), (false, ColourSample::Three));
        assert_eq!(wheels(-99.0), (true, ColourSample::Five));
        assert_eq!(wheels(-99.0), (true, ColourSample::Five));
        assert_eq!(wheels(99.0), (true, ColourSample::Three));
        assert_eq!(wheels(20.0), (false, ColourSample::Three));
        assert_eq!(wheels(-20.0), (false, ColourSample::Three));
        assert_eq!(wheels(99.0), (true, ColourSample::One));
    }
}
