use std::rc::Rc;

use vde_core::Picture;
use vde_status::Emblem;
use vde_toolkit::{
    Beside, Element, Leaf, Mark, Menus, Quick, Row, RowEnd, Sign, Tone,
    config::{OwnSign, Page, Part, Shows},
    widgets::Icon,
};
use vde_words::common;

use crate::{
    Message, Panel,
    emblems::{self, drawing_of, moved_by_its_menu},
    menus::settings_of_an_item,
    plugged, quick, words,
};

pub const NAME: &str = "hidden icons";

const SIDE: f32 = 20.0;

impl Panel {
    pub fn hidden_leaf(&self) -> Leaf<Message> {
        const WIDE: f32 = 330.0;
        const TALLEST: f32 = 560.0;
        const TALLEST_LIST: f32 = 546.0;
        const AROUND: f32 = 5.0;

        let heading = |text: &str| Quick::Heading(text.to_owned(), Beside::Nothing).into();
        let at_work = self.at_work.rows(|program| {
            let faces = self.faces.as_ref()?;

            faces.of(program)?.picture.clone()
        });
        let of_programs = self
            .shelf
            .behind(self.taskbar())
            .into_iter()
            .map(|(emblem, picture)| self.row_of_an_emblem(emblem, picture.cloned()));
        let own = self
            .own_signs_behind()
            .into_iter()
            .filter_map(|sign| self.row_of_our_own(sign));

        let behind: Vec<Element<Message>> = of_programs.chain(own).collect();

        let in_progress: Vec<Element<Message>> = if at_work.is_empty() {
            Vec::new()
        } else {
            std::iter::once(heading(words::still_going_on()))
                .chain(at_work)
                .collect()
        };
        let background = if behind.is_empty() {
            vec![Element::prose(words::nothing_is_hidden(), Tone::Faint)]
        } else {
            std::iter::once(heading(words::background_apps()))
                .chain(behind)
                .collect()
        };

        let all = in_progress.into_iter().chain(background).collect();

        Leaf {
            view: Element::stacked(vec![Element::around(
                AROUND,
                AROUND,
                Element::no_taller_than(TALLEST_LIST, NAME, Element::stacked(all)),
            )]),
            wide: WIDE,
            tallest: TALLEST,
        }
    }

    fn row_of_an_emblem(&self, emblem: &Emblem, picture: Option<Picture>) -> Element<Message> {
        let picture = drawing_of(emblem)
            .and_then(|drawing| self.faces.as_ref()?.drawn(&drawing))
            .or(picture);
        let lead = picture.map_or(Mark::IconIn(Icon::Window, SIDE), |picture| {
            Mark::Picture(picture, SIDE)
        });
        let press = Message::Emblem(emblems::Asked::Press(emblem.key.clone()));

        Quick::Row(Row {
            lead: Some(lead),
            about: emblem.says.clone(),
            end: back_on_the_taskbar(&emblem.id),
            means: (!emblem.is_a_menu).then_some(press),
            menu: Some(self.shelf.menu_at(emblem, self.taskbar())),
            ..Row::of(Icon::Window, &emblem.called)
        })
        .into()
    }

    fn row_of_our_own(&self, own: OwnSign) -> Option<Element<Message>> {
        let quickly = |sign: Option<(Sign<Message>, String)>| {
            sign.map(|(sign, told)| (sign.icon, told, Message::Raise(quick::NAME)))
        };
        let status =
            |icon: Icon, name: &str| Some((icon, name.to_owned(), Message::Raise(quick::NAME)));

        let (icon, name, means) = match own {
            OwnSign::Clipboard => Some((
                Icon::Paste,
                words::part_clipboard().to_owned(),
                Message::ShowWhatWasCopied,
            )),

            OwnSign::Drives => Some((
                Icon::Usb,
                self.plugged.first_called()?,
                Message::Raise(plugged::NAME),
            )),

            OwnSign::Music => self.quick.in_the_bar(&self.playing).map(|playing| {
                (
                    Icon::Music,
                    playing.title.clone(),
                    Message::Raise(quick::NAME),
                )
            }),

            OwnSign::Microphone => quickly(self.status.sign_of_the_listener()),

            OwnSign::LitScreen => self
                .what_keeps_the_screens_lit()
                .map(|(sign, told)| (sign.icon, told, Message::OpenTheSettings(Page::Rest.id()))),

            OwnSign::Bluetooth => status(Icon::Bluetooth, common::bluetooth()),
            OwnSign::Network => status(Icon::Strong, common::network()),
            OwnSign::Sound => status(Icon::Loud, common::sound()),
            OwnSign::Power => status(Icon::Full, words::panel_icon_power()),

            OwnSign::Notifications => Some((
                Icon::Bell,
                common::notifications().to_owned(),
                Message::Raise(crate::missed::NAME),
            )),
        }?;
        let about = if own == OwnSign::Clipboard {
            words::keys_of_the_clipboard().to_owned()
        } else {
            String::new()
        };

        Some(
            Quick::Row(Row {
                lead: Some(Mark::IconIn(icon, SIDE)),
                about,
                end: back_on_the_taskbar(own.id()),
                means: Some(means),
                menu: Some(self.menu_of_our_own(own)),
                ..Row::of(icon, name)
            })
            .into(),
        )
    }

    fn menu_of_our_own(&self, own: OwnSign) -> Menus<Message> {
        let part = match own {
            OwnSign::Clipboard => Part::Clipboard,
            OwnSign::Music => Part::Player,
            OwnSign::Notifications => Part::Time,
            OwnSign::Drives => Part::Signs,
            _ => Part::Status,
        };

        Rc::new(move || {
            vec![vec![
                moved_by_its_menu(own.id(), Shows::BehindTheArrow),
                settings_of_an_item(part),
            ]]
        })
    }
}

fn back_on_the_taskbar(id: &str) -> RowEnd<Message> {
    if id.is_empty() {
        return RowEnd::Nothing;
    }

    RowEnd::Act {
        icon: Icon::Pin,
        told: words::show_an_icon_on_the_taskbar().to_owned(),
        means: Message::ShowAnIcon(id.to_owned(), Shows::Always),
    }
}
