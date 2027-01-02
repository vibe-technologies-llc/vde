use std::collections::HashMap;

use vde_status::{BudPlace, Peer, Playing, Sound};

const WHILE_SPEAKING: f32 = 0.2;
const AS_GOOD_AS: f32 = 0.02;

#[derive(Default)]
pub struct Worn {
    in_the_ear: HashMap<String, usize>,
    paused: HashMap<String, Paused>,
    hushed: Option<Hushed>,
}

pub struct Around<'a> {
    pub sound: Option<&'a Sound>,
    pub playing: &'a [Playing],
    pub settings: &'a vde_toolkit::config::Sound,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Pause(String),
    GoOn(String),
    Loudness { output: u32, share: f32 },
}

struct Paused {
    were_in: usize,
    players: Vec<Held>,
}

struct Held {
    player: String,
    is_seen_paused: bool,
}

struct Hushed {
    address: String,
    output: u32,
    before: f32,
    lowered_to: f32,
}

impl Around<'_> {
    fn goes_to(&self, address: &str) -> bool {
        self.sound
            .and_then(Sound::output)
            .and_then(|output| output.wireless_at.as_deref())
            .is_some_and(|at| at.eq_ignore_ascii_case(address))
    }
}

impl Worn {
    pub fn follow(&mut self, peers: &[Peer], around: &Around<'_>) -> Vec<Deed> {
        let worn: Vec<(String, &Peer)> = peers
            .iter()
            .filter(|peer| peer.is_joined && peer.buds.is_some())
            .filter_map(|peer| Some((peer.address()?, peer)))
            .collect();
        let is_here = |address: &String| worn.iter().any(|(of, _)| of == address);

        self.in_the_ear.retain(|address, _| is_here(address));
        self.paused.retain(|address, _| is_here(address));

        let mut deeds = Vec::new();

        for (address, peer) in &worn {
            self.follow_the_ears(address, peer, around, &mut deeds);
        }

        let speaking = worn
            .iter()
            .filter(|(_, peer)| peer.buds.as_ref().is_some_and(|buds| buds.is_speaking))
            .map(|(address, _)| address.as_str());

        self.follow_the_voice(speaking.collect(), around, &mut deeds);
        deeds
    }

    pub fn players_changed(&mut self, playing: &[Playing]) {
        for paused in self.paused.values_mut() {
            paused.players.retain_mut(|held| {
                let now = playing.iter().find(|playing| playing.player == held.player);

                match now {
                    Some(now) if now.is_playing => !held.is_seen_paused,

                    Some(_) => {
                        held.is_seen_paused = true;
                        true
                    }

                    None => false,
                }
            });
        }

        self.paused.retain(|_, paused| !paused.players.is_empty());
    }

    fn follow_the_ears(
        &mut self,
        address: &str,
        peer: &Peer,
        around: &Around<'_>,
        deeds: &mut Vec<Deed>,
    ) {
        if !around.settings.pauses_when_taken_out(address) {
            self.paused.remove(address);
            self.in_the_ear.remove(address);
            return;
        }

        let Some(now) = buds_in_the_ear(peer) else {
            return;
        };
        let Some(before) = self.in_the_ear.insert(address.to_owned(), now) else {
            return;
        };

        if now < before && around.goes_to(address) {
            self.pause(address, before, around.playing, deeds);
        }

        let is_back = self
            .paused
            .get(address)
            .is_some_and(|paused| now >= paused.were_in);

        if let Some(paused) = is_back.then(|| self.paused.remove(address)).flatten()
            && around.goes_to(address)
        {
            deeds.extend(
                paused
                    .players
                    .into_iter()
                    .map(|held| Deed::GoOn(held.player)),
            );
        }
    }

    fn pause(&mut self, address: &str, were_in: usize, playing: &[Playing], deeds: &mut Vec<Deed>) {
        for playing in playing.iter().filter(|playing| playing.is_playing) {
            let paused = self
                .paused
                .entry(address.to_owned())
                .or_insert_with(|| Paused {
                    were_in,
                    players: Vec::new(),
                });

            if paused
                .players
                .iter()
                .all(|held| held.player != playing.player)
            {
                paused.players.push(Held {
                    player: playing.player.clone(),
                    is_seen_paused: false,
                });
                deeds.push(Deed::Pause(playing.player.clone()));
            }
        }
    }

    fn follow_the_voice(
        &mut self,
        speaking: Vec<&str>,
        around: &Around<'_>,
        deeds: &mut Vec<Deed>,
    ) {
        if let Some(hushed) = &self.hushed
            && !speaking.contains(&hushed.address.as_str())
        {
            let share_now = around
                .sound
                .into_iter()
                .flat_map(|sound| &sound.outputs)
                .find(|output| output.index == hushed.output)
                .map(|output| output.share);
            let is_untouched = share_now.is_some_and(|share| {
                (share - hushed.lowered_to).abs() < AS_GOOD_AS
                    || (share - hushed.before).abs() < AS_GOOD_AS
            });

            if is_untouched {
                deeds.push(Deed::Loudness {
                    output: hushed.output,
                    share: hushed.before,
                });
            }

            self.hushed = None;
        }

        if self.hushed.is_some() {
            return;
        }

        let Some(address) = speaking.into_iter().find(|address| around.goes_to(address)) else {
            return;
        };
        let Some(output) = around.sound.and_then(Sound::output) else {
            return;
        };
        let lowered_to = output.share * WHILE_SPEAKING;

        self.hushed = Some(Hushed {
            address: address.to_owned(),
            output: output.index,
            before: output.share,
            lowered_to,
        });
        deeds.push(Deed::Loudness {
            output: output.index,
            share: lowered_to,
        });
    }
}

fn buds_in_the_ear(peer: &Peer) -> Option<usize> {
    let charges = &peer.buds.as_ref()?.charges;

    if charges.is_empty() {
        return None;
    }

    charges
        .iter()
        .filter(|charge| charge.part.is_a_bud())
        .map(|charge| charge.place)
        .try_fold(0, |in_the_ear, place| {
            Some(in_the_ear + usize::from(place? == BudPlace::InEar))
        })
}

#[cfg(test)]
mod tests {
    use vde_status::{
        BudPart, BudPlace, Buds, Charge, Device, Peer, Playing, Sort::Headphones, Sound,
    };
    use vde_toolkit::config::{DeviceSound, Sound as Settings};

    use super::{Around, Deed, Worn};

    const ADDRESS: &str = "AA:BB:CC:00:11:22";
    const MUSIC: &str = "org.mpris.MediaPlayer2.music";

    struct Scene {
        worn: Worn,
        peer: Peer,
        sound: Sound,
        playing: Vec<Playing>,
        settings: Settings,
    }

    impl Scene {
        fn with_both_in() -> Self {
            let mut peer = Peer::unknown("AirPods", Headphones, ADDRESS);
            let output = Device {
                index: 7,
                wireless_at: Some(ADDRESS.to_owned()),
                share: 0.5,
                is_chosen: true,
                ..Device::default()
            };

            peer.is_joined = true;

            let mut scene = Self {
                worn: Worn::default(),
                peer,
                sound: Sound {
                    outputs: vec![output],
                    ..Sound::default()
                },
                playing: vec![player(true)],
                settings: Settings::default(),
            };

            assert_eq!(scene.wears(BudPlace::InEar, BudPlace::InEar), []);
            scene
        }

        fn wears(&mut self, left: BudPlace, right: BudPlace) -> Vec<Deed> {
            let charge = |part, place| Charge {
                part,
                share: 80,
                is_charging: false,
                place: Some(place),
            };

            self.peer.buds = Some(Buds {
                charges: vec![charge(BudPart::Left, left), charge(BudPart::Right, right)],
                ..self.peer.buds.take().unwrap_or_default()
            });
            self.follow()
        }

        fn speaks(&mut self, is_speaking: bool) -> Vec<Deed> {
            if let Some(buds) = &mut self.peer.buds {
                buds.is_speaking = is_speaking;
            }

            self.follow()
        }

        fn follow(&mut self) -> Vec<Deed> {
            let around = Around {
                sound: Some(&self.sound),
                playing: &self.playing,
                settings: &self.settings,
            };

            self.worn.follow(std::slice::from_ref(&self.peer), &around)
        }

        fn plays(&mut self, is_playing: bool) {
            self.playing = vec![player(is_playing)];
            self.worn.players_changed(&self.playing);
        }
    }

    fn player(is_playing: bool) -> Playing {
        Playing {
            player: MUSIC.to_owned(),
            is_playing,
            ..Playing::default()
        }
    }

    fn pause() -> Vec<Deed> {
        vec![Deed::Pause(MUSIC.to_owned())]
    }

    fn go_on() -> Vec<Deed> {
        vec![Deed::GoOn(MUSIC.to_owned())]
    }

    use BudPlace::{InCase, InEar, OutOfEar};

    #[test]
    fn a_bud_taken_out_pauses_and_both_back_in_go_on() {
        let mut scene = Scene::with_both_in();

        assert_eq!(scene.wears(OutOfEar, InEar), pause());

        scene.plays(false);

        assert_eq!(scene.wears(OutOfEar, OutOfEar), []);
        assert_eq!(scene.wears(InEar, OutOfEar), []);
        assert_eq!(scene.wears(InEar, InEar), go_on());
        assert_eq!(scene.wears(InEar, InEar), []);
    }

    #[test]
    fn both_taken_out_at_once_pause_and_a_bud_in_the_case_counts_as_out() {
        let mut scene = Scene::with_both_in();

        assert_eq!(scene.wears(InCase, OutOfEar), pause());

        scene.plays(false);

        assert_eq!(scene.wears(InEar, InEar), go_on());
    }

    #[test]
    fn one_bud_worn_alone_goes_on_once_it_is_back() {
        let mut scene = Scene::with_both_in();

        scene.wears(InEar, InCase);
        scene.plays(false);
        scene.playing = vec![player(true)];
        scene.worn.players_changed(&scene.playing);

        assert_eq!(scene.wears(OutOfEar, InCase), pause());

        scene.plays(false);

        assert_eq!(scene.wears(InEar, InCase), go_on());
    }

    #[test]
    fn nothing_goes_on_that_was_not_paused_by_taking_out() {
        let mut scene = Scene::with_both_in();

        scene.plays(false);

        assert_eq!(scene.wears(OutOfEar, InEar), []);
        assert_eq!(scene.wears(InEar, InEar), []);
    }

    #[test]
    fn what_the_person_started_and_paused_by_hand_meanwhile_stays_paused() {
        let mut scene = Scene::with_both_in();

        scene.wears(OutOfEar, InEar);
        scene.plays(false);
        scene.plays(true);
        scene.plays(false);

        assert_eq!(scene.wears(InEar, InEar), []);
    }

    #[test]
    fn a_player_that_is_gone_is_not_started() {
        let mut scene = Scene::with_both_in();

        scene.wears(OutOfEar, InEar);
        scene.playing.clear();
        scene.worn.players_changed(&scene.playing);

        assert_eq!(scene.wears(InEar, InEar), []);
    }

    #[test]
    fn nothing_is_paused_or_started_while_the_sound_goes_elsewhere() {
        let mut scene = Scene::with_both_in();

        scene.sound.outputs[0].wireless_at = None;

        assert_eq!(scene.wears(OutOfEar, InEar), []);
        assert_eq!(scene.wears(InEar, InEar), []);

        scene.sound.outputs[0].wireless_at = Some(ADDRESS.to_owned());

        assert_eq!(scene.wears(OutOfEar, InEar), pause());

        scene.plays(false);
        scene.sound.outputs[0].wireless_at = None;

        assert_eq!(scene.wears(InEar, InEar), []);

        scene.sound.outputs[0].wireless_at = Some(ADDRESS.to_owned());

        assert_eq!(scene.wears(InEar, InEar), []);
    }

    #[test]
    fn a_device_that_is_told_not_to_pause_plays_on() {
        let mut scene = Scene::with_both_in();
        let chosen = DeviceSound {
            pause_when_taken_out: Some(false),
            ..DeviceSound::default()
        };

        scene
            .settings
            .devices
            .insert(Settings::card_of(ADDRESS), chosen);

        assert_eq!(scene.wears(OutOfEar, InEar), []);
        assert_eq!(scene.wears(InEar, InEar), []);
    }

    #[test]
    fn headphones_that_left_and_came_back_start_nothing() {
        let mut scene = Scene::with_both_in();

        scene.wears(OutOfEar, OutOfEar);
        scene.plays(false);
        scene.peer.is_joined = false;
        scene.follow();
        scene.peer.is_joined = true;

        assert_eq!(scene.wears(InEar, InEar), []);
    }

    #[test]
    fn speaking_turns_the_sound_down_and_it_comes_back_unless_it_was_changed() {
        let mut scene = Scene::with_both_in();
        let loudness = |share| Deed::Loudness { output: 7, share };

        assert_eq!(scene.speaks(true), [loudness(0.1)]);
        assert_eq!(scene.speaks(true), []);

        scene.sound.outputs[0].share = 0.1;

        assert_eq!(scene.speaks(false), [loudness(0.5)]);

        scene.sound.outputs[0].share = 0.5;

        assert_eq!(scene.speaks(true), [loudness(0.1)]);

        scene.sound.outputs[0].share = 0.8;

        assert_eq!(scene.speaks(false), []);
    }

    #[test]
    fn speaking_that_ends_with_the_connection_gives_the_sound_back() {
        let mut scene = Scene::with_both_in();

        scene.speaks(true);
        scene.peer.buds = None;

        assert_eq!(
            scene.follow(),
            [Deed::Loudness {
                output: 7,
                share: 0.5
            }]
        );
    }
}
