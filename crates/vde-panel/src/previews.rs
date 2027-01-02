use std::rc::Rc;

use vde_core::{Picture, Size};
use vde_toolkit::{
    Leaf, Peek, Preview, Previews,
    wayland::{OpenWindow, screens_here},
};

use crate::{
    Message, Panel, is_upright, menus::menu_of_a_window, said_of, stacks::with_any, words,
};

pub const NAME: &str = "windows";

impl Panel {
    pub fn peek_at(&self, windows: &[String]) -> Option<Peek<Message>> {
        let is_offered = self.settings.panel.shows_previews;

        (is_offered && !windows.is_empty()).then(|| Peek {
            leaf: NAME,
            chosen: Message::Peeked(windows.to_vec()),
        })
    }

    pub fn windows_leaf(&self) -> Option<Leaf<Message>> {
        let stack = with_any(
            self.stacks(),
            |window: &OpenWindow| window.identifier.as_str(),
            &self.previewed,
        )?;

        let known = self.known(&stack);
        let windows = stack
            .windows
            .iter()
            .map(|window| self.preview_of(window, known.picture.clone()))
            .collect();

        let is_upright = is_upright(&self.settings);
        let another = known.entry.as_ref().map(|entry| {
            (
                words::open_another().to_owned(),
                Message::AnotherWindow(Box::new(entry.clone())),
            )
        });

        Some(
            Previews {
                is_upright,
                room: self.room_for_windows(is_upright),
                windows,
                another,
            }
            .into_leaf(),
        )
    }

    pub fn size_of_the_screen(&self) -> Option<Size> {
        let is_ours = |name: &str| self.desks.screen.is_empty() || name == self.desks.screen;

        screens_here()
            .ok()?
            .into_iter()
            .find(|screen| screen.is_on && is_ours(&screen.name))
            .map(|screen| screen.area().size)
    }

    fn room_for_windows(&self, is_upright: bool) -> (f32, f32) {
        const USUAL: Size = Size {
            width: 1280,
            height: 720,
        };

        let (width, height) = self.room;
        let Size {
            width: widest,
            height: tallest,
        } = self.screen_size.unwrap_or(USUAL);

        if is_upright {
            (widest as f32 - width, height)
        } else {
            (width, tallest as f32 - height)
        }
    }

    fn preview_of(&self, window: &OpenWindow, of_the_program: Option<Picture>) -> Preview<Message> {
        let (of_the_menu, desks, keys) = (
            window.clone(),
            self.named_desks(),
            self.settings.keys.clone(),
        );

        Preview {
            window: window.identifier.clone(),
            title: said_of(window),
            size: window.size,
            picture: self.icon_of(window, false, of_the_program),
            is_in_front: window.is_active,
            is_put_away: window.is_minimized,
            brought: Message::Brought(window.clone()),
            closed: Message::Close(vec![window.clone()]),
            menu: Some(Rc::new(move || {
                menu_of_a_window(&of_the_menu, &desks, &keys)
            })),
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::{Crew, config::Settings};

    use crate::{Message, Panel};

    fn a_panel(settings: Settings) -> Panel {
        Panel::new(settings, Crew::default(), None, None, None)
    }

    #[test]
    fn a_button_offers_pictures_of_its_windows_unless_that_is_turned_off() {
        let windows = ["notes".to_owned()];
        let mut settings = Settings::default();

        let offered = a_panel(settings.clone()).peek_at(&windows).unwrap();

        assert!(matches!(offered.chosen, Message::Peeked(known) if known == windows));
        assert!(a_panel(settings.clone()).peek_at(&[]).is_none());

        settings.panel.shows_previews = false;

        assert!(a_panel(settings).peek_at(&windows).is_none());
    }
}
