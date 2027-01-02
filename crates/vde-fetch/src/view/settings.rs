use std::path::{Path, PathBuf};

use vde_toolkit::{
    Before, Element, Setting, Typing,
    sheet::{Body, Group, Lies, Row},
    widgets::{Icon, Number},
};
use vde_work::name_of;

use super::parts::View;
use crate::{
    app::{FetchApp, Limited, Message, Place},
    behind::Listening,
    kinds::Sort,
    words,
};

pub fn settings(app: &FetchApp) -> View {
    let prefs = &app.prefs;
    let usual = prefs.folder();

    let switch = |name: &str, about: &str, is_on, turned| {
        a_row(name, about, Setting::Switch { is_on, turned })
    };
    let by_server = prefs.limits.by_server;

    app.own.view(words::app_name(), |rows| {
        let offers = rows.sheet.switch(
            words::offer_copied_links(),
            words::offer_copied_links_about(),
            |settings| &mut settings.clipboard.offers_downloads,
        );
        let saves = Group {
            name: words::app_name().to_owned(),
            body: Body::Rows(vec![
                a_row(
                    words::save_to(),
                    &usual.display().to_string(),
                    Setting::Press {
                        text: name_of(&usual),
                        means: Some(Message::ChoosesTheUsualFolder),
                    },
                ),
                switch(
                    words::begin_at_once(),
                    words::begin_at_once_about(),
                    prefs.begins_at_once,
                    Message::TogglesBeginning,
                ),
                switch(
                    words::stay_awake(),
                    words::stay_awake_about(),
                    prefs.stays_awake,
                    Message::TogglesStayingAwake,
                ),
                switch(
                    words::notify_when_done(),
                    words::notify_when_done_about(),
                    prefs.notifies,
                    Message::TogglesNotices,
                ),
                offers,
            ]),
            lies: Lies::Ruled,
        };
        let network = Group {
            name: vde_words::common::network().to_owned(),
            body: Body::Rows(vec![
                a_row(
                    words::connections_by_server(),
                    words::connections_by_server_about(),
                    Setting::Slider {
                        of: String::new(),
                        number: Number {
                            value: f64::from(by_server),
                            least: 1.0,
                            most: 16.0,
                            step: 1.0,
                            unit: "",
                            is_whole: true,
                            is_slid: true,
                            is_said_at_the_end: false,
                        },
                        slid: std::rc::Rc::new(|value| {
                            Message::Limits(Limited::ByServer(value as u32))
                        }),
                    },
                ),
                a_row(
                    words::speed_limits(),
                    words::speed_limits_about(),
                    Setting::Press {
                        text: vde_words::common::open().to_owned(),
                        means: Some(Message::Goes(Place::Limits)),
                    },
                ),
            ]),
            lies: Lies::Ruled,
        };

        let folders = Group {
            name: words::folders_by_kind().to_owned(),
            body: Body::Rows(
                Sort::ALL
                    .into_iter()
                    .map(|sort| of_kind(app, sort, &usual))
                    .collect(),
            ),
            lies: Lies::Ruled,
        };

        let others = Group {
            name: words::other_programs().to_owned(),
            body: Body::Rows(other_programs(app)),
            lies: Lies::Ruled,
        };

        rows.sheet.groups.extend([saves, folders, network, others]);
        rows.sheet.groups.push(Group {
            name: words::text().to_owned(),
            body: Body::Rows(vec![rows.font(), rows.text_size()]),
            lies: Lies::Ruled,
        });
    })
}

fn other_programs(app: &FetchApp) -> Vec<Row<Message>> {
    let wanted = app.prefs.other_programs;
    let listening = app.behind.listening();
    let about = match listening {
        Listening::Off => words::let_programs_add_about().to_owned(),
        Listening::On(port) => words::listening_on(port.to_string()),
        Listening::PortTaken(port) => words::port_taken(port.to_string()),
        Listening::Failed => words::cannot_listen().to_owned(),
    };

    let mut rows = vec![a_row(
        words::let_programs_add(),
        &about,
        Setting::Switch {
            is_on: wanted.may_add,
            turned: Message::TogglesOtherPrograms,
        },
    )];

    if !wanted.may_add {
        return rows;
    }

    let port = wanted.port.to_string();
    let typed = app.port_typed.clone().unwrap_or_else(|| port.clone());

    let about_the_port = if typed == port {
        words::port_about()
    } else {
        words::port_enter()
    };

    rows.push(a_row(
        words::port(),
        about_the_port,
        Setting::Typed(Typing {
            key: "port".to_owned(),
            text: typed,
            unless_typed: String::new(),
            icon: None,
            takes_the_keys: false,
            is_wide: false,
            selects: None,
            typed: std::rc::Rc::new(Message::PortTyped),
            entered: Some(Message::UsesThePort),
        }),
    ));

    if app.behind.secret().is_some() {
        rows.push(a_row(
            words::secret(),
            words::secret_about(),
            Setting::Press {
                text: vde_words::common::copy().to_owned(),
                means: Some(Message::CopiesTheSecret),
            },
        ));
        rows.push(a_row(
            words::new_secret(),
            words::new_secret_about(),
            Setting::Press {
                text: words::make_new().to_owned(),
                means: Some(Message::MakesANewSecret),
            },
        ));
    }

    rows
}

fn of_kind(app: &FetchApp, sort: Sort, usual: &Path) -> Row<Message> {
    let chosen = app.prefs.folders.get(&sort);
    let about = chosen.map_or_else(
        || words::usual_folder().to_owned(),
        |folder| folder.display().to_string(),
    );
    let control = Setting::Press {
        text: name_of(chosen.map_or(usual, PathBuf::as_path)),
        means: Some(Message::ChoosesTheFolderOf(sort)),
    };

    let element = match chosen {
        Some(_) => Element::setting_after(
            Before {
                icon: Icon::Undo,
                told: words::use_the_usual_folder().to_owned(),
                means: Message::UsualFolderFor(sort),
            },
            sort.name(),
            about.clone(),
            control,
        ),
        None => Element::setting(sort.name(), about.clone(), control, None),
    };

    Row::of(sort.name(), &about, element)
}

fn a_row(name: &str, about: &str, control: Setting<Message>) -> Row<Message> {
    Row::of(name, about, Element::setting(name, about, control, None))
}
