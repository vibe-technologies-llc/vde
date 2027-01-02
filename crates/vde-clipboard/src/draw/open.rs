use vde_core::Rgb;
use vde_toolkit::widgets::{Ink, Rect, Sketch};
use vde_words::common;

use super::Colours;
use crate::{
    history::{History, Part},
    kept::Kept,
    layout::{BESIDE_THE_TEXT, Open},
    words,
};

impl History {
    pub(super) fn draw_what_is_edited(
        &self,
        open: &Open,
        kept: &Kept,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let behind: Rgb = colours.raised;
        let name = Rect {
            x: open.top.x + on.of(BESIDE_THE_TEXT),
            ..open.top
        };
        let (accent, on_accent) = (on.wear.accent, on.wear.on_accent);

        self.draw_the_sign(
            kept,
            super::sign_in(open.top, on),
            (colours.mute, behind),
            on,
        );
        on.left(name, words::edit(), Ink::of(colours.ink, behind).bold());
        self.draw_a_button(
            (open.cancel, common::cancel(), Part::Cancel),
            (colours.lifted, Ink::of(colours.ink, colours.lifted)),
            on,
        );
        self.draw_a_button(
            (open.save, common::save(), Part::Save),
            (accent, Ink::of(on_accent, accent).bold()),
            on,
        );
    }
}
