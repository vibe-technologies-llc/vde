use vde_toolkit::{
    Element, Setting,
    sheet::{Body, Group, Lies, Row},
    widgets::Number,
};
use vde_work::name_of;

use super::parts::View;
use crate::{
    app::{FetchApp, Limited, Message, Place},
    words,
};

pub fn settings(app: &FetchApp) -> View {
    let prefs = &app.prefs;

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
                    &prefs.folder().display().to_string(),
                    Setting::Press {
                        text: name_of(&prefs.folder()),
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

        rows.sheet.groups.extend([saves, network]);
        rows.sheet.groups.push(Group {
            name: words::text().to_owned(),
            body: Body::Rows(vec![rows.font(), rows.text_size()]),
            lies: Lies::Ruled,
        });
    })
}

fn a_row(name: &str, about: &str, control: Setting<Message>) -> Row<Message> {
    Row::of(name, about, Element::setting(name, about, control, None))
}
