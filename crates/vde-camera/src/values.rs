use std::rc::Rc;

use vde_toolkit::{
    Area, BarButton, Drops, Element, Leads, Leaf, Menus, Pad, Room, Setting, Tone, Wide,
    widgets::{Entry, Icon, Size},
};
use vde_words::{common, numbers};

use crate::{
    app::{Camera, Message},
    choosing::{rates_of, sizes_of},
    dials::{ByItself, Control, Sort, turned_to},
    parts, words,
};

pub const MORE: &str = "the other values";
pub const TIMES: [u32; 4] = [0, 3, 5, 10];
pub const LINE: f32 = 54.0;
pub const ABOVE_THE_LINE: f32 = 11.0;
pub const ABOVE_A_VALUE: f32 = 5.0;
const BESIDE_THE_LINE: f32 = 6.0;
const CHIP: f32 = 40.0;
const INSIDE_A_CHIP: f32 = 10.0;
const A_SIGN: f32 = 42.0;
const CLOSER: f32 = -3.0;
const A_SMALL_LETTER: f32 = 6.2;
const A_LETTER: f32 = 7.2;
const CARET: f32 = 9.0;
const BEFORE_THE_CARET: f32 = 6.0;

#[derive(Clone)]
pub enum Opens {
    Menu(Vec<Entry<Message>>),
    Slider(Sort),
}

#[derive(Clone)]
pub struct Value {
    pub key: &'static str,
    pub name: &'static str,
    pub text: String,
    pub in_short: Option<String>,
    pub widest: usize,
    pub opens: Opens,
}

impl Value {
    fn of_a_choice(
        key: &'static str,
        name: &'static str,
        text: String,
        choices: Vec<(String, bool, Message)>,
    ) -> Self {
        let entries = choices
            .into_iter()
            .map(|(text, is_chosen, means)| one_of_them(text, is_chosen, means))
            .collect();

        Self {
            key,
            name,
            widest: text.chars().count(),
            text,
            in_short: None,
            opens: Opens::Menu(entries),
        }
    }

    fn of_a_control(control: &Control) -> Self {
        let sort = control.sort;
        let widest = match sort {
            Sort::Brightness | Sort::Focus => words::percent(numbers().whole(100)),
            Sort::Exposure => signed(-1.0),
            Sort::Warmth => words::neutral().to_owned(),
        };

        Self {
            key: sort.leaf(),
            name: name_of(sort),
            text: if control.is_by_itself() {
                words::auto().to_owned()
            } else {
                told(control)
            },
            in_short: None,
            widest: widest.chars().count(),
            opens: Opens::Slider(sort),
        }
    }

    fn wide(&self, app: &Camera, is_short: bool) -> f32 {
        let text = self.shown(is_short).chars().count().max(self.widest);
        let named = self.name.chars().count() as f32 * A_SMALL_LETTER * app.text_share;

        named.max(wide_of_a_value(text, app.text_share) + CARET + BEFORE_THE_CARET)
            + 2.0 * INSIDE_A_CHIP
    }

    fn shown(&self, is_short: bool) -> &str {
        self.in_short
            .as_ref()
            .filter(|_| is_short)
            .unwrap_or(&self.text)
    }

    fn chip(&self, app: &Camera, is_short: bool) -> Element<Message> {
        let text = self.shown(is_short).to_owned();
        let named = format!("{}: {text}", self.name);

        let inner = Element::stacked(vec![
            Element::Text(vde_toolkit::Text {
                text: self.name.to_owned(),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
            Element::blank(0.0, CLOSER),
            Element::apart(
                BEFORE_THE_CARET as u16,
                vec![Element::text(text), parts::sign(Icon::Down, CARET)],
            ),
            Element::blank(
                wide_of_a_value(self.widest, app.text_share) + BEFORE_THE_CARET + CARET,
                0.0,
            ),
        ]);

        match &self.opens {
            Opens::Menu(entries) => {
                let menu = menu_of(vec![entries.clone()]);

                chip_of(self.key, inner, menu).called(named)
            }

            Opens::Slider(sort) => {
                let menu = menu_of(vec![vec![entry(
                    Icon::Undo,
                    words::put_back(),
                    Message::PutsBackOne(*sort),
                )]]);

                chip_of(self.key, inner, menu)
                    .called(named)
                    .raises(sort.leaf())
            }
        }
    }

    fn rows(&self, app: &Camera) -> Vec<Element<Message>> {
        const BEYOND_THE_ROW: f32 = 9.0;

        match &self.opens {
            Opens::Menu(entries) => vec![Element::with_room(
                Room {
                    after: BEYOND_THE_ROW,
                    ..Room::default()
                },
                Element::setting(
                    self.name,
                    "",
                    Setting::Drops {
                        text: self.text.clone(),
                        drops: Drops::Word(menu_of(vec![entries.clone()])),
                    },
                    None,
                ),
            )],

            Opens::Slider(sort) => app
                .control(*sort)
                .map(|control| slid(app, &control))
                .unwrap_or_default(),
        }
    }
}

fn wide_of_a_value(letters: usize, text_share: f32) -> f32 {
    letters as f32 * A_LETTER * text_share
}

fn chip_of(key: &str, inner: Element<Message>, menu: Menus<Message>) -> Element<Message> {
    const ABOVE: f32 = 2.0;

    Area {
        wide: Wide::Snug,
        least: CHIP,
        around: (INSIDE_A_CHIP, ABOVE),
        menu: Some(menu),
        ..Area::of(format!("value: {key}"), inner)
    }
    .into()
}

pub fn menu_of(groups: Vec<Vec<Entry<Message>>>) -> Menus<Message> {
    Rc::new(move || groups.clone())
}

pub fn entry(icon: Icon, text: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

pub fn one_of_them(text: String, is_chosen: bool, means: Message) -> Entry<Message> {
    let icon = if is_chosen { Icon::Check } else { Icon::Blank };

    entry(icon, &text, means)
}

fn by_their_weight(key: &str) -> usize {
    const IN_ORDER: [&str; 7] = [
        "timer",
        "resolution",
        Sort::Exposure.leaf(),
        Sort::Warmth.leaf(),
        "frame rate",
        Sort::Brightness.leaf(),
        Sort::Focus.leaf(),
    ];

    IN_ORDER
        .iter()
        .position(|other| *other == key)
        .unwrap_or(IN_ORDER.len())
}

pub fn values_of(app: &Camera) -> Vec<Value> {
    let seconds = |seconds| {
        if seconds == 0 {
            common::off().to_owned()
        } else {
            words::seconds(seconds)
        }
    };
    let times = TIMES
        .into_iter()
        .map(|time| {
            (
                seconds(time),
                time == app.kept.timer,
                Message::TimesBy(time),
            )
        })
        .collect();

    let mut values = vec![Value::of_a_choice(
        "timer",
        words::timer(),
        seconds(app.kept.timer),
        times,
    )];

    values.extend(of_the_mode(app));
    values.extend(
        Sort::ALL
            .into_iter()
            .filter_map(|sort| app.control(sort))
            .map(|control| Value::of_a_control(&control)),
    );
    values
}

fn of_the_mode(app: &Camera) -> Vec<Value> {
    let Some((camera, (_, mode))) = app.lensed().zip(app.used()) else {
        return Vec::new();
    };
    let pixels = |width: i32, height: i32| words::pixels(height, width);

    let sizes = sizes_of(&camera.modes)
        .into_iter()
        .map(|size| {
            (
                pixels(size.width, size.height),
                size == mode.size,
                Message::Sized([size.width, size.height]),
            )
        })
        .collect();
    let rates = rates_of(&camera.modes, mode.size)
        .into_iter()
        .map(|rate| {
            (
                words::a_second(rate),
                rate == mode.rate.a_second(),
                Message::Paced(rate),
            )
        })
        .collect();

    vec![
        Value {
            in_short: Some(words::lines(mode.size.height)),
            ..Value::of_a_choice(
                "resolution",
                words::size(),
                pixels(mode.size.width, mode.size.height),
                sizes,
            )
        },
        Value::of_a_choice(
            "frame rate",
            words::frames(),
            words::a_second(mode.rate.a_second()),
            rates,
        ),
    ]
}

fn split(app: &Camera) -> (Vec<Value>, Vec<Value>) {
    const MOST_IN_A_NARROW_WINDOW: usize = 4;

    let all = values_of(app);
    let is_narrow = app.is_narrow();
    let end = if is_narrow { 0.0 } else { A_SIGN };
    let room = app.width - 2.0 * BESIDE_THE_LINE - end;

    let wide: f32 = all.iter().map(|value| value.wide(app, is_narrow)).sum();

    if !is_narrow && wide <= room {
        return (all, Vec::new());
    }

    let mut order: Vec<&Value> = all.iter().collect();

    order.sort_by_key(|value| by_their_weight(value.key));

    let most = if is_narrow {
        MOST_IN_A_NARROW_WINDOW
    } else {
        all.len()
    };
    let mut left = room - A_SIGN;

    let shown: Vec<&str> = order
        .into_iter()
        .take(most)
        .take_while(|value| {
            left -= value.wide(app, is_narrow);
            left >= 0.0
        })
        .map(|value| value.key)
        .collect();

    all.iter()
        .cloned()
        .partition(|value| shown.contains(&value.key))
}

pub fn line(app: &Camera) -> Element<Message> {
    let is_narrow = app.is_narrow();
    let (shown, others) = split(app);
    let mirror = Element::BarButton(BarButton {
        icon: Some(Icon::Exchange),
        swatch: None,
        text: String::new(),
        is_chosen: app.kept.is_mirrored,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means: Some(Message::Mirrors),
        menu: None,
    })
    .told(words::mirror());

    let more = (!others.is_empty() || is_narrow).then(|| {
        Element::bar_button(Icon::More, None)
            .told(words::more())
            .raises(MORE)
    });
    let ends = more
        .into_iter()
        .chain((!is_narrow).then_some(mirror))
        .map(|sign| Element::around(BESIDE_THE_LINE, 0.0, sign));

    let all = shown
        .iter()
        .map(|value| value.chip(app, is_narrow))
        .chain(ends)
        .flat_map(|element| [Element::Spread, element])
        .skip(1)
        .collect();

    Element::with_room(
        Room {
            before: BESIDE_THE_LINE,
            after: BESIDE_THE_LINE,
            above: ABOVE_A_VALUE,
            below: ABOVE_A_VALUE,
        },
        Element::apart(0, all),
    )
}

pub fn leaf(app: &Camera, name: &str) -> Option<Leaf<Message>> {
    const WIDE: f32 = 270.0;
    const WIDE_WITHOUT_SIGNS: f32 = 250.0;
    const WIDE_WITH_ALL: f32 = 300.0;
    const TALLEST: f32 = 460.0;
    const BESIDE: f32 = 4.0;
    const BETWEEN: f32 = 4.0;

    let (wide, rows) = if name == MORE {
        let (_, others) = split(app);
        let mirror = app
            .is_narrow()
            .then(|| Element::switch(words::mirror(), app.kept.is_mirrored, Message::Mirrors));

        let rows: Vec<Element<Message>> = others
            .iter()
            .flat_map(|value| value.rows(app))
            .chain(mirror)
            .flat_map(|row| [Element::gap(BETWEEN), row])
            .skip(1)
            .collect();

        (WIDE_WITH_ALL, rows)
    } else {
        let sort = Sort::of_the_leaf(name)?;
        let wide = match sort {
            Sort::Brightness | Sort::Exposure => WIDE,
            Sort::Warmth | Sort::Focus => WIDE_WITHOUT_SIGNS,
        };

        (wide, slid(app, &app.control(sort)?))
    };
    let view = Element::around(BESIDE, 0.0, Element::stacked(rows));

    (app.filmed.is_none()).then(|| Leaf {
        view,
        wide: (wide * grows_by(app.text_share)).min(app.width.max(wide)),
        tallest: TALLEST,
    })
}

fn grows_by(text_share: f32) -> f32 {
    const WITH_THE_TEXT: f32 = 0.6;

    1.0 + (text_share - 1.0).max(0.0) * WITH_THE_TEXT
}

fn slid(app: &Camera, control: &Control) -> Vec<Element<Message>> {
    const HEAD: f32 = 22.0;
    const TRACK: f32 = 26.0;
    const AROUND_THE_TRACK: Room = Room {
        before: 0.0,
        after: 0.0,
        above: 7.0,
        below: 1.0,
    };

    let name = name_of(control.sort);
    let end = control.by_itself.map_or_else(
        || vec![Element::toned(told(control), Tone::Faint)],
        |by_itself| {
            let ByItself { id, is_on, on, off } = by_itself;

            let turned = if is_on { off } else { on };

            vec![
                Element::toned(words::auto(), Tone::Faint),
                Element::switch("", is_on, Message::Turns(id, turned)).called(words::auto()),
            ]
        },
    );

    let head = [Element::text(name), Element::Spread]
        .into_iter()
        .chain(end)
        .collect();

    vec![
        Element::as_tall_as(HEAD, Element::apart(10, head)),
        Element::with_room(
            AROUND_THE_TRACK,
            Element::as_tall_as(TRACK, track_of(app, control, name)),
        ),
    ]
}

fn track_of(app: &Camera, control: &Control, name: &'static str) -> Element<Message> {
    const SIGNS: (f32, f32) = (14.0, 15.0);
    const BETWEEN: u16 = 12;
    const TRACK: f32 = 26.0;

    let (id, dial) = (control.id, control.dial.clone());

    let slid = move |share: f64| Message::Slides(id, turned_to(&dial, share.clamp(0.0, 1.0)));

    let track = if control.sort == Sort::Warmth {
        let (warmths, at) = (app.warmths.clone(), control.share() as f32);

        return Element::Pad(Pad {
            name: name.to_owned(),
            told: told(control),
            at: (at, 0.5),
            is_a_line: true,
            tall: TRACK,
            radius: TRACK / 2.0,
            draw: Rc::new(move |within, on| warmths.drawn(at, within, on)),
            said: Rc::new(move |stroke| Message::Strokes(id, stroke)),
        });
    } else if control.is_by_itself() {
        Element::MutedTrack(control.number, Rc::new(slid))
    } else {
        Element::Track(control.number, Rc::new(slid))
    };
    let track = track.called(name);

    match control.sort {
        Sort::Brightness | Sort::Exposure => Element::apart(
            BETWEEN,
            vec![
                parts::sign(Icon::Moon, SIGNS.0),
                track,
                parts::sign(Icon::Sun, SIGNS.1),
            ],
        ),

        Sort::Warmth | Sort::Focus => track,
    }
}

pub fn name_of(sort: Sort) -> &'static str {
    match sort {
        Sort::Brightness => common::brightness(),
        Sort::Exposure => words::exposure(),
        Sort::Warmth => words::warmth(),
        Sort::Focus => words::focus(),
    }
}

fn told(control: &Control) -> String {
    match control.sort {
        Sort::Brightness | Sort::Focus => {
            words::percent(numbers().whole((control.share() * 100.0).round() as u64))
        }

        Sort::Exposure => signed(control.away_from_the_usual()),
        Sort::Warmth => warmth_of(control.share()).to_owned(),
    }
}

fn warmth_of(share: f64) -> &'static str {
    const COLD_UNTIL: f64 = 0.4;
    const WARM_FROM: f64 = 0.6;

    if share < COLD_UNTIL {
        words::cool()
    } else if share > WARM_FROM {
        words::warm()
    } else {
        words::neutral()
    }
}

fn signed(share: f64) -> String {
    let percent = (share * 100.0).round();
    let told = words::percent(numbers().whole(percent.abs() as u64));

    if percent > 0.0 {
        format!("+{told}")
    } else if percent < 0.0 {
        format!("\u{2212}{told}")
    } else {
        told
    }
}

pub fn fact(name: &str, text: String) -> Element<Message> {
    Element::stacked(vec![
        Element::Text(vde_toolkit::Text {
            text: name.to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
        Element::blank(0.0, CLOSER),
        Element::text(text),
    ])
}

#[cfg(test)]
mod tests {
    use super::{signed, warmth_of};
    use crate::words;

    #[test]
    fn a_change_of_the_exposure_is_told_with_its_direction() {
        assert_eq!(signed(0.2), "+20\u{a0}%");
        assert_eq!(signed(-0.2), "\u{2212}20\u{a0}%");
        assert_eq!(signed(0.001), "0\u{a0}%");
    }

    #[test]
    fn the_white_balance_is_told_in_words() {
        assert_eq!(warmth_of(0.1), words::cool());
        assert_eq!(warmth_of(0.5), words::neutral());
        assert_eq!(warmth_of(0.74), words::warm());
    }
}
