use std::{path::Path, rc::Rc, sync::Arc};

use vde_core::{Picture, Size};
use vde_toolkit::{
    Chosen, Desk, Element, Flies, Many, Photo, Pick, Picks, Room, Tone, widgets::Icon,
};
use vde_work::name_of;

use super::{Message, Viewer};
use crate::loading::Held;

pub(super) const TALL: f32 = 150.0;
pub(super) const TALL_WHEN_NARROW: f32 = 118.0;

impl Viewer {
    pub(super) fn flies_as(path: &Path) -> String {
        path.display().to_string()
    }

    pub(super) fn seen_small(&self, path: &Path) -> Option<(Size, Picture)> {
        let size = self.shots.of(path)?.size?;
        let picture = self.album.of(path).or_else(|| self.thumbs.of(path))?;

        Some((size, picture))
    }

    pub(super) fn folder_by_day(&self) -> Element<Message> {
        const ABOVE: f32 = 5.0;
        const BESIDE: f32 = 16.0;
        const BESIDE_WHEN_NARROW: f32 = 14.0;

        let (all, shown, moments) = (
            Rc::clone(&self.all),
            self.at,
            Arc::clone(&self.days.moments),
        );
        let (album, dates) = (Rc::clone(&self.album), self.dates);
        let entries = self.entries();
        let menu: vde_toolkit::Menus<Message> = Rc::new(move || entries.clone());
        let held = self.shown().and_then(|path| match self.loader.held(path)? {
            Held::Shown(shown) => Some(shown.halvings),
            Held::Broken => None,
        });
        let beside = if self.is_narrow() {
            BESIDE_WHEN_NARROW
        } else {
            BESIDE
        };

        let many = Many {
            count: self.all.len(),
            wide: None,
            tall: self.laid.tall,
            is_a_table: false,
            made: Rc::new(move |at| {
                let Some(path) = all.get(at) else {
                    return Element::Spread;
                };
                let picture = album.of(path);

                if picture.is_none() {
                    album.wish(path);
                }

                let halvings = held
                    .as_ref()
                    .filter(|_| at == shown)
                    .cloned()
                    .unwrap_or_else(|| picture.iter().cloned().collect());

                Element::Photo(Box::new(Photo {
                    name: name_of(path),
                    about: moments
                        .get(at)
                        .map(|moment| dates.time(moment.time()))
                        .unwrap_or_default(),
                    picture,
                    stands_for: None,
                    icon: Icon::Image,
                    tone: Tone::Plain,
                    is_chosen: at == shown,
                    is_always_named: false,
                    menu: Some(Rc::clone(&menu)),
                    flies: Some(Flies {
                        key: Self::flies_as(path),
                        halvings,
                    }),
                }))
            }),
            picks: Some(Picks {
                chosen: Rc::new(Chosen::only(self.at)),
                has_the_keys: true,
                said: Rc::new(Message::Picked),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: None,
        };

        Element::scrolled(
            "folder",
            Element::with_room(
                Room {
                    before: beside,
                    after: beside,
                    above: ABOVE,
                    below: beside,
                },
                Element::Album(Rc::clone(&self.laid), many),
            ),
        )
    }

    pub(super) fn is_picked(&mut self, pick: &Pick) {
        match *pick {
            Pick::Only(at) if self.is_pressed => self.enters(at),
            Pick::Open(at) | Pick::OpenElsewhere(at) => self.enters(at),

            Pick::Only(at)
            | Pick::Also(at)
            | Pick::UpTo(at)
            | Pick::AlsoUpTo(at)
            | Pick::Stand(at) => {
                if at < self.all.len() {
                    self.go_to(at);
                }
            }

            Pick::Within { .. }
            | Pick::All
            | Pick::Nothing
            | Pick::Name(_)
            | Pick::Letter(_)
            | Pick::Out => {}
        }
    }

    pub(super) fn enters(&mut self, at: usize) {
        const KEPT_BESIDE_A_PICTURE: usize = 60;

        if !self.is_in_the_folder || at >= self.all.len() {
            return;
        }

        self.go_to(at);
        self.number += 1;
        self.is_in_the_folder = false;
        self.is_pressed = false;
        self.album.keeps_only(KEPT_BESIDE_A_PICTURE);
    }

    pub(super) fn leaves_for_the_folder(&mut self, desk: &Desk<Message>) {
        if self.is_in_the_folder || self.crop.is_some() || self.slides.is_some() {
            return;
        }

        if !std::mem::replace(&mut self.has_begun_the_album, true) {
            let post = desk.post();

            self.album
                .begin(move |read| post.send(Message::Preview(read)));
        }

        self.is_in_the_folder = true;
        self.near = None;
        self.gather();
    }
}
