use std::{
    cell::Cell,
    env, io,
    os::unix::process::CommandExt,
    process::Command as Process,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Afloat, Alone, App, Area, Command, Desk, Drawn, Element, Place, Setting, Started, Stroke, Tone,
    Wide,
    config::{ColourFormat, Pictures, Settings},
    in_a_card::{self, CardRow},
    is_leftward_now, own_name,
    page_head::parting,
    widgets::{Icon, Ink, Measure, Rect},
};
use vde_words::common;

use crate::{
    colours::{self, Colour},
    contrast::{Contrast, Level},
    cover::{self, Aiming},
    error::Result,
    kept, lately,
    parts::{self, Word},
    words,
};

const PROGRAM: &str = "vde-color";
const BLACK: Colour = Colour::plain([0; 3]);
const WHITE: Colour = Colour::plain([255; 3]);
const FROM_THE_EDGE: f32 = 8.0;
const BETWEEN: f32 = 8.0;

type Holds = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Clone, Debug)]
pub enum Message {
    Copy(ColourFormat),
    Copied(Colour, ColourFormat, bool),
    Show(Colour),
    Compare(Colour),
    Unfold,
    Elsewhere(Stroke),
    Again,
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Copied {
    Yes(Colour, ColourFormat),
    Not,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lies {
    screen: Rect,
    bar: Rect,
    unit: f32,
}

pub struct Picked {
    colour: Colour,
    beside: Colour,
    lately: Vec<Colour>,
    format: ColourFormat,
    copied: Copied,
    screen: Option<String>,
    at: (f32, f32),
    is_unfolded: bool,
    text: f32,
    holds: Holds,
    picks_again: Arc<AtomicBool>,
    alone: Option<Alone>,
    lies: Rc<Cell<Lies>>,
}

pub fn puts_the_last_one_away() {
    const PATIENCE: Duration = Duration::from_secs(1);
    const UNTIL_IT_IS_GONE: Duration = Duration::from_millis(200);

    let begun = Instant::now();

    while let Ok(Started::Already) = Started::as_the_only(PROGRAM, "") {
        if begun.elapsed() > PATIENCE {
            return;
        }

        thread::sleep(UNTIL_IT_IS_GONE);
    }
}

pub fn take(
    picked: cover::Picked,
    screen: String,
    aiming: Aiming,
    pictures: &Pictures,
) -> Result<()> {
    let colour = picked.colour;
    let format = aiming.format.unwrap_or(pictures.colour_format);

    if (format, aiming.sample) != (pictures.colour_format, pictures.colour_sample) {
        let sample = aiming.sample;

        remember(move |pictures| {
            pictures.colour_format = format;
            pictures.colour_sample = sample;
        });
    }

    let holds: Holds = Arc::new(|text| {
        kept::words_held(text).unwrap_or_else(|error| {
            eprintln!("vde-shot: the color is not copied: {error}");
            false
        })
    });
    let copied = if holds(&colours::written(colour, format)) {
        Copied::Yes(colour, format)
    } else {
        Copied::Not
    };
    let place = lately::place();
    let before = place.as_deref().map(lately::picked).unwrap_or_default();
    let lately = lately::with(colour, &before);

    if let Some(Err(error)) = place.as_deref().map(|place| lately::keep(place, &lately)) {
        eprintln!("vde-shot: the last colors are not kept: {error}");
    }

    let alone = match Started::as_the_only(PROGRAM, "") {
        Ok(Started::Alone(alone)) => Some(alone),
        Ok(Started::Already) | Err(_) => None,
    };
    let picks_again = Arc::new(AtomicBool::new(false));

    vde_toolkit::run(Picked {
        copied,
        screen: Some(screen),
        at: picked.at,
        holds,
        picks_again: Arc::clone(&picks_again),
        alone,
        ..Picked::of(colour, format, lately).in_text_of(&Settings::load().unwrap_or_default())
    })?;

    if picks_again.load(Ordering::Relaxed)
        && let Err(error) = picks_another()
    {
        eprintln!("vde-shot: no other color can be picked: {error}");
    }

    Ok(())
}

fn picks_another() -> io::Result<()> {
    const UNTIL_THE_BAR_IS_GONE: Duration = Duration::from_millis(200);

    thread::sleep(UNTIL_THE_BAR_IS_GONE);

    Err(Process::new(env::current_exe()?)
        .args(["colour", crate::STAYS])
        .exec())
}

fn remember(change: impl Fn(&mut Pictures) + Send + 'static) {
    if let Err(error) = Settings::change(move |settings| change(&mut settings.pictures)) {
        eprintln!("vde-shot: how colors are written is not remembered: {error}");
    }
}

impl Lies {
    fn room_for_the_card(&self, width: f32) -> f32 {
        const LEAST: f32 = 160.0;

        let unit = self.unit.max(f32::MIN_POSITIVE);
        let (screen, bar) = (self.screen, self.bar);

        let room = if self.beside_the_bar(width * unit).is_some() {
            screen.height / unit - 2.0 * FROM_THE_EDGE
        } else {
            (bar.y - screen.y).max(screen.bottom() - bar.bottom()) / unit - BETWEEN - FROM_THE_EDGE
        };

        room.max(LEAST)
    }

    fn beside_the_bar(&self, width: f32) -> Option<f32> {
        let (gap, edge) = (BETWEEN * self.unit, FROM_THE_EDGE * self.unit);
        let (after, before) = (self.bar.right() + gap, self.bar.x - gap - width);

        if after + width + edge <= self.screen.right() {
            Some(after)
        } else {
            (before >= self.screen.x + edge).then_some(before)
        }
    }

    fn beside_what_was_picked(
        &self,
        (across, down): (f32, f32),
        (width, height): (f32, f32),
    ) -> (f32, f32) {
        const ASIDE: f32 = 12.0;

        let (aside, edge) = (ASIDE * self.unit, FROM_THE_EDGE * self.unit);
        let screen = self.screen;
        let (x, y) = (
            screen.x + across * screen.width,
            screen.y + down * screen.height,
        );

        let below = y + aside;
        let is_room_below = below + height + edge <= screen.bottom();

        let top = if is_room_below {
            below
        } else {
            y - aside - height
        };
        let within = |at: f32, start: f32, length: f32, size: f32| {
            at.min(start + length - edge - size)
                .max(start + edge)
                .round()
        };

        (
            within(x + aside, screen.x, screen.width, width),
            within(top, screen.y, screen.height, height),
        )
    }

    fn at_the_bar(&self, (width, height): (f32, f32)) -> (f32, f32) {
        let (gap, edge) = (BETWEEN * self.unit, FROM_THE_EDGE * self.unit);
        let (screen, bar) = (self.screen, self.bar);

        let (below, above) = (bar.bottom() + gap, bar.y - gap - height);
        let lowest = screen.bottom() - edge - height;
        let along_the_bar = bar
            .x
            .min(screen.right() - edge - width)
            .max(screen.x + edge);

        let (left, top) = if below <= lowest {
            (along_the_bar, below)
        } else if above >= screen.y + edge {
            (along_the_bar, above)
        } else if let Some(beside) = self.beside_the_bar(width) {
            (beside, bar.y.min(lowest).max(screen.y + edge))
        } else {
            (along_the_bar, above.max(screen.y + edge))
        };

        (left.round(), top.round())
    }
}

impl Picked {
    pub fn of(colour: Colour, format: ColourFormat, lately: Vec<Colour>) -> Self {
        Self {
            colour,
            beside: farther_from(colour),
            lately,
            format,
            copied: Copied::Yes(colour, format),
            screen: None,
            at: (0.5, 0.5),
            is_unfolded: false,
            text: 1.0,
            holds: Arc::new(|_| true),
            picks_again: Arc::default(),
            alone: None,
            lies: Rc::default(),
        }
    }

    #[must_use]
    pub fn in_text_of(self, settings: &Settings) -> Self {
        let share = settings.text_of(&own_name()).share() as f32;

        Self {
            text: share.max(1.0),
            ..self
        }
    }

    #[cfg(test)]
    pub fn at(self, at: (f32, f32)) -> Self {
        Self { at, ..self }
    }

    fn copies(&mut self, format: ColourFormat, desk: &Desk<Message>) {
        let (holds, post, colour) = (Arc::clone(&self.holds), desk.post(), self.colour);
        let is_another_format = self.format != format;

        self.format = format;
        thread::spawn(move || {
            let is_held = holds(&colours::written(colour, format));

            post.send(Message::Copied(colour, format, is_held));

            if is_another_format {
                remember(move |pictures| pictures.colour_format = format);
            }
        });
    }

    fn bar(&self) -> Element<Message> {
        const LEAST: f32 = 28.0;
        const BESIDE: f32 = 8.0;
        const SIGN: f32 = 14.0;

        let (sign, tone, told) = match self.copied {
            Copied::Yes(..) => (Icon::Check, Tone::Success, words::copied_to_the_clipboard()),
            Copied::Not => (Icon::Close, Tone::Danger, words::color_not_copied()),
        };
        let (shown, format) = match self.copied {
            Copied::Yes(colour, format) => (colour, format),
            Copied::Not => (self.colour, self.format),
        };
        let past_srgb = shown.is_past_srgb().then(|| {
            Element::around(
                BESIDE,
                0.0,
                Element::toned(words::outside_srgb(), Tone::Warning),
            )
        });
        let unfold = if self.is_unfolded {
            (Icon::Up, words::fewer_details())
        } else {
            (Icon::Down, words::more_details())
        };

        let written = colours::written(shown, format);

        let button = Element::from(Area {
            wide: Wide::Snug,
            around: (BESIDE, 0.0),
            least: LEAST,
            means: Some(Message::Copy(format)),
            told: Some(format!("{}\tCtrl+C", common::copy())),
            ..Area::of(
                "copy",
                Element::apart(8, vec![sample_of(shown), Element::text(written.clone())]),
            )
        })
        .called(format!("{} {written}", common::copy()));
        let copied = Element::around(
            BESIDE,
            0.0,
            Element::apart(
                6,
                vec![parts::sign(sign, SIGN, tone), Element::toned(told, tone)],
            ),
        );

        parts::bar(
            [button, copied]
                .into_iter()
                .chain(past_srgb)
                .chain([
                    parting(),
                    Word::sign(
                        Icon::Crosshair,
                        SIGN + 2.0,
                        format!("{}\tCtrl+N", words::pick_another()),
                        Some(Message::Again),
                    )
                    .element(),
                    Word::sign(unfold.0, SIGN, unfold.1, Some(Message::Unfold)).element(),
                ])
                .collect(),
        )
    }

    fn formats(&self) -> Vec<Element<Message>> {
        ColourFormat::ALL
            .into_iter()
            .map(|format| {
                let (name, text) = (
                    colours::name_of(format),
                    colours::written(self.colour, format),
                );
                let is_copied = self.copied == Copied::Yes(self.colour, format);
                let (sign, tone) = if is_copied {
                    (Icon::Check, Tone::Accent)
                } else {
                    (Icon::Copy, Tone::Faint)
                };

                CardRow {
                    means: Some(Message::Copy(format)),
                    named: Some(format!("{} {text}", common::copy())),
                    ..CardRow::of(
                        name,
                        vec![
                            named_in_a_column(name, self.text),
                            Element::text(text),
                            Element::Spread,
                            in_a_card::small_sign(sign, tone),
                        ],
                    )
                }
                .view()
            })
            .collect()
    }

    fn colours_to_compare_with(&self) -> Vec<Colour> {
        const MOST: usize = 5;

        let lately = self
            .lately
            .iter()
            .copied()
            .filter(|colour| ![self.colour, WHITE, BLACK].contains(colour));

        [WHITE, BLACK]
            .into_iter()
            .chain(lately)
            .take(MOST)
            .collect()
    }

    fn contrast(&self) -> Vec<Element<Message>> {
        const BELOW_THE_TEXTS: f32 = 4.0;

        let contrast = Contrast::between(self.colour.near, self.beside.near);
        let others = self.colours_to_compare_with();

        let dots = dots_of(&others, self.beside, Message::Compare);
        let held_to = [
            (words::normal_text(), contrast.of_text()),
            (words::large_text(), contrast.of_large_text()),
            (words::shapes(), contrast.of_shapes()),
        ]
        .map(|(name, level)| {
            let (sign, tone, word) = match level {
                Level::Fails => (Icon::Close, Tone::Danger, words::fails().to_owned()),
                Level::Aa => (Icon::Check, Tone::Success, words::passes("AA")),
                Level::Aaa => (Icon::Check, Tone::Success, words::passes("AAA")),
            };

            CardRow::of(
                name,
                vec![
                    in_a_card::words(name, ""),
                    in_a_card::small_sign(sign, tone),
                    Element::toned(word, tone),
                ],
            )
            .view()
        });
        let compared = in_a_card::setting(Element::setting(words::contrast_with(), "", dots, None));

        [
            Element::around(12.0, 0.0, two_texts(self.colour, self.beside)),
            Element::gap(BELOW_THE_TEXTS),
            compared,
        ]
        .into_iter()
        .chain(held_to)
        .collect()
    }

    fn card(&self) -> Element<Message> {
        const WIDE: f32 = 392.0;
        const AROUND: f32 = 6.0;
        const ABOVE_THE_LAST_ONES: f32 = 4.0;
        const ABOVE_A_HEADING: f32 = 8.0;
        const BELOW_A_HEADING: f32 = 6.0;
        const AS_A_ROW: f32 = 12.0;

        let contrast = Contrast::between(self.colour.near, self.beside.near);
        let heading = Element::row(vec![
            Element::heading(words::contrast()),
            Element::Spread,
            Element::text(contrast.written()),
        ]);
        let as_a_row = |inner| Element::around(AS_A_ROW, 0.0, inner);

        let past_srgb = self.colour.is_past_srgb().then(|| {
            as_a_row(Element::around(
                0.0,
                BELOW_A_HEADING,
                Element::prose(words::outside_srgb_about(), Tone::Faint),
            ))
        });
        let recent = (self.lately.len() > 1).then(|| {
            in_a_card::setting(Element::setting(
                words::recent_colors(),
                "",
                dots_of(&self.lately, self.colour, Message::Show),
                None,
            ))
        });
        let parts = self
            .formats()
            .into_iter()
            .chain(past_srgb)
            .chain(
                recent
                    .into_iter()
                    .flat_map(|recent| [Element::gap(ABOVE_THE_LAST_ONES), recent]),
            )
            .chain([
                Element::gap(ABOVE_A_HEADING),
                Element::Edge,
                Element::gap(ABOVE_A_HEADING),
                as_a_row(heading),
                Element::gap(BELOW_A_HEADING),
            ])
            .chain(self.contrast())
            .collect();

        Element::Floating(
            WIDE * self.text,
            Box::new(Element::no_taller_than(
                self.lies.get().room_for_the_card(WIDE * self.text) - 2.0 * AROUND,
                "about the color",
                Element::around(AROUND, AROUND, Element::stacked(parts)),
            )),
        )
    }
}

impl App for Picked {
    type Message = Message;

    fn title(&self) -> String {
        words::color_picker().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn lets_presses_through(&self) -> bool {
        true
    }

    fn screen(&self) -> Option<String> {
        self.screen.clone()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if let Some(alone) = self.alone.take() {
            let post = desk.post();

            alone.hears(move |_| post.send(Message::Leave));
        }
    }

    fn view(&self) -> Element<Message> {
        let (of_the_bar, of_the_card) = (Rc::clone(&self.lies), Rc::clone(&self.lies));
        let (across, down) = self.at;
        let across = if is_leftward_now() {
            1.0 - across
        } else {
            across
        };

        let bar = Afloat {
            place: Rc::new(move |screen, size, measure: &Measure| {
                let lies = Lies {
                    screen,
                    unit: measure.of(1.0),
                    ..Lies::default()
                };
                let (left, top) = lies.beside_what_was_picked((across, down), size);

                of_the_bar.set(Lies {
                    bar: Rect::new(left, top, size.0, size.1),
                    ..lies
                });
                (left, top)
            }),
            inner: self.bar(),
        };
        let card = self.is_unfolded.then(|| Afloat {
            place: Rc::new(move |_, size, _: &Measure| of_the_card.get().at_the_bar(size)),
            inner: self.card(),
        });

        Element::Drawn(Drawn {
            wide: None,
            tall: 0.0,
            draw: Rc::new(|_, _| {}),
        })
        .stroked(Message::Elsewhere)
        .under([bar].into_iter().chain(card).collect())
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Copy(format) => self.copies(format, desk),

            Message::Copied(colour, format, is_held) => {
                self.copied = if is_held {
                    Copied::Yes(colour, format)
                } else {
                    Copied::Not
                };
            }

            Message::Show(colour) => {
                self.colour = colour;

                if self.beside == colour {
                    self.beside = farther_from(colour);
                }

                self.copies(self.format, desk);
            }

            Message::Compare(beside) => self.beside = beside,
            Message::Unfold => self.is_unfolded = !self.is_unfolded,

            Message::Again => {
                self.picks_again.store(true, Ordering::Relaxed);
                desk.close();
            }

            Message::Elsewhere(Stroke::Begins { .. }) | Message::Leave => desk.close(),
            Message::Elsewhere(_) => {}
        }
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, common::close(), Message::Leave)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
            Command::new(Icon::Copy, common::copy(), Message::Copy(self.format))
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('c'))),
            Command::new(Icon::Crosshair, words::pick_another(), Message::Again)
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('n'))),
        ]
    }
}

fn farther_from(colour: Colour) -> Colour {
    let to = |other: Colour| Contrast::between(colour.near, other.near);

    if to(WHITE) >= to(BLACK) { WHITE } else { BLACK }
}

fn dots_of(all: &[Colour], chosen: Colour, means: impl Fn(Colour) -> Message) -> Setting<Message> {
    Setting::Colours {
        options: all
            .iter()
            .map(|colour| (colour.shown(), means(*colour)))
            .collect(),
        chosen: all.iter().position(|colour| *colour == chosen),
        more: Vec::new(),
    }
}

fn sample_of(colour: Colour) -> Element<Message> {
    const SIDE: f32 = 18.0;
    const ROUND: f32 = 5.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |rect, on| {
            let (round, thin, line) = (on.of(ROUND), on.thin(), on.wear.line);

            on.fill(rect, colour.shown(), round);
            on.border(rect, line, round, thin);
        }),
    })
}

fn named_in_a_column(name: &'static str, text: f32) -> Element<Message> {
    const WIDE: f32 = 52.0;
    const TALL: f32 = 18.0;

    let drawn = Element::Drawn(Drawn {
        wide: Some(WIDE * text),
        tall: TALL * text,
        draw: Rc::new(move |rect, on| {
            on.left(rect, name, Ink::of(on.wear.faint, on.wear.raised).small());
        }),
    });

    Area {
        wide: Wide::Fixed(WIDE * text),
        told: Some(name.to_owned()),
        ..Area::of(format!("format-{name}"), drawn)
    }
    .into()
}

fn two_texts(colour: Colour, beside: Colour) -> Element<Message> {
    const TALL: f32 = 40.0;
    const ROUND: f32 = 7.0;

    let (one, other) = (colour.shown(), beside.shown());

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let (round, thin, line) = (on.of(ROUND), on.thin(), on.wear.line);
            let gap = on.of(4.0);
            let wide = ((rect.width - gap) / 2.0).floor();
            let halves = [
                (
                    Rect {
                        width: wide,
                        ..rect
                    },
                    one,
                    other,
                ),
                (
                    Rect {
                        x: rect.right() - wide,
                        width: wide,
                        ..rect
                    },
                    other,
                    one,
                ),
            ];

            for (half, ink, ground) in halves {
                on.fill(half, ground, round);
                on.border(half, line, round, thin);
                on.middle(half, words::sample_text(), Ink::of(ink, ground));
            }
        }),
    });

    Area {
        told: Some(words::sample_text().to_owned()),
        ..Area::of("contrast-sample", drawn)
    }
    .into()
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, thread, time::Duration};

    use parking_lot::Mutex;
    use vde_toolkit::{
        App, Desk, Offscreen, Stroke, Wish,
        config::{ColourFormat, Settings},
        widgets::{Measure, Rect},
    };

    use super::{BLACK, Copied, Lies, Message, Picked, WHITE};
    use crate::colours::Colour;

    const LILAC: Colour = Colour::plain([0xc4, 0xa7, 0xe7]);
    const PLUM: Colour = Colour::plain([0x4a, 0x1f, 0x5e]);

    fn closes(picked: &mut Picked, message: Message) -> bool {
        let mut desk = Desk::default();

        picked.update(message, &mut desk);
        desk.wishes().iter().any(|wish| matches!(wish, Wish::Close))
    }

    #[test]
    fn a_click_elsewhere_puts_the_bar_away_and_moving_over_it_does_not() {
        let mut picked = Picked::of(LILAC, ColourFormat::Hex, vec![LILAC]);
        let (across, down) = (0.1, 0.1);

        assert!(!closes(
            &mut picked,
            Message::Elsewhere(Stroke::Over { across, down })
        ));
        assert!(closes(
            &mut picked,
            Message::Elsewhere(Stroke::Begins { across, down })
        ));
        assert!(closes(&mut picked, Message::Again));
    }

    #[test]
    fn a_colour_of_before_is_shown_and_copied_in_the_format_chosen_last() {
        let held = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&held);
        let picked = Picked {
            holds: Arc::new(move |text| {
                heard.lock().push(text.to_owned());
                true
            }),
            ..Picked::of(LILAC, ColourFormat::Rgb, vec![LILAC, PLUM])
        };
        let mut window = Offscreen::of(picked, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

        window.says(Message::Show(PLUM));

        for _ in 0..400 {
            window.hears_what_is_posted();

            if window.app().copied == Copied::Yes(PLUM, ColourFormat::Rgb) {
                break;
            }

            thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(window.app().copied, Copied::Yes(PLUM, ColourFormat::Rgb));
        assert_eq!(*held.lock(), ["74, 31, 94"]);
    }

    #[test]
    fn what_could_not_be_copied_is_not_called_copied() {
        let mut picked = Picked::of(LILAC, ColourFormat::Hex, vec![LILAC]);

        picked.update(
            Message::Copied(LILAC, ColourFormat::Css, false),
            &mut Desk::default(),
        );

        assert_eq!(picked.copied, Copied::Not);
    }

    #[test]
    fn a_colour_is_never_compared_with_itself_unasked() {
        let mut picked = Picked::of(LILAC, ColourFormat::Hex, vec![LILAC, PLUM]);
        let mut desk = Desk::default();

        assert_eq!(picked.beside, BLACK);

        picked.update(Message::Compare(PLUM), &mut desk);
        picked.update(Message::Show(PLUM), &mut desk);

        assert_eq!(picked.beside, WHITE);
        assert!(!picked.colours_to_compare_with().contains(&PLUM));
    }

    #[test]
    fn the_bar_lies_where_it_was_picked_and_never_off_the_screen() {
        let size = (300.0, 44.0);
        let lies = Lies {
            screen: Rect::new(0.0, 0.0, 1600.0, 900.0),
            bar: Rect::default(),
            unit: 1.0,
        };

        let at = |across, down| lies.beside_what_was_picked((across, down), size);

        assert_eq!(at(0.5, 0.5), (812.0, 462.0));
        assert_eq!(at(1.0, 0.5), (1292.0, 462.0));
        assert_eq!(at(0.5, 1.0), (812.0, 844.0), "above it at the foot");
        assert_eq!(at(0.0, 0.0), (12.0, 12.0));
    }

    #[test]
    fn what_unfolds_lies_below_the_bar_or_above_it_or_beside_it_where_there_is_room() {
        let size = (340.0, 480.0);
        let lies = |left: f32, top: f32, tall: f32| Lies {
            screen: Rect::new(0.0, 0.0, 1600.0, tall),
            bar: Rect::new(left, top, 192.0, 44.0),
            unit: 1.0,
        };

        assert_eq!(lies(1400.0, 100.0, 900.0).at_the_bar(size), (1252.0, 152.0));
        assert_eq!(lies(1400.0, 700.0, 900.0).at_the_bar(size), (1252.0, 212.0));
        assert_eq!(lies(400.0, 300.0, 700.0).at_the_bar(size), (600.0, 212.0));
        assert_eq!(lies(1400.0, 300.0, 700.0).at_the_bar(size), (1052.0, 212.0));
        assert_eq!(lies(1400.0, 300.0, 700.0).room_for_the_card(340.0), 684.0);
    }

    #[test]
    fn what_unfolds_is_as_tall_as_the_larger_room_where_there_is_none_beside_the_bar() {
        let lies = Lies {
            screen: Rect::new(0.0, 0.0, 480.0, 800.0),
            bar: Rect::new(100.0, 300.0, 300.0, 44.0),
            unit: 1.0,
        };

        assert_eq!(lies.beside_the_bar(340.0), None);
        assert_eq!(lies.room_for_the_card(340.0), 440.0);
        assert_eq!(lies.at_the_bar((340.0, 440.0)), (100.0, 352.0));
    }
}
