use vde_toolkit::{Area, Button, Element, Setting, Text, Tone, widgets::Size};
use vde_words::common;
use vde_work::Format;

use crate::{
    compress::{Compress, Said, Trouble},
    view::{Art, TWO_LINES, format_name, small, toned_small, trouble_told},
    words,
};

const ROW: f32 = 40.0;
const WIDE: f32 = 150.0;

impl Compress {
    pub fn pane<M: Clone + 'static>(
        &self,
        art: &Art,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        const IN_A_ROW: usize = 3;

        let mut all = vec![self.named(says)];

        all.extend(self.wrong(&[
            Trouble::NoName,
            Trouble::NameNotAllowed,
            Trouble::NameTooLong,
        ]));
        all.extend([
            Element::gap(10.0),
            self.formats(0..IN_A_ROW, says),
            Element::gap(6.0),
            self.formats(IN_A_ROW..Format::ALL.len(), says),
            Element::gap(6.0),
            Element::Prose(Text {
                text: self.hint().to_owned(),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
            Element::gap(12.0),
        ]);
        all.extend(self.compression(says));
        all.push(Element::gap(5.0));
        all.extend(self.locking(says));
        all.extend([
            chosen_from(words::save_to(), self.saved_to(art, WIDE, says)),
            chosen_from(words::split_short(), self.sizes(WIDE, says)),
            switch(
                words::skip_hidden(),
                self.skips.hidden,
                says(Said::SkipsHidden),
            ),
        ]);
        all.extend(self.wrong(&[Trouble::NothingLeft]));
        all.extend([
            switch(
                words::move_originals(),
                self.bins_the_originals,
                says(Said::BinsTheOriginals),
            ),
            Element::gap(6.0),
            small(words::skip_named()),
            Element::gap(7.0),
            self.skipped(says),
            Element::gap(12.0),
        ]);

        Element::stacked(all)
    }

    pub fn answers<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> [Element<M>; 2] {
        [
            Element::button(common::cancel(), says(Said::Closes)),
            Element::Button(Button {
                text: words::compress().to_owned(),
                icon: None,
                is_main: true,
                means: self.trouble().is_none().then(|| says(Said::Starts)),
            }),
        ]
    }

    fn locking<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
        if !self.format.supports_password() {
            let about = words::no_password_title(format_name(self.format));

            return vec![
                Element::setting(
                    words::password(),
                    about,
                    Setting::Switch {
                        is_on: false,
                        turned: says(Said::Locks),
                    },
                    None,
                )
                .as_tall(TWO_LINES)
                .off(),
            ];
        }

        let turned = switch(words::password(), self.is_to_be_locked, says(Said::Locks));

        if !self.is_to_be_locked {
            return vec![turned];
        }

        let [first, second] = self.fields_of_the_password(says);

        let mut all = vec![turned, Element::gap(2.0), first, Element::gap(6.0), second];

        all.extend(self.wrong(&[Trouble::NoPassword, Trouble::NotRepeated, Trouble::Differs]));
        all.push(Element::gap(6.0));

        if self.format.hides_names() {
            all.push(self.hides(says));
        }

        all.push(small(words::password_forgotten()));
        all.push(Element::gap(8.0));
        all
    }

    fn wrong<M>(&self, of_these: &[Trouble]) -> Vec<Element<M>> {
        let Some(trouble) = self.trouble().filter(|trouble| of_these.contains(trouble)) else {
            return Vec::new();
        };
        let is_only_unfinished = matches!(trouble, Trouble::NoPassword | Trouble::NotRepeated);

        vec![
            Element::gap(6.0),
            toned_small(
                trouble_told(trouble),
                if is_only_unfinished {
                    Tone::Faint
                } else {
                    Tone::Danger
                },
            ),
        ]
    }
}

fn chosen_from<M: Clone + 'static>(name: &str, offers: Element<M>) -> Element<M> {
    Element::from(Area {
        least: ROW,
        ..Area::of(
            format!("chosen for {name}"),
            Element::row(vec![Element::text(name), Element::Spread, offers]),
        )
    })
}

fn switch<M>(name: &str, is_on: bool, turned: M) -> Element<M> {
    Element::setting(name, "", Setting::Switch { is_on, turned }, None).as_tall(ROW)
}
