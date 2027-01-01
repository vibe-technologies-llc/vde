use std::rc::Rc;

use vde_core::Picture;
use vde_status::{Card, Device, Listener, Mixer, Of, Player, Sound, Way};
use vde_toolkit::{
    Beside, Drawn, Element, End, Item, Lead, Menus, Plate, Quick, Row, RowEnd, Slider, Title, Tone,
    widgets::{Entry, Icon, Number},
};
use vde_words::common;

use crate::{
    shared::{blank, fixed, framed, heading, icon_of_a_device},
    words,
};

const FULL: f32 = 1.0;

struct Kind {
    name: fn() -> &'static str,
    of: fn(u32) -> Of,
    is_for_listening: bool,
}

impl Kind {
    const INPUT: Self = Self {
        name: words::microphone,
        of: Of::Input,
        is_for_listening: false,
    };
    const OUTPUT: Self = Self {
        name: words::play_on,
        of: Of::Output,
        is_for_listening: true,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Inputs,
    Through(Of),
}

#[derive(Clone, Debug)]
pub enum Asked {
    Choose(Of),
    Mute(Of),
    Put(Of, f32),
    Lead(Of, String),
    Set(u32, String),
}

impl Asked {
    pub fn of(self, mixer: &Mixer) {
        match self {
            Self::Choose(of) => mixer.choose(of),
            Self::Mute(of) => mixer.mute_or_not(of),
            Self::Put(of, share) => mixer.put(of, share),
            Self::Lead(of, way) => mixer.lead(of, way),
            Self::Set(card, way) => mixer.set_the_card(card, way),
        }
    }
}

pub struct Page<'a, M, P> {
    pub sound: Option<&'a Sound>,
    pub unfolded: Option<Fold>,
    pub unfold: fn(Option<Fold>) -> M,
    pub picture_of: P,
    pub back: M,
    pub settings: M,
}

impl<M, P> Page<'_, M, P>
where
    M: Clone + From<Asked> + 'static,
    P: Fn(&Player) -> Option<Picture>,
{
    pub fn view(self) -> Element<M> {
        const TALLEST: f32 = 540.0;

        let title = Title {
            name: common::sound().to_owned(),
            back: Some(self.back.clone()),
            turned: None,
            working: None,
        };
        let parts = match self.sound {
            Some(sound) => vec![Element::no_taller_than(
                TALLEST,
                "sound",
                Element::close(self.rows(sound)),
            )],
            None => vec![blank(Icon::Silent, words::no_sound_server(), "")],
        };

        let parts = std::iter::once(Quick::Title(title).into())
            .chain(parts)
            .collect();

        framed(parts, words::sound_settings(), self.settings)
    }

    fn rows(&self, sound: &Sound) -> Vec<Element<M>> {
        let mut rows = Vec::new();

        if let Some(chosen) = sound.output() {
            rows.push(Quick::Heading(words::play_on().to_owned(), Beside::Nothing).into());
            rows.extend(sound.outputs.iter().map(|device| {
                let about = if device.is_chosen && device.is_muted {
                    words::muted()
                } else {
                    ""
                };

                row_of_a_device(
                    icon_of_a_device(&device.name),
                    device,
                    about,
                    Of::Output(device.index),
                )
            }));

            let of = Of::Output(chosen.index);
            let icon = icon_of(chosen.share, chosen.is_muted);

            rows.push(level_of_a_device("output", chosen, of, icon));
            rows.extend(self.through(of, chosen));
        }

        if let Some(chosen) = sound.input() {
            rows.extend(self.microphone(sound, chosen));
        }

        if !sound.players.is_empty() {
            rows.push(Quick::Heading(words::programs().to_owned(), Beside::Nothing).into());
            rows.extend(sound.players.iter().map(|player| {
                let is_one_of_several = sound
                    .players
                    .iter()
                    .filter(|other| other.program == player.program)
                    .count()
                    > 1;

                level_of_a_program(player, (self.picture_of)(player), is_one_of_several)
            }));
        }

        rows
    }

    fn microphone(&self, sound: &Sound, chosen: &Device) -> Vec<Element<M>> {
        let of = Of::Input(chosen.index);
        let listening: Vec<&Listener> = sound
            .listeners
            .iter()
            .filter(|listener| listener.input == chosen.index)
            .collect();
        let used = listening
            .first()
            .map(|listener| words::in_use_by(&listener.program));
        let beside = used.map_or(Beside::Nothing, |used| Beside::Told(used, Tone::Warning));
        let icon = if chosen.is_muted {
            Icon::MicrophoneOff
        } else {
            Icon::Microphone
        };

        let mut rows = vec![
            Quick::Heading(words::microphone().to_owned(), beside).into(),
            level_of_a_device("input", chosen, of, icon),
        ];

        let (about, about_tone) = match (chosen.is_muted, listening.first()) {
            (true, Some(listener)) => (words::muted_cannot_hear(&listener.program), Tone::Warning),
            (true, None) => (words::muted().to_owned(), Tone::Warning),
            (false, _) => (String::new(), Tone::Faint),
        };
        let is_unfolded = self.unfolded == Some(Fold::Inputs);
        let has_others = sound.inputs.len() > 1;

        let end = match (has_others, is_unfolded) {
            (false, _) => RowEnd::Nothing,
            (true, false) => RowEnd::Icon(Icon::Down),
            (true, true) => RowEnd::Icon(Icon::Up),
        };
        let unfold = (self.unfold)((!is_unfolded).then_some(Fold::Inputs));

        rows.push(
            Quick::Row(Row {
                about,
                about_tone,
                end,
                means: has_others.then_some(unfold),
                ..Row::of(Icon::Microphone, &chosen.name)
            })
            .into(),
        );

        if is_unfolded && has_others {
            rows.extend(
                sound
                    .inputs
                    .iter()
                    .filter(|device| !device.is_chosen)
                    .map(|device| {
                        row_of_a_device(Icon::Microphone, device, "", Of::Input(device.index))
                    }),
            );
        }

        rows.extend(self.through(of, chosen));
        rows
    }

    fn through(&self, of: Of, chosen: &Device) -> Vec<Element<M>> {
        if chosen.ways.len() < 2 {
            return Vec::new();
        }

        let is_unfolded = self.unfolded == Some(Fold::Through(of));
        let taken = chosen.ways.iter().find(|way| way.is_taken);
        let unfold = (self.unfold)((!is_unfolded).then_some(Fold::Through(of)));
        let name = taken.map_or_else(String::new, |way| way.name.clone());

        let mut rows: Vec<Element<M>> = vec![
            Quick::Row(Row {
                end: RowEnd::Into {
                    told: name,
                    is_unfolded,
                },
                means: Some(unfold),
                ..Row::of(Icon::Sliders, words::through())
            })
            .into(),
        ];

        if is_unfolded {
            rows.extend(chosen.ways.iter().map(|way| {
                let end = if way.is_taken {
                    RowEnd::Icon(Icon::Check)
                } else {
                    RowEnd::Nothing
                };

                Quick::Row(Row {
                    lead: None,
                    end,
                    is_chosen: way.is_taken,
                    means: Some(M::from(Asked::Lead(of, way.id.clone()))),
                    ..Row::of(Icon::Sliders, &way.name)
                })
                .into()
            }));
        }

        rows
    }
}

pub fn number_of(share: f32) -> Number {
    Number {
        value: f64::from(share.clamp(0.0, FULL)),
        least: 0.0,
        most: f64::from(FULL),
        step: 0.01,
        unit: "%",
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: false,
    }
}

pub fn percent(share: f32) -> String {
    words::share(format!("{:.0}", share.clamp(0.0, FULL) * 100.0))
}

fn row_of_a_device<M: Clone + From<Asked> + 'static>(
    icon: Icon,
    device: &Device,
    about: &str,
    of: Of,
) -> Element<M> {
    let end = if device.is_chosen {
        RowEnd::Icon(Icon::Check)
    } else {
        RowEnd::Nothing
    };

    Quick::Row(Row {
        about: about.to_owned(),
        end,
        is_chosen: device.is_chosen,
        means: Some(M::from(Asked::Choose(of))),
        ..Row::of(icon, &device.name)
    })
    .into()
}

fn level_of_a_device<M: Clone + From<Asked> + 'static>(
    key: &str,
    device: &Device,
    of: Of,
    icon: Icon,
) -> Element<M> {
    let told = if device.is_muted {
        words::make_it_heard()
    } else {
        words::mute()
    };

    Quick::Slider(Slider {
        key: key.to_owned(),
        lead: Lead::Press {
            icon,
            means: Some(M::from(Asked::Mute(of))),
            told: told.to_owned(),
        },
        number: number_of(device.share),
        said: percent(device.share),
        is_muted: device.is_muted,
        slid: Rc::new(move |share| M::from(Asked::Put(of, share as f32))),
        end: None,
        keeps_room: false,
    })
    .into()
}

fn level_of_a_program<M: Clone + From<Asked> + 'static>(
    player: &Player,
    picture: Option<Picture>,
    is_one_of_several: bool,
) -> Element<M> {
    let of = Of::Player(player.index);
    let name = if is_one_of_several && !player.about.is_empty() {
        &player.about
    } else {
        &player.program
    };
    let said = if player.is_muted {
        words::player_off().to_owned()
    } else {
        percent(player.share)
    };

    Quick::Slider(Slider {
        key: format!("program {}", player.index),
        lead: Lead::Named {
            icon: Icon::Music,
            picture,
            name: name.clone(),
            is_long: false,
        },
        number: number_of(player.share),
        said,
        is_muted: player.is_muted,
        slid: Rc::new(move |share| M::from(Asked::Put(of, share as f32))),
        end: None,
        keeps_room: false,
    })
    .into()
}

pub fn view<M: Clone + From<Asked> + 'static>(
    sound: Option<&Sound>,
    picture_of: impl Fn(&Player) -> Option<Picture>,
) -> Element<M> {
    let Some(sound) = sound else {
        return Element::Hollow(
            Icon::Silent,
            words::no_sound_server().to_owned(),
            words::no_sound_server_about().to_owned(),
        );
    };
    let mut parts = devices(&sound.outputs, &Kind::OUTPUT);

    if !sound.players.is_empty() {
        parts.push(heading(words::programs()));
        parts.extend(sound.players.iter().map(|player| {
            let of_the_program = sound
                .players
                .iter()
                .filter(|other| other.program == player.program);

            of_a_player(player, picture_of(player), of_the_program.count() > 1)
        }));
    }

    parts.extend(devices(&sound.inputs, &Kind::INPUT));
    Element::column(parts)
}

pub fn cards<M: Clone + From<Asked> + 'static>(cards: &[Card]) -> Vec<Element<M>> {
    let several: Vec<Element<M>> = cards
        .iter()
        .filter_map(|card| {
            let index = card.index;

            ways(&card.name, &card.ways, move |way| Asked::Set(index, way))
        })
        .collect();

    if several.is_empty() {
        return Vec::new();
    }

    vec![
        Element::Parting,
        heading(words::cards()),
        Element::column(several),
    ]
}

pub fn icon_of(share: f32, is_muted: bool) -> Icon {
    if is_muted || share <= 0.0 {
        Icon::Silent
    } else if share < 0.5 {
        Icon::Quiet
    } else {
        Icon::Loud
    }
}

fn devices<M: Clone + From<Asked> + 'static>(devices: &[Device], kind: &Kind) -> Vec<Element<M>> {
    let Some(chosen) = devices.iter().find(|device| device.is_chosen) else {
        return Vec::new();
    };
    let of = (kind.of)(chosen.index);

    let slider = slider(
        of,
        chosen.share,
        chosen.is_muted,
        if kind.is_for_listening {
            icon_of(chosen.share, chosen.is_muted)
        } else {
            Icon::Microphone
        },
    );
    let ways = ways(words::through(), &chosen.ways, move |way| {
        Asked::Lead(of, way)
    });
    let plate = |device: &Device| {
        let icon = if kind.is_for_listening {
            icon_of_a_device(&device.name)
        } else {
            Icon::Microphone
        };

        Element::Plate(Plate {
            end: if device.is_chosen {
                End::Icon(Icon::Check)
            } else {
                End::Nothing
            },
            is_chosen: device.is_chosen,
            means: Some(M::from(Asked::Choose((kind.of)(device.index)))),
            ..Plate::of(icon, &device.name)
        })
    };
    let listed = Element::column(devices.iter().map(plate).collect());
    let name = heading((kind.name)());

    if kind.is_for_listening {
        [slider, Element::Parting, name, listed]
            .into_iter()
            .chain(ways)
            .collect()
    } else if devices.len() > 1 {
        [name, listed, slider].into_iter().chain(ways).collect()
    } else {
        [name, slider].into_iter().chain(ways).collect()
    }
}

fn ways<M: Clone + From<Asked> + 'static>(
    name: &str,
    ways: &[Way],
    asked: impl Fn(String) -> Asked + 'static,
) -> Option<Element<M>> {
    if ways.len() < 2 {
        return None;
    }

    let taken = ways.iter().find(|way| way.is_taken);
    let ways = ways.to_vec();
    let menu: Menus<M> = Rc::new(move || {
        let entry = |way: &Way| Entry {
            means: M::from(asked(way.id.clone())),
            icon: if way.is_taken {
                Icon::Check
            } else {
                Icon::Loud
            },
            text: way.name.clone(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        vec![ways.iter().map(entry).collect()]
    });

    Some(Element::Item(Item {
        icon: None,
        picture: None,
        text: name.to_owned(),
        tone: Tone::Plain,
        about: taken.map_or_else(String::new, |way| way.name.clone()),
        is_chosen: false,
        means: None,
        menu: Some(menu),
    }))
}

fn of_a_player<M: Clone + From<Asked> + 'static>(
    player: &Player,
    picture: Option<Picture>,
    is_one_of_several: bool,
) -> Element<M> {
    const SIDE: f32 = 20.0;
    const NAME: f32 = 104.0;

    let sign = picture.map_or_else(
        || {
            Element::Drawn(Drawn {
                wide: Some(SIDE),
                tall: SIDE,
                draw: Rc::new(|within, on| {
                    let (ink, ground) = (on.wear.faint, on.wear.ground);

                    on.icon_within(within, SIDE, Icon::Music, ink, ground);
                }),
            })
        },
        |picture| Element::Picture(picture, SIDE),
    );
    let name = if is_one_of_several && !player.about.is_empty() {
        &player.about
    } else {
        &player.program
    };

    Element::row(vec![
        sign,
        fixed(NAME, Element::text(name)),
        slider(
            Of::Player(player.index),
            player.share,
            player.is_muted,
            icon_of(player.share, player.is_muted),
        ),
    ])
}

fn slider<M: Clone + From<Asked> + 'static>(
    of: Of,
    share: f32,
    is_muted: bool,
    icon: Icon,
) -> Element<M> {
    let number = Number {
        value: f64::from(share.clamp(0.0, FULL)),
        least: 0.0,
        most: f64::from(FULL),
        step: 0.01,
        unit: "%",
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: false,
    };
    let mute = Element::icon(
        if is_muted { Icon::Silent } else { icon },
        Some(M::from(Asked::Mute(of))),
    );

    Element::row(vec![
        mute.told(if is_muted {
            words::make_it_heard()
        } else {
            words::mute()
        }),
        Element::Slider(
            number,
            Rc::new(move |share| M::from(Asked::Put(of, share as f32))),
        ),
    ])
}
