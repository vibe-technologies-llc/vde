use std::{path::Path, thread};

use vde_core::Picture;
use vde_password::{Person, picture_of};
use vde_picture::{Cut, made_small_outside};
use vde_status::{Battery, Link, Network, Play, Players, Playing, Power};
use vde_toolkit::{Element, Face, Greeting, Post, Song, Square, Tag, widgets::Icon};

use crate::words;

#[derive(Clone, Debug)]
pub enum News {
    Face(Picture),
    Battery(Option<Battery>),
    Link(Link),
    Plays(Vec<Playing>),
    Cover(String, Picture),
    Play(Play),
}

#[derive(Default)]
pub struct Around {
    face: Option<Picture>,
    battery: Option<Battery>,
    link: Link,
    playing: Option<Playing>,
    cover: Option<(String, Picture)>,
    players: Option<Players>,
}

impl Around {
    pub fn is_watched<M: From<News> + Send + 'static>(&self, person: &Person, post: &Post<M>) {
        const SIDE: u32 = 256;

        let (of_the_face, of_the_battery) = (post.clone(), post.clone());
        let of_the_link = post.clone();

        if let Some(path) = picture_of(&person.name) {
            thread::spawn(move || {
                if let Some(face) = small(&path, SIDE, Cut::Round) {
                    of_the_face.send(M::from(News::Face(face)));
                }
            });
        }

        Battery::watched(move |battery| of_the_battery.send(M::from(News::Battery(battery))));
        Network::watched(move |network| {
            let link = network.map_or(Link::Cut, |network| network.link);

            of_the_link.send(M::from(News::Link(link)))
        });
    }

    pub fn hears_what_plays<M: From<News> + Send + 'static>(
        &mut self,
        is_shown: bool,
        post: &Post<M>,
    ) {
        if !is_shown {
            self.players = None;
            self.playing = None;
        } else if self.players.is_none() {
            let post = post.clone();

            self.players = Some(Players::watched(move |playing| {
                post.send(M::from(News::Plays(playing)))
            }));
        }
    }

    pub fn take<M: From<News> + Send + 'static>(&mut self, news: News, post: &Post<M>) {
        match news {
            News::Face(face) => self.face = Some(face),
            News::Battery(battery) => self.battery = battery,
            News::Link(link) => self.link = link,

            News::Plays(all) => {
                let before = self.playing.take();

                self.playing = most_likely(all).filter(|_| self.players.is_some());
                self.look_for_a_cover(before.as_ref(), post);
            }

            News::Cover(path, picture) => {
                let is_wanted = self
                    .playing
                    .as_ref()
                    .is_some_and(|playing| playing.cover.as_ref() == Some(&path));

                if is_wanted {
                    self.cover = Some((path, picture));
                }
            }

            News::Play(play) => {
                if let (Some(players), Some(playing)) = (&self.players, &self.playing) {
                    players.play_on(playing.player.clone(), play);
                }
            }
        }
    }

    fn look_for_a_cover<M: From<News> + Send + 'static>(
        &mut self,
        before: Option<&Playing>,
        post: &Post<M>,
    ) {
        const SIDE: u32 = 80;

        let track = |playing: &Playing| Some((playing.cover.clone()?, playing.title.clone()));
        let now = self.playing.as_ref().and_then(track);

        if now == before.and_then(track) {
            return;
        }

        self.cover = None;

        if let Some((path, _)) = now {
            let post = post.clone();

            thread::spawn(move || {
                if let Some(cover) = small(Path::new(&path), SIDE, Cut::Square) {
                    post.send(M::from(News::Cover(path, cover)));
                }
            });
        }
    }

    pub fn face(&self, person: &Person) -> Face {
        self.face
            .clone()
            .map_or_else(|| Face::of_a_name(&person.called), Face::Picture)
    }

    pub fn link<M: Clone>(&self) -> Option<Element<M>> {
        let icon = match self.link {
            Link::Cut | Link::Joining => return None,
            Link::Wired => Icon::Cable,
            Link::Wireless { strength: ..34 } => Icon::Faint,
            Link::Wireless { strength: ..67 } => Icon::Fair,
            Link::Wireless { .. } => Icon::Strong,
        };

        Some(
            Greeting::Tag(Tag {
                icon: Some(icon),
                picture: None,
                text: String::new(),
                leads: false,
            })
            .into(),
        )
    }

    pub fn is_on_battery(&self) -> bool {
        self.battery
            .is_some_and(|battery| battery.power == Power::Drains)
    }

    pub fn battery<M: Clone>(&self) -> Option<Element<M>> {
        let battery = self.battery?;
        let icon = match battery.power {
            Power::Fills => Icon::Charging,
            Power::Drains if battery.share <= 0.1 => Icon::BatteryWarning,
            Power::Drains | Power::Rests => Icon::of_a_charge(battery.share),
        };

        Some(
            Greeting::Tag(Tag {
                icon: Some(icon),
                picture: None,
                text: words::share(format!("{:.0}", battery.share * 100.0)),
                leads: false,
            })
            .into(),
        )
    }

    pub fn what_plays<M: Clone + From<News>>(&self) -> Option<[Element<M>; 2]> {
        let playing = self.playing.as_ref()?;
        let by = if playing.by.is_empty() && playing.title != playing.program {
            &playing.program
        } else {
            &playing.by
        };

        let song = Greeting::Song(Song {
            cover: self.cover.as_ref().map(|(_, cover)| cover.clone()),
            title: playing.title.clone(),
            by: by.clone(),
        });

        Some([song.into(), buttons(playing)])
    }
}

fn small(path: &Path, side: u32, cut: Cut) -> Option<Picture> {
    const CORNER_OF_A_COVER: f32 = 14.0;

    made_small_outside(path, side, cut)
        .inspect_err(|error| eprintln!("vde-lock: a picture is not shown: {error}"))
        .ok()
        .map(|pixels| match cut {
            Cut::Round => pixels.into(),
            Cut::Square => vde_core::with_round_corners(pixels, CORNER_OF_A_COVER).into(),
        })
}

fn most_likely(all: Vec<Playing>) -> Option<Playing> {
    let plays = all.iter().position(|playing| playing.is_playing);

    all.into_iter().nth(plays.unwrap_or_default())
}

fn buttons<M: From<News>>(playing: &Playing) -> Element<M> {
    let button = |icon, play, can: bool, told: &str| Square {
        icon,
        means: can.then(|| M::from(News::Play(play))),
        told: told.to_owned(),
    };
    let (icon, says) = if playing.is_playing {
        (Icon::Paused, words::pause())
    } else {
        (Icon::Playing, words::play())
    };

    Greeting::Bare(vec![
        button(
            Icon::Backward,
            Play::Previous,
            playing.has_a_previous,
            words::one_before(),
        ),
        button(icon, Play::PlayOrPause, true, says),
        button(
            Icon::Forward,
            Play::Next,
            playing.has_a_next,
            words::next_one(),
        ),
    ])
    .into()
}

#[cfg(test)]
mod tests {
    use vde_core::{Picture, Pixels, Size};
    use vde_password::People;
    use vde_status::Playing;
    use vde_toolkit::{Desk, Face};

    use super::{Around, News, most_likely};

    fn track(title: &str, cover: Option<&str>, is_playing: bool) -> Playing {
        Playing {
            title: title.to_owned(),
            cover: cover.map(str::to_owned),
            is_playing,
            ..Playing::default()
        }
    }

    fn dot() -> Picture {
        Pixels {
            size: Size {
                width: 1,
                height: 1,
            },
            bytes: vec![0; 4],
        }
        .into()
    }

    #[test]
    fn what_plays_goes_before_what_is_paused_and_something_paused_before_nothing() {
        let paused = track("paused", None, false);
        let plays = track("plays", None, true);
        let title = |all| most_likely(all).map(|playing| playing.title);

        assert_eq!(title(vec![paused.clone(), plays]).unwrap(), "plays");
        assert_eq!(title(vec![paused]).unwrap(), "paused");
        assert_eq!(title(Vec::new()), None);
    }

    #[test]
    fn nothing_is_told_of_what_plays_where_that_is_switched_off() {
        let desk = Desk::<News>::default();
        let mut around = Around::default();

        around.take(News::Plays(vec![track("song", None, true)]), &desk.post());

        assert!(around.what_plays::<News>().is_none());
    }

    #[test]
    fn a_cover_that_comes_after_its_song_is_over_is_not_shown() {
        let desk = Desk::<News>::default();
        let mut around = Around {
            playing: Some(track("now", Some("/covers/now.png"), true)),
            ..Around::default()
        };

        around.take(
            News::Cover("/covers/before.png".into(), dot()),
            &desk.post(),
        );

        assert!(around.cover.is_none());

        around.take(News::Cover("/covers/now.png".into(), dot()), &desk.post());

        assert!(around.cover.is_some());
    }

    #[test]
    fn a_person_without_a_picture_is_shown_by_their_first_letters() {
        let people = People::read("ella:x:1000:1000:élodie:/home/ella:/bin/sh");
        let ella = people.who_may_log_in().next().unwrap();

        assert_eq!(Around::default().face(ella), Face::Letters("É".to_owned()));
    }
}
