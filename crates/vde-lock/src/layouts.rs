use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};

use vde_config::{Console, Layout, Settings};
use vde_toolkit::{
    Element, Greeting, Leaf, Offered, Post, Tag,
    wayland::{Bell, OpenWindows},
    widgets::Icon,
};
use vde_words::common;

pub const LAYOUTS: &str = "keyboard";

#[derive(Clone, Debug)]
pub enum LayoutNews {
    Named(Vec<String>),
    Reached(Bell),
    Used(u32),
    Chosen(u32),
}

#[derive(Default)]
pub struct Layouts {
    wished: Vec<(String, String)>,
    names: Vec<String>,
    used: u32,
    bell: Option<Bell>,
    watched: Option<Arc<()>>,
}

impl Layouts {
    pub fn follow<M: From<LayoutNews> + Send + 'static>(
        &mut self,
        settings: &Settings,
        post: &Post<M>,
    ) {
        let wished = Some(settings.keyboard.layouts())
            .filter(|own| !own.is_empty())
            .unwrap_or_else(|| Console::here().layouts());

        if wished == self.wished {
            return;
        }

        self.wished.clone_from(&wished);
        self.names.clear();

        if wished.len() < 2 {
            return;
        }

        let named = post.clone();

        thread::spawn(move || {
            named.send(M::from(LayoutNews::Named(names_of(
                &wished,
                &Layout::all(),
            ))));
        });

        if self.watched.is_none() {
            let watched = Arc::new(());

            watch(&watched, post.clone());
            self.watched = Some(watched);
        }
    }

    pub fn take(&mut self, news: LayoutNews) {
        match news {
            LayoutNews::Named(names) => self.names = names,
            LayoutNews::Reached(bell) => self.bell = Some(bell),
            LayoutNews::Used(used) => self.used = used,

            LayoutNews::Chosen(chosen) => {
                if let Some(bell) = &self.bell {
                    bell.use_layout(chosen);
                }
            }
        }
    }

    pub fn tag<M: Clone>(&self) -> Option<Element<M>> {
        let name = self.names.get(self.used as usize)?;
        let tag = Element::from(Greeting::Tag(Tag {
            icon: None,
            picture: None,
            text: name.clone(),
            leads: true,
        }));

        Some(tag.called(common::the_keyboard(name)).raises(LAYOUTS))
    }

    pub fn leaf<M: From<LayoutNews>>(&self) -> Leaf<M> {
        const WIDE: f32 = 200.0;
        const TALLEST: f32 = 420.0;

        let rows = (0..)
            .zip(&self.names)
            .map(|(place, name)| {
                Greeting::Offered(Offered {
                    icon: Icon::Keys,
                    picture: None,
                    name: name.clone(),
                    is_chosen: place == self.used,
                    means: M::from(LayoutNews::Chosen(place)),
                })
                .into()
            })
            .collect();

        Leaf {
            view: Element::close(rows),
            wide: WIDE,
            tallest: TALLEST,
        }
    }
}

fn names_of(wished: &[(String, String)], known: &[Layout]) -> Vec<String> {
    wished
        .iter()
        .map(|(layout, variant)| {
            known
                .iter()
                .find(|known| known.layout == *layout && known.variant == *variant)
                .map_or_else(|| layout.to_uppercase(), |known| known.name.clone())
        })
        .collect()
}

fn watch<M: From<LayoutNews> + Send + 'static>(watched: &Arc<()>, post: Post<M>) {
    const NOT_TOLD_YET: u32 = u32::MAX;

    let watched = Arc::downgrade(watched);

    thread::spawn(move || {
        let windows = match OpenWindows::watched() {
            Ok(windows) => windows,

            Err(error) => {
                eprintln!("vde-lock: the keyboard layout is not shown: {error}");
                return;
            }
        };
        let told = AtomicU32::new(NOT_TOLD_YET);

        post.send(M::from(LayoutNews::Reached(windows.bell())));
        windows.tell(move |open| {
            if told.swap(open.layout, Ordering::AcqRel) == open.layout {
                return watched.strong_count() > 0;
            }

            post.send(M::from(LayoutNews::Used(open.layout)))
        });
    });
}

#[cfg(test)]
mod tests {
    use vde_config::{Layout, Settings};
    use vde_toolkit::{Offscreen, widgets::Measure};

    use super::{LAYOUTS, LayoutNews, names_of};
    use crate::{Lock, Message, pictures::way};

    #[test]
    fn the_menu_of_layouts_closes_once_one_is_chosen() {
        let mut window = Offscreen::of(
            Lock::new(way(), None),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        window.is_sized(1280, 800);
        window.raises_what_opens();
        window.says(Message::Layout(LayoutNews::Named(
            ["English (US)", "German"].map(str::to_owned).into(),
        )));
        window.raises(LAYOUTS);

        assert!(window.raised().is_some());

        window.says(Message::Layout(LayoutNews::Chosen(1)));
        window.waits(std::time::Duration::from_secs(1));

        assert!(window.raised().is_none());
    }

    #[test]
    fn layouts_are_called_by_their_names_and_unknown_ones_by_their_codes() {
        let known = Layout::listed_in("! layout\n  us English (US)\n  de German\n");
        let wished = [("de", ""), ("us", ""), ("xx", "")]
            .map(|(layout, variant)| (layout.to_owned(), variant.to_owned()));

        assert_eq!(names_of(&wished, &known), ["German", "English (US)", "XX"]);
    }
}
