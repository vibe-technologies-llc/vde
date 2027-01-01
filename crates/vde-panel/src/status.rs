use parking_lot::Mutex;
use vde_connections::{network, sound};
use vde_status::{Battery, Device, Link, Mixer, Network, Power, PowerProfiles, Profiles, Sound};
use vde_toolkit::{Post, Sign, Told, Tone, config::OwnSign, widgets::Icon};
use vde_words::common;

use crate::{
    Message,
    hearing::{self, Hearing},
    words,
};

const A_NOTCH: f32 = 0.05;

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Sound(Option<Sound>),
    Network(Option<Network>),
    Battery(Option<Battery>),
    Profiles(Option<PowerProfiles>),
}

#[derive(Debug, Default)]
pub struct Status {
    sound: Option<Sound>,
    network: Option<Network>,
    battery: Option<Battery>,
    power_profiles: Option<PowerProfiles>,
    mixer: Option<Mixer>,
    profiles: Option<Profiles>,
}

impl Status {
    pub fn watch(&mut self, post: &Post<Message>) {
        let (of_sound, of_network, of_battery, of_profiles) =
            (post.clone(), post.clone(), post.clone(), post.clone());

        let hearing = Mutex::<Hearing>::default();

        self.mixer = Some(Mixer::watched(move |sound| {
            let changed = hearing.lock().changes(sound.as_ref());
            let is_heard = of_sound.send(Message::Heard(News::Sound(sound)));

            hearing::remember(&changed);
            is_heard
        }));
        self.profiles = Some(Profiles::watched(move |profiles| {
            of_profiles.send(Message::Heard(News::Profiles(profiles)))
        }));
        Network::watched(move |network| of_network.send(Message::Heard(News::Network(network))));
        Battery::watched(move |battery| of_battery.send(Message::Heard(News::Battery(battery))));
    }

    pub fn hear(&mut self, news: News) {
        match news {
            News::Sound(sound) => self.sound = sound,
            News::Network(network) => self.network = network,
            News::Battery(battery) => self.battery = battery,
            News::Profiles(profiles) => self.power_profiles = profiles,
        }
    }

    pub const fn battery(&self) -> Option<Battery> {
        self.battery
    }

    pub const fn power_profiles(&self) -> Option<&PowerProfiles> {
        self.power_profiles.as_ref()
    }

    pub fn choose_profile(&self, profile: String) {
        if let Some(profiles) = &self.profiles {
            profiles.choose(profile);
        }
    }

    pub const fn network(&self) -> Option<&Network> {
        self.network.as_ref()
    }

    pub const fn sound(&self) -> Option<&Sound> {
        self.sound.as_ref()
    }

    pub const fn mixer(&self) -> Option<&Mixer> {
        self.mixer.as_ref()
    }

    pub fn turn_the_sound(&self, down: i32) {
        if let Some(mixer) = &self.mixer {
            mixer.raise(-down as f32 * A_NOTCH);
        }
    }

    pub fn signs(
        &self,
        bluetooth: Option<(Sign<Message>, String)>,
        lit_screen: Option<(Sign<Message>, String)>,
        is_shown: impl Fn(OwnSign, bool) -> bool,
        carried: impl Fn(OwnSign, Told<Message>) -> Told<Message>,
    ) -> Vec<Told<Message>> {
        let network = self
            .network
            .as_ref()
            .map(|network| (sign_of_the_network(network), told_of_the_network(network)));
        let sound = self
            .sound
            .as_ref()
            .and_then(Sound::output)
            .map(|output| (sign_of_the_sound(output), told_of_the_sound(output)));

        let mut signs: Vec<Told<Message>> = [
            (OwnSign::Microphone, self.sign_of_the_listener()),
            (OwnSign::LitScreen, lit_screen),
            (OwnSign::Bluetooth, bluetooth),
            (OwnSign::Network, network),
            (OwnSign::Sound, sound),
            (OwnSign::Power, self.power_sign()),
        ]
        .into_iter()
        .filter_map(|(own, sign)| Some((own, sign?)))
        .filter(|(own, (sign, _))| {
            is_shown(*own, matches!(sign.tone, Tone::Warning | Tone::Danger))
        })
        .map(|(own, (sign, told))| carried(own, Told::Sign(sign, told)))
        .collect();

        if signs.is_empty() {
            signs.push(Told::Sign(
                Sign::of(Icon::Sliders),
                words::quick_settings().to_owned(),
            ));
        }

        signs
    }

    pub fn sign_of_the_listener(&self) -> Option<(Sign<Message>, String)> {
        let sound = self.sound.as_ref()?;
        let listener = sound.listeners.first()?;

        let is_muted = sound
            .inputs
            .iter()
            .any(|input| input.index == listener.input && input.is_muted);
        let (icon, tone, told) = if is_muted {
            (
                Icon::MicrophoneOff,
                Tone::Faint,
                words::cannot_hear_you(&listener.program),
            )
        } else {
            (
                Icon::Microphone,
                Tone::Warning,
                words::using_microphone(&listener.program),
            )
        };

        Some((
            Sign {
                tone,
                ..Sign::of(icon)
            },
            told,
        ))
    }

    pub fn has_a_sign_of_power(&self) -> bool {
        self.power_sign().is_some()
    }

    fn power_sign(&self) -> Option<(Sign<Message>, String)> {
        if let Some(battery) = self.battery {
            return Some((sign_of_the_battery(battery), told_of_the_battery(battery)));
        }

        let profiles = self
            .power_profiles
            .as_ref()
            .filter(|profiles| !profiles.offered.is_empty())?;

        Some((
            Sign::of(Icon::Power),
            words::power_profile_is(PowerProfiles::label_of(&profiles.active)),
        ))
    }
}

fn told_of_the_network(network: &Network) -> String {
    let is_named = !network.name.is_empty();

    match network.link {
        Link::Cut => words::no_network().to_owned(),
        Link::Joining if is_named => words::joining(&network.name),
        Link::Joining => words::joining_a_network().to_owned(),

        Link::Wired | Link::Wireless { .. } => {
            let name = if is_named {
                &network.name
            } else {
                common::network()
            };

            if network.reaches_the_internet {
                name.to_owned()
            } else {
                words::without_internet(name)
            }
        }
    }
}

fn told_of_the_sound(sound: &Device) -> String {
    let share = percent(sound.share);

    if sound.is_muted {
        words::sound_muted(&sound.name, share)
    } else {
        format!("{} {share}", sound.name)
    }
}

fn told_of_the_battery(battery: Battery) -> String {
    const MINUTE: u64 = 60;

    let share = percent(battery.share);
    let lasts = battery.lasts.map(|lasts| {
        let minutes = lasts.as_secs() / MINUTE;

        format!("{}:{:02}", minutes / MINUTE, minutes % MINUTE)
    });

    match (battery.power, lasts) {
        (Power::Drains, Some(lasts)) => words::battery_left(share, lasts),
        (Power::Fills, Some(lasts)) => words::battery_full_in(share, lasts),
        (Power::Fills, None) => words::battery_charging(share),
        _ => words::battery(share),
    }
}

fn sign_of_the_sound(sound: &Device) -> Sign<Message> {
    Sign {
        tone: if sound.is_muted {
            Tone::Faint
        } else {
            Tone::Plain
        },
        wheeled: Some(std::rc::Rc::new(Message::Turned)),
        ..Sign::of(sound::icon_of(sound.share, sound.is_muted))
    }
}

fn sign_of_the_network(network: &Network) -> Sign<Message> {
    let icon = match network.link {
        Link::Cut | Link::Joining => Icon::Cut,
        Link::Wired => Icon::Cable,
        Link::Wireless { strength } => network::icon_of(strength),
    };

    let tone = match network.link {
        Link::Cut | Link::Joining => Tone::Faint,
        Link::Wired | Link::Wireless { .. } if !network.reaches_the_internet => Tone::Warning,
        Link::Wired | Link::Wireless { .. } => Tone::Plain,
    };

    Sign {
        tone,
        ..Sign::of(icon)
    }
}

fn sign_of_the_battery(battery: Battery) -> Sign<Message> {
    const LOW: f32 = 0.2;
    const ALL_BUT_EMPTY: f32 = 0.1;

    let icon = match battery.share {
        _ if battery.power == Power::Fills => Icon::Charging,
        ..=ALL_BUT_EMPTY => Icon::Empty,
        ..0.4 => Icon::Low,
        ..0.8 => Icon::Half,
        _ => Icon::Full,
    };

    let tone = match battery.share {
        _ if battery.power != Power::Drains => Tone::Plain,
        ..=ALL_BUT_EMPTY => Tone::Danger,
        ..=LOW => Tone::Warning,
        _ => Tone::Plain,
    };

    Sign {
        text: percent(battery.share),
        tone,
        ..Sign::of(icon)
    }
}

fn percent(share: f32) -> String {
    words::share_close(format!("{:.0}", share * 100.0))
}

#[cfg(test)]
mod tests {
    use vde_status::{Battery, Device, Link, Network, Power, PowerProfiles, Radios};
    use vde_toolkit::{Tone, widgets::Icon};

    use super::{News, Status, sign_of_the_battery, sign_of_the_network, sign_of_the_sound};

    #[test]
    fn a_battery_warns_only_while_it_drains() {
        let of = |share, power| {
            let sign = sign_of_the_battery(Battery {
                share,
                power,
                lasts: None,
            });

            (sign.icon, sign.text, sign.tone)
        };

        assert_eq!(
            of(0.08, Power::Drains),
            (Icon::Empty, "8%".to_owned(), Tone::Danger)
        );
        assert_eq!(
            of(0.2, Power::Drains),
            (Icon::Low, "20%".to_owned(), Tone::Warning)
        );
        assert_eq!(
            of(0.08, Power::Fills),
            (Icon::Charging, "8%".to_owned(), Tone::Plain)
        );
        assert_eq!(
            of(1.0, Power::Rests),
            (Icon::Full, "100%".to_owned(), Tone::Plain)
        );
    }

    #[test]
    fn sound_that_is_muted_is_faint() {
        let sign = sign_of_the_sound(&Device {
            share: 0.45,
            is_muted: true,
            ..Device::default()
        });

        assert_eq!(sign.icon, Icon::Silent);
        assert_eq!(sign.tone, Tone::Faint);
    }

    #[test]
    fn a_network_that_leads_nowhere_warns() {
        let of = |link, reaches_the_internet| {
            let sign = sign_of_the_network(&Network {
                link,
                name: "Home".to_owned(),
                reaches_the_internet,
                radios: Radios::default(),
            });

            (sign.icon, sign.tone)
        };

        assert_eq!(
            of(Link::Wireless { strength: 80 }, true),
            (Icon::Strong, Tone::Plain)
        );
        assert_eq!(of(Link::Wired, false), (Icon::Cable, Tone::Warning));
        assert_eq!(of(Link::Cut, false), (Icon::Cut, Tone::Faint));
    }

    #[test]
    fn the_battery_and_the_profiles_are_told_by_one_sign_of_power() {
        let mut status = Status::default();

        assert!(status.power_sign().is_none());

        status.hear(News::Battery(Some(Battery {
            share: 0.7,
            power: Power::Drains,
            lasts: None,
        })));

        assert_eq!(
            status.power_sign().map(|(sign, _)| sign.icon),
            Some(Icon::Half)
        );

        status.hear(News::Profiles(Some(PowerProfiles {
            active: "balanced".to_owned(),
            offered: vec!["power-saver".to_owned(), "balanced".to_owned()],
        })));
        status.hear(News::Battery(None));

        let (sign, told) = status.power_sign().unwrap();

        assert_eq!(sign.icon, Icon::Power);
        assert_eq!(told, "Power profile: Balanced");
    }
}
