use std::{collections::BTreeMap, error::Error as _};

use vde_config::{
    ADMINISTRATORS_FILE, Administrator, Kind, Offered, PROTOCOLS, Power, Protocol, Settings,
    Strangers, without_effect,
};
use vde_programs::Entry;
use vde_toolkit::{Element, Setting, Tone};

use crate::{
    Message, SettingsApp,
    faces::Faces,
    sheet::{Change, Row, Sheet},
    words,
};

#[derive(Debug, PartialEq, Eq)]
struct Choosable {
    chosen: Offered,
    options: Vec<Offered>,
    is_bounded: bool,
}

fn named(offered: Offered) -> &'static str {
    match offered {
        Offered::Everybody => words::offered_everybody(),
        Offered::OutsideSandboxes => words::offered_outside_sandboxes(),
        Offered::Nobody => words::offered_nobody(),
    }
}

fn choosable(
    protocol: &Protocol,
    person: &BTreeMap<String, Offered>,
    administrator: &Administrator,
) -> Choosable {
    let usual = protocol.usually_offered();
    let bound = usual.max(administrator.offered(protocol));
    let said = person.get(protocol.interface).copied().unwrap_or_default();

    Choosable {
        chosen: said.max(bound),
        options: protocol
            .choices()
            .iter()
            .copied()
            .filter(|offered| *offered >= bound)
            .collect(),
        is_bounded: bound > usual,
    }
}

fn saying(protocol: &'static Protocol, offered: Offered) -> Change {
    Change::by(move |settings: &mut Settings| {
        if offered == protocol.usually_offered() {
            settings.protocols.remove(protocol.interface);
        } else {
            settings
                .protocols
                .insert(protocol.interface.to_owned(), offered);
        }
    })
}

fn row(
    protocol: &'static Protocol,
    person: &BTreeMap<String, Offered>,
    administrator: &Administrator,
) -> Row {
    let Choosable {
        chosen,
        options,
        is_bounded,
    } = choosable(protocol, person, administrator);

    let bound_by = match (is_bounded, options.len() > 1) {
        (false, _) => None,
        (true, true) => Some(words::security_limited_by_admin()),
        (true, false) => Some(words::security_set_by_admin()),
    };
    let about = bound_by.map_or_else(
        || protocol.interface.to_owned(),
        |by| format!("{by} \u{b7} {}", protocol.interface),
    );
    let is_said = person.contains_key(protocol.interface) && options.len() > 1;
    let undo = is_said.then(|| saying(protocol, protocol.usually_offered()).into());
    let control = if options.len() > 1 {
        Setting::Choice {
            chosen: options.iter().position(|offered| *offered == chosen),
            options: options
                .iter()
                .map(|&offered| (named(offered).to_owned(), saying(protocol, offered).into()))
                .collect(),
        }
    } else {
        Setting::Told(named(chosen).to_owned())
    };

    let sought = format!("{about} {}", protocol.about());
    let element = Element::setting(protocol.name(), about, control, undo).told(protocol.about());

    Row::of(protocol.name(), &sought, element)
}

fn rows(kind: Kind, person: &BTreeMap<String, Offered>, administrator: &Administrator) -> Vec<Row> {
    PROTOCOLS
        .iter()
        .filter(|protocol| protocol.kind == kind)
        .map(|protocol| row(protocol, person, administrator))
        .collect()
}

fn told(text: impl Into<String>) -> Element<Message> {
    Element::prose(text, Tone::Faint)
}

fn allowed_or_not(may: bool, says: impl Fn(bool) -> Change) -> Setting<Message> {
    Setting::Choice {
        chosen: Some(usize::from(!may)),
        options: vec![
            (words::security_allowed().to_owned(), says(true).into()),
            (words::security_not_allowed().to_owned(), says(false).into()),
        ],
    }
}

fn what_each_may(
    sheet: &mut Sheet,
    administrator: &Administrator,
    programs: &[Entry],
    faces: &Faces,
) -> Vec<Row> {
    let powers = sheet.now(|settings| &mut settings.powers);
    let says_of_others = |unknown: Strangers| {
        Change::by(move |settings: &mut Settings| settings.powers.unknown = unknown)
    };
    let choices = [
        (words::security_allowed(), Strangers::Allowed),
        (words::security_ask_me(), Strangers::Asked),
        (words::security_not_allowed(), Strangers::Refused),
    ];
    let about = match powers.unknown {
        Strangers::Allowed => words::security_other_programs_allowed(),
        Strangers::Asked => words::security_other_programs_asked(),
        Strangers::Refused => words::security_other_programs_refused(),
    };

    let others = Element::setting(
        words::security_other_programs(),
        about,
        Setting::Choice {
            chosen: choices
                .iter()
                .position(|(_, unknown)| *unknown == powers.unknown),
            options: choices
                .iter()
                .map(|&(name, unknown)| (name.to_owned(), says_of_others(unknown).into()))
                .collect(),
        },
        (powers.unknown != Strangers::Refused).then(|| says_of_others(Strangers::Refused).into()),
    );
    let others = Row::of(words::security_other_programs(), about, others);
    let named = powers.programs.into_iter().flat_map(|(program, said)| {
        let (entry, name) = vde_programs::kept_by(programs, &program);
        let name = name.unwrap_or_else(|| program.clone());

        said.into_iter()
            .map(|(power, may)| {
                let is_forbidden = administrator.forbids(power);
                let about = format!("{} \u{b7} {program}", power.name());

                let about = if is_forbidden {
                    format!("{} \u{b7} {about}", words::security_set_by_admin())
                } else {
                    about
                };
                let control = if is_forbidden {
                    Setting::Told(words::security_not_allowed().to_owned())
                } else {
                    allowed_or_not(may, |may| saying_of(&program, power, Some(may)))
                };

                let element = Element::setting(
                    &name,
                    &about,
                    control,
                    Some(saying_of(&program, power, None).into()),
                );

                Row::of(&name, &about, faces.beside(entry, element))
            })
            .collect::<Vec<_>>()
    });

    std::iter::once(others).chain(named).collect()
}

fn saying_of(program: &str, power: Power, may: Option<bool>) -> Change {
    let program = program.to_owned();

    Change::by(move |settings: &mut Settings| match may {
        Some(may) => settings.powers.say(&program, power, may),
        None => settings.powers.forget(&program, power),
    })
}

fn who_may_see(sheet: &mut Sheet, programs: &[Entry], faces: &Faces) -> Vec<Row> {
    let asks = sheet.switch(
        words::security_ask_before(),
        words::security_ask_before_about(),
        |settings| &mut settings.captures.asks,
    );
    let known = sheet.now(|settings| &mut settings.captures.programs);
    let answered = known.into_iter().map(|(program, may)| {
        let (entry, name) = vde_programs::kept_by(programs, &program);
        let name = name.unwrap_or_else(|| program.clone());
        let says = |may: bool| {
            let program = program.clone();

            Change::by(move |settings: &mut Settings| {
                settings.captures.programs.insert(program.clone(), may);
            })
        };
        let forgets = {
            let program = program.clone();

            Change::by(move |settings: &mut Settings| {
                settings.captures.programs.remove(&program);
            })
        };

        let row = Element::setting(
            &name,
            &program,
            allowed_or_not(may, says),
            Some(forgets.into()),
        );

        Row::of(&name, &program, faces.beside(entry, row))
    });

    std::iter::once(asks).chain(answered).collect()
}

fn who_may_control(sheet: &mut Sheet, programs: &[Entry], faces: &Faces) -> Vec<Row> {
    let known = sheet.now(|settings| &mut settings.remote_control.programs);

    known
        .into_iter()
        .map(|(program, may_control)| {
            let (entry, name) = vde_programs::kept_by(programs, &program);
            let name = name.unwrap_or_else(|| program.clone());
            let may = if may_control {
                words::security_controls_unasked()
            } else {
                words::security_sees_unasked()
            };
            let forgets = {
                let program = program.clone();

                Change::by(move |settings: &mut Settings| {
                    settings.remote_control.programs.remove(&program);
                })
            };

            let row = Element::setting(
                &name,
                &program,
                Setting::Told(may.to_owned()),
                Some(forgets.into()),
            );

            Row::of(&name, &program, faces.beside(entry, row))
        })
        .collect()
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    fill_with(
        sheet,
        &app.administrator,
        &app.shortcuts.programs,
        &app.faces,
    );
}

fn fill_with(sheet: &mut Sheet, administrator: &Administrator, programs: &[Entry], faces: &Faces) {
    let person = sheet.now(|settings| &mut settings.protocols);
    let without: Vec<&str> = without_effect(&person)
        .map(|(interface, _)| interface)
        .collect();

    sheet.free("", told(words::security_no_wall()));

    if let Administrator::Unusable(unusable) = administrator {
        let cause = unusable
            .source()
            .map_or_else(String::new, |source| format!(": {source}"));
        let why = format!("{unusable}{cause}");

        sheet.free(
            "",
            told(words::security_admin_unusable(ADMINISTRATORS_FILE, why)),
        );
    }

    if !without.is_empty() {
        sheet.free("", told(words::security_without_effect(without.join(", "))));
    }

    let who_may_see = who_may_see(sheet, programs, faces);

    sheet.group(words::security_seeing(), who_may_see);

    let who_may_control = who_may_control(sheet, programs, faces);

    if !who_may_control.is_empty() {
        sheet.group(words::security_controlling(), who_may_control);
    }

    let what_each_may = what_each_may(sheet, administrator, programs, faces);

    sheet.group(words::security_what_each_may(), what_each_may);
    sheet.group(
        words::security_powers(),
        rows(Kind::Power, &person, administrator),
    );
    sheet.free(
        words::security_everything_else(),
        told(words::security_from_now_on()),
    );
    sheet.group("", rows(Kind::Harmless, &person, administrator));
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        env, fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
        process,
    };

    use vde_config::{
        Administrator, Kind, Offered, PROTOCOLS, Power, Protocol, Settings, Strangers,
    };
    use vde_toolkit::{Element, Setting};

    use super::{
        Choosable, Faces, choosable, fill_with, saying, saying_of, what_each_may, who_may_control,
        who_may_see,
    };
    use crate::{
        Message,
        sheet::{Body, Sheet},
    };

    fn protocol(interface: &str) -> &'static Protocol {
        Protocol::named(interface).unwrap()
    }

    fn ruled(interface: &str, offered: Offered) -> Administrator {
        Administrator::Ruled(BTreeMap::from([(interface.to_owned(), offered)]))
    }

    fn broken() -> Administrator {
        let path = env::temp_dir().join(format!("vde-settings-rules-{}", process::id()));

        fs::write(&path, "[protocols\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        let owner = fs::metadata(&path).unwrap().uid();
        let read = Administrator::read_at(&path, owner);

        fs::remove_file(path).unwrap();
        read
    }

    #[test]
    fn what_may_be_chosen_is_what_the_administrator_leaves() {
        const CLIPBOARD: &str = "ext_data_control_manager_v1";
        const SCALES: &str = "wp_viewporter";

        let nothing = BTreeMap::new();
        let person = BTreeMap::from([(SCALES.to_owned(), Offered::Nobody)]);
        let choose = |interface, person, administrator: &Administrator| {
            choosable(protocol(interface), person, administrator)
        };
        let all = [
            Offered::Everybody,
            Offered::OutsideSandboxes,
            Offered::Nobody,
        ];

        assert_eq!(
            choose(CLIPBOARD, &nothing, &Administrator::Silent),
            Choosable {
                chosen: Offered::OutsideSandboxes,
                options: all[1..].to_vec(),
                is_bounded: false,
            }
        );
        assert_eq!(
            choose(SCALES, &person, &Administrator::Silent),
            Choosable {
                chosen: Offered::Nobody,
                options: all.to_vec(),
                is_bounded: false,
            }
        );
        assert_eq!(
            choose(SCALES, &nothing, &ruled(SCALES, Offered::OutsideSandboxes)),
            Choosable {
                chosen: Offered::OutsideSandboxes,
                options: all[1..].to_vec(),
                is_bounded: true,
            }
        );

        for decided in [ruled(CLIPBOARD, Offered::Nobody), broken()] {
            assert_eq!(
                choose(CLIPBOARD, &nothing, &decided),
                Choosable {
                    chosen: Offered::Nobody,
                    options: vec![Offered::Nobody],
                    is_bounded: true,
                }
            );
        }

        assert_eq!(choose(SCALES, &nothing, &broken()).options, all.to_vec());
    }

    #[test]
    fn what_is_chosen_is_written_and_the_usual_is_left_unwritten() {
        let layers = protocol("zwlr_layer_shell_v1");
        let mut settings = Settings::default();

        saying(layers, Offered::Nobody).make(&mut settings);

        assert_eq!(
            settings.protocols,
            BTreeMap::from([(layers.interface.to_owned(), Offered::Nobody)])
        );

        saying(layers, Offered::OutsideSandboxes).make(&mut settings);

        assert!(settings.protocols.is_empty());
    }

    fn said(sheet: &Sheet) -> String {
        sheet
            .groups
            .iter()
            .filter_map(|group| match &group.body {
                Body::Free(element) => match element.as_ref() {
                    Element::Prose(text) => Some(text.text.as_str()),
                    _ => None,
                },
                Body::Rows(_) => None,
            })
            .collect()
    }

    fn control_of<'a>(sheet: &'a Sheet, interface: &str) -> &'a Setting<Message> {
        let sought = [interface.to_owned()];

        sheet
            .groups
            .iter()
            .find_map(|group| match &group.body {
                Body::Rows(rows) => rows.iter().find(|row| row.is_about(&sought)),
                Body::Free(_) => None,
            })
            .and_then(|row| match &row.element {
                Element::Told(_, inner) => match inner.as_ref() {
                    Element::Setting { control, .. } => Some(control),
                    _ => None,
                },
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn the_page_says_what_it_cannot_do_and_shows_what_the_administrator_decided() {
        const NO_WALL: &str = "A program without a sandbox runs as you.";
        const FROM_NOW_ON: &str = "programs that ask from now on";
        const NOT_BELIEVED: &str = "cannot be believed, so every power is kept from programs";
        const LAYERS: &str = "zwlr_layer_shell_v1";

        let mut settings = Settings::default();

        settings
            .protocols
            .insert("zwp_of_no_kind_v1".to_owned(), Offered::Nobody);

        let mut decided = Sheet::of(&settings);
        let mut mistrusted = Sheet::of(&Settings::default());

        fill_with(
            &mut decided,
            &ruled(LAYERS, Offered::Nobody),
            &[],
            &Faces::default(),
        );
        fill_with(&mut mistrusted, &broken(), &[], &Faces::default());

        assert!(said(&decided).contains(NO_WALL));
        assert!(said(&decided).contains(FROM_NOW_ON));
        assert!(said(&decided).contains("without effect: zwp_of_no_kind_v1"));
        assert!(!said(&decided).contains(NOT_BELIEVED));
        assert!(said(&mistrusted).contains(NOT_BELIEVED));

        assert!(matches!(
            control_of(&decided, LAYERS),
            Setting::Told(chosen) if chosen == "Nobody"
        ));
        assert!(matches!(
            control_of(&decided, "ext_data_control_manager_v1"),
            Setting::Choice { options, chosen: Some(0) } if options.len() == 2
        ));
    }

    #[test]
    fn powers_come_first_and_what_cannot_be_done_without_is_not_listed() {
        let mut sheet = Sheet::of(&Settings::default());

        fill_with(&mut sheet, &Administrator::Silent, &[], &Faces::default());

        let listed: Vec<_> = sheet
            .groups
            .iter()
            .filter_map(|group| match &group.body {
                Body::Rows(rows) => Some(rows),
                Body::Free(_) => None,
            })
            .collect();
        let [_, _, powers, others] = listed.as_slice() else {
            panic!("{} groups of rows", listed.len());
        };

        for wanted in &PROTOCOLS {
            let interface = [wanted.interface.to_owned()];
            let is_in = |rows: &[super::Row]| rows.iter().any(|row| row.is_about(&interface));

            assert_eq!(
                is_in(powers),
                wanted.kind == Kind::Power,
                "{}",
                wanted.name()
            );
            assert_eq!(
                is_in(others),
                wanted.kind == Kind::Harmless,
                "{}",
                wanted.name()
            );
        }
    }

    #[test]
    fn a_program_that_was_answered_for_is_shown_and_can_be_forgotten() {
        const FILMS: &str = "/usr/bin/films";

        let mut settings = Settings::default();

        settings.captures.programs.insert(FILMS.to_owned(), false);

        let mut sheet = Sheet::of(&settings);

        let rows = who_may_see(&mut sheet, &[], &Faces::default());

        assert_eq!(rows.len(), 2);
        assert!(rows[1].is_about(&["films".to_owned()]));
    }

    #[test]
    fn a_program_that_may_control_unasked_is_shown_and_none_is_listed_without_one() {
        const HELPER: &str = "org.example.Helper";

        let mut settings = Settings::default();

        assert!(who_may_control(&mut Sheet::of(&settings), &[], &Faces::default()).is_empty());

        settings
            .remote_control
            .programs
            .insert(HELPER.to_owned(), true);

        let rows = who_may_control(&mut Sheet::of(&settings), &[], &Faces::default());

        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_about(&["helper".to_owned()]));
    }

    #[test]
    fn what_is_said_of_other_programs_is_one_of_three() {
        let mut settings = Settings::default();

        settings.powers.unknown = Strangers::Asked;

        let rows = what_each_may(
            &mut Sheet::of(&settings),
            &Administrator::Silent,
            &[],
            &Faces::default(),
        );

        assert!(matches!(
            &rows[0].element,
            Element::Setting {
                control: Setting::Choice { chosen: Some(1), options },
                undo: Some(_),
                ..
            } if options.len() == 3
        ));
    }

    #[test]
    fn each_power_of_a_program_is_listed_and_can_be_changed_or_forgotten() {
        const BAR: &str = "/usr/bin/bar";

        let mut settings = Settings::default();

        saying_of(BAR, Power::Overlay, Some(false)).make(&mut settings);
        saying_of(BAR, Power::Desktops, Some(true)).make(&mut settings);

        let rows = what_each_may(
            &mut Sheet::of(&settings),
            &ruled("ext_workspace_manager_v1", Offered::Nobody),
            &[],
            &Faces::default(),
        );

        assert_eq!(rows.len(), 3);
        assert!(rows[1].is_about(&["set by".to_owned()]));
        assert!(!rows[2].is_about(&["set by".to_owned()]));
        assert!(rows[1].is_about(&["bar".to_owned(), "desktops".to_owned()]));
        assert!(rows[2].is_about(&["bar".to_owned(), "lie over".to_owned()]));

        saying_of(BAR, Power::Overlay, None).make(&mut settings);
        saying_of(BAR, Power::Desktops, None).make(&mut settings);

        assert_eq!(settings, Settings::default());
    }
}
