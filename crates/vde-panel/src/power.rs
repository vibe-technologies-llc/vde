use vde_connections::framed;
use vde_status::{Battery, Power, PowerProfiles};
use vde_toolkit::{
    Beside, Element, Quick, Row, RowEnd, Text, Title, Tone,
    widgets::{Icon, Size},
};

use crate::{Message, words};

pub fn page(
    battery: Option<Battery>,
    profiles: Option<&PowerProfiles>,
    back: Message,
    settings: Message,
) -> Element<Message> {
    let title = Title {
        name: words::power().to_owned(),
        back: Some(back),
        turned: None,
        working: None,
    };
    let mut parts = vec![Quick::Title(title).into()];

    if let Some(battery) = battery {
        parts.push(Element::around(8.0, 0.0, charge(battery)));
    }

    if let Some(profiles) = profiles.filter(|profiles| !profiles.offered.is_empty()) {
        parts.push(Quick::Heading(words::power_profile().to_owned(), Beside::Nothing).into());
        parts.extend(profiles.offered.iter().map(|profile| {
            let is_chosen = *profile == profiles.active;
            let (icon, about) = looks_of(profile);

            Quick::Row(Row {
                about: about.to_owned(),
                end: if is_chosen {
                    RowEnd::Icon(Icon::Check)
                } else {
                    RowEnd::Nothing
                },
                is_chosen,
                means: Some(Message::ChooseProfile(profile.clone())),
                ..Row::of(icon, PowerProfiles::label_of(profile))
            })
            .into()
        }));
    }

    framed(parts, words::power_settings(), settings)
}

fn charge(battery: Battery) -> Element<Message> {
    let share = Element::Text(Text {
        text: percent(battery.share),
        size: Size::Large,
        tone: Tone::Plain,
        is_bold: true,
    });
    let lasts = lasting(battery).map(|lasting| match battery.power {
        Power::Drains => words::time_left(lasting),
        Power::Fills | Power::Rests => lasting,
    });
    let beside = Element::Text(Text {
        text: lasts.unwrap_or_default(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });

    Element::close(vec![
        Element::row(vec![share, Element::Spread, beside]),
        Element::Progress(battery.share),
    ])
}

fn looks_of(profile: &str) -> (Icon, &'static str) {
    match profile {
        "power-saver" => (Icon::Leaf, words::longer_on_battery()),
        "performance" => (Icon::Gauge, words::faster_warmer()),
        "balanced" => (Icon::Scales, words::as_usual()),
        _ => (Icon::Power, ""),
    }
}

fn percent(share: f32) -> String {
    words::share(format!("{:.0}", share * 100.0))
}

fn lasting(battery: Battery) -> Option<String> {
    const MINUTE: u64 = 60;

    let minutes = battery.lasts?.as_secs() / MINUTE;
    let (hours, minutes) = (minutes / MINUTE, minutes % MINUTE);

    let lasting = if hours == 0 {
        words::minutes(minutes)
    } else {
        words::hours_minutes(hours, minutes)
    };

    Some(match battery.power {
        Power::Fills => words::full_in(lasting),
        Power::Drains | Power::Rests => lasting,
    })
}

pub fn told_in_the_foot(battery: Battery) -> String {
    let share = percent(battery.share);

    match (battery.power, lasting(battery)) {
        (Power::Rests, _) | (Power::Drains, None) => share,
        (Power::Fills, None) => words::share_charging(share),
        (_, Some(lasting)) => format!("{share} · {lasting}"),
    }
}

pub fn sign_in_the_foot(battery: Battery) -> (Icon, Tone) {
    const LOW: f32 = 0.1;

    match battery.power {
        Power::Fills => (Icon::Charging, Tone::Plain),
        Power::Drains if battery.share <= LOW => (Icon::BatteryWarning, Tone::Danger),
        Power::Drains | Power::Rests => (Icon::of_a_charge(battery.share), Tone::Plain),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_status::{Battery, Power};
    use vde_toolkit::{Tone, widgets::Icon};

    use super::{sign_in_the_foot, told_in_the_foot};

    #[test]
    fn the_foot_tells_the_charge_and_how_long_it_lasts() {
        let battery = |share, power, minutes: Option<u64>| Battery {
            share,
            power,
            lasts: minutes.map(|minutes| Duration::from_secs(minutes * 60)),
        };

        assert_eq!(
            told_in_the_foot(battery(0.68, Power::Drains, Some(220))),
            "68 % · 3 h 40 min"
        );
        assert_eq!(
            told_in_the_foot(battery(0.08, Power::Drains, Some(14))),
            "8 % · 14 min"
        );
        assert_eq!(
            told_in_the_foot(battery(0.5, Power::Fills, Some(40))),
            "50 % · full in 40 min"
        );
        assert_eq!(told_in_the_foot(battery(1.0, Power::Rests, None)), "100 %");
        assert_eq!(
            sign_in_the_foot(battery(0.08, Power::Drains, None)),
            (Icon::BatteryWarning, Tone::Danger)
        );
        assert_eq!(
            sign_in_the_foot(battery(0.08, Power::Fills, None)),
            (Icon::Charging, Tone::Plain)
        );
        assert_eq!(
            sign_in_the_foot(battery(0.2, Power::Rests, None)),
            (Icon::Low, Tone::Plain)
        );
    }
}
