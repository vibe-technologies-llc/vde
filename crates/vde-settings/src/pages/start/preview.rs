use std::rc::Rc;

use jiff::ZonedDateTime;
use vde_config::{Part, StartPart, StartStands};
use vde_start::{App, Chosen, File, Hand, Item, Menu};
use vde_toolkit::{
    BarButton, Element, Leads, LeafOfAModel, Model,
    launched::{Launched, StandsAt},
    widgets::Icon,
};
use vde_words::common;

use super::arranging::Asked;
use crate::{Message, SettingsApp, pages::panel, words};

pub fn view(app: &SettingsApp) -> Element<Message> {
    let arranging = &app.start_menu;
    let start = arranging.shown(&app.settings.start);
    let all: Vec<App> = app
        .shortcuts
        .programs
        .iter()
        .map(|program| App {
            id: program.id.clone(),
            name: program.name.clone(),
            picture: app.faces.of(Some(program)),
        })
        .collect();

    let pinned: Vec<App> = start
        .pinned
        .iter()
        .filter_map(|id| all.iter().find(|known| known.id == *id).cloned())
        .collect();
    let most_used = if start.parts.contains(&StartPart::MostUsed) {
        all.iter()
            .filter(|known| !start.pinned.contains(&known.id))
            .take(start.most_used as usize)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let files = files(app);

    let menu = Menu {
        start,
        page: arranging.page(start),
        pinned,
        most_used,
        all: all.into(),
        files: &files,
        share: 1.0,
        can_leave: true,
        search: Launched::Field(Icon::Search, common::search().to_owned()).into(),
        power: power(),
        hands: hands(arranging.chosen.clone()),
    };
    Model {
        leaf: Some(LeafOfAModel {
            view: menu.view(),
            wide: vde_start::width_of(start),
            tall: start.size().1 as f32,
            stands: match start.stands {
                StartStands::Button => StandsAt::ItsButton,
                StartStands::Start => StandsAt::TheStart,
                StartStands::Middle => StandsAt::TheMiddle,
                StartStands::End => StandsAt::TheEnd,
            },
            button: Some(vde_taskbar::Chosen::Item(Part::Start).to_string()),
        }),
        ..panel::Preview::of(app, ZonedDateTime::now()).model()
    }
    .into()
}

fn hands(chosen: Option<Chosen>) -> vde_start::Hands<Message> {
    Rc::new(move |item| {
        let Item::Of(what) = item else {
            return Hand::default();
        };
        let carried = what.clone();

        Hand {
            means: Some(Message::StartMenu(Asked::Choose(what.clone()))),
            menu: None,
            carried: Some(Rc::new(move |shuffle| {
                Message::StartMenu(Asked::Carried(carried.clone(), shuffle))
            })),
            is_chosen: chosen.as_ref() == Some(what),
        }
    })
}

fn power() -> Element<Message> {
    Element::BarButton(BarButton {
        icon: Some(Icon::Power),
        swatch: None,
        text: String::new(),
        is_chosen: false,
        is_main: false,
        is_small: false,
        leads: Leads::Nowhere,
        means: Some(Message::StartMenu(Asked::Choose(Chosen::Button(
            vde_config::StartButton::Power,
        )))),
        menu: None,
    })
    .told(words::start_power_stays())
}

fn files(app: &SettingsApp) -> Vec<File> {
    [
        (words::start_sample_programme(), "x-office-document"),
        (words::start_sample_poster(), "image-x-generic"),
        (words::start_sample_budget(), "x-office-spreadsheet"),
        (words::start_sample_map(), "application-pdf"),
        (words::start_sample_speech(), "x-office-document"),
        (words::start_sample_draft(), "image-x-generic"),
    ]
    .map(|(name, icon)| File {
        name: name.to_owned(),
        day: common::today().to_owned(),
        about: String::new(),
        told: String::new(),
        picture: app.faces.named(icon),
    })
    .into()
}
