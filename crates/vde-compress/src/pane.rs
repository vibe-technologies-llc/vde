use vde_toolkit::{Button, Element, Setting, Tone};
use vde_words::common;

use crate::{
    compress::{Compress, Said, Trouble},
    view::{format_name, small, toned_small, trouble_told},
    words,
};

impl Compress {
    pub fn pane<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        const BETWEEN: f32 = 10.0;

        let mut all = vec![self.named(says)];

        all.extend(self.wrong(&[
            Trouble::NoName,
            Trouble::NameNotAllowed,
            Trouble::NameTooLong,
        ]));
        all.extend([
            Element::gap(BETWEEN),
            Element::Rows(self.rows_of_the_archive(says)),
            Element::gap(BETWEEN),
        ]);
        all.extend(self.locking(says));
        all.extend([
            Element::gap(BETWEEN),
            Element::Rows(self.rows_of_the_files(says)),
        ]);
        all.extend(self.wrong(&[Trouble::NothingLeft]));
        all.push(Element::gap(BETWEEN));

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
        let can_be_locked = self.format.supports_password();
        let about = if can_be_locked {
            String::new()
        } else {
            words::no_password_title(format_name(self.format))
        };

        let switch = Element::setting(
            words::password(),
            about,
            Setting::Switch {
                is_on: can_be_locked && self.is_to_be_locked,
                turned: says(Said::Locks),
            },
            None,
        );

        if !can_be_locked {
            return vec![Element::Rows(vec![switch.off()])];
        }

        if !self.is_to_be_locked {
            return vec![Element::Rows(vec![switch])];
        }

        let hides = self.format.hides_names().then(|| self.hides(says));
        let [first, second] = self.fields_of_the_password(says);

        let mut all = vec![
            Element::Rows([switch].into_iter().chain(hides).collect()),
            Element::gap(8.0),
            first,
            Element::gap(6.0),
            second,
        ];

        all.extend(self.wrong(&[Trouble::NoPassword, Trouble::NotRepeated, Trouble::Differs]));
        all.extend([Element::gap(6.0), small(words::password_forgotten())]);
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
