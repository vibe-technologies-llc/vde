use std::{collections::BTreeMap, error::Error as _};

use vde_config::{
    ADMINISTRATORS_FILE, Administrator, Hours, Kind, Notifications, Notifiers, Offered, PROTOCOLS,
    Power, Powers, Protocol, Settings, Strangers, without_effect,
};
use vde_programs::Entry;
use vde_status::{Decision, Permission};
use vde_toolkit::{Element, Offer, Offers, Setting, Tone};

use crate::{
    Message, SettingsApp,
    faces::Faces,
    pages::{
        permitting::{Asked, Nameable, Permitting},
        shortcuts::called,
    },
    sheet::{Change, Row, Sheet},
    words,
};

const SCREEN: &str = "screen";

#[derive(Debug, PartialEq, Eq)]
struct Choosable {
    chosen: Offered,
    options: Vec<Offered>,
    is_bounded: bool,
}

struct Said {
    powers: Powers,
    captures: BTreeMap<String, bool>,
    shortcuts: BTreeMap<String, bool>,
    notifications: Notifications,
    hours: Hours,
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
    said_or_not(Some(may), says)
}

fn said_or_not(may: Option<bool>, says: impl Fn(bool) -> Change) -> Setting<Message> {
    Setting::Choice {
        chosen: may.map(|may| usize::from(!may)),
        options: vec![
            (words::security_allowed().to_owned(), says(true).into()),
            (words::security_not_allowed().to_owned(), says(false).into()),
        ],
    }
}

fn used(of: &Permitting, program: &str, permission: &str, hours: Hours) -> String {
    of.last_used(program, permission, hours)
        .map_or_else(String::new, |used| format!(" \u{b7} {used}"))
}

fn what_others_may(unknown: Strangers) -> Row {
    let says_of_others = |unknown: Strangers| {
        Change::by(move |settings: &mut Settings| settings.powers.unknown = unknown)
    };
    let choices = [
        (words::security_allowed(), Strangers::Allowed),
        (words::security_ask_me(), Strangers::Asked),
        (words::security_not_allowed(), Strangers::Refused),
    ];
    let about = match unknown {
        Strangers::Allowed => words::security_other_programs_allowed(),
        Strangers::Asked => words::security_other_programs_asked(),
        Strangers::Refused => words::security_other_programs_refused(),
    };

    let others = Element::setting(
        words::security_other_programs(),
        about,
        Setting::Choice {
            chosen: choices.iter().position(|(_, choice)| *choice == unknown),
            options: choices
                .iter()
                .map(|&(name, choice)| (name.to_owned(), says_of_others(choice).into()))
                .collect(),
        },
        (unknown != Strangers::Refused).then(|| says_of_others(Strangers::Refused).into()),
    );

    Row::of(words::security_other_programs(), about, others)
}

fn choosing(permitting: &Permitting, faces: &Faces) -> Row {
    let all = permitting
        .programs
        .iter()
        .map(|program| Offer {
            text: program.entry.name.clone(),
            picture: faces.of(Some(&program.entry)),
            means: Message::Permitting(Asked::Choose(program.key.clone())),
        })
        .collect();
    let chosen = permitting
        .programs
        .iter()
        .position(|program| Some(&program.key) == permitting.chosen.as_ref());
    let about = permitting
        .chosen
        .as_deref()
        .unwrap_or_else(|| words::security_another_program_about());

    let element = Element::setting(
        words::security_another_program(),
        about,
        Setting::Offers(Offers {
            all,
            chosen,
            unless_chosen: words::security_choose().to_owned(),
        }),
        None,
    );

    Row::of(words::security_another_program(), about, element)
}

fn names_heard(chosen: &Entry, programs: &[Entry], notifiers: &Notifiers) -> Vec<String> {
    let others = notifiers
        .all()
        .into_iter()
        .filter(|name| !name.eq_ignore_ascii_case(&chosen.name))
        .filter(|name| called(programs, name).is_some_and(|entry| entry.id == chosen.id));

    std::iter::once(chosen.name.clone()).chain(others).collect()
}

fn notifying(chosen: &Entry, names: Vec<String>, notifications: &Notifications) -> Row {
    let is_silenced = names.iter().any(|name| notifications.is_silenced(name));
    let about = if is_silenced {
        format!(
            "{} \u{b7} {}",
            chosen.name,
            words::notifications_quiet_about()
        )
    } else {
        chosen.name.clone()
    };
    let silences = |is_silenced: bool| {
        let names = names.clone();

        Change::by(move |settings: &mut Settings| {
            for name in &names {
                settings.notifications.silence(name, is_silenced);
            }
        })
    };

    let element = Element::setting(
        words::security_notifications(),
        &about,
        Setting::Switch {
            is_on: !is_silenced,
            turned: silences(!is_silenced).into(),
        },
        is_silenced.then(|| silences(false).into()),
    );

    Row::of(words::security_notifications(), &about, element)
}

fn saying_of_shortcuts(app: &str, may: Option<bool>) -> Change {
    let app = app.to_owned();

    Change::by(move |settings: &mut Settings| match may {
        Some(may) => {
            settings.global_shortcuts.programs.insert(app.clone(), may);
        }

        None => {
            settings.global_shortcuts.programs.remove(&app);
        }
    })
}

fn has_shortcuts(name: &str, about: &str, app: &str, may: Option<bool>) -> Row {
    let element = Element::setting(
        name,
        about,
        said_or_not(may, |may| saying_of_shortcuts(app, Some(may))),
        may.is_some().then(|| saying_of_shortcuts(app, None).into()),
    );

    Row::of(name, about, element)
}

fn of_the_chosen(
    chosen: &Nameable,
    names: Vec<String>,
    said: &Said,
    administrator: &Administrator,
    permitting: &Permitting,
) -> Vec<Row> {
    let Said {
        powers,
        captures,
        shortcuts,
        notifications,
        hours,
    } = said;
    let hours = *hours;
    let program = chosen.key.as_str();
    let name = chosen.entry.name.as_str();

    let may_see = captures.get(program).copied();
    let about = format!("{name}{}", used(permitting, program, SCREEN, hours));

    let sees = Element::setting(
        words::security_see_the_screen(),
        &about,
        said_or_not(may_see, |may| saying_of_the_screen(program, Some(may))),
        may_see
            .is_some()
            .then(|| saying_of_the_screen(program, None).into()),
    );
    let sees = Row::of(words::security_see_the_screen(), &about, sees);

    let each = Power::ALL
        .into_iter()
        .filter(|power| !administrator.forbids(*power))
        .map(|power| {
            let said = powers.said_of(program, power);
            let about = format!("{name}{}", used(permitting, program, power.key(), hours));

            let element = Element::setting(
                power.name(),
                &about,
                said_or_not(said, |may| saying_of(program, power, Some(may))),
                said.is_some()
                    .then(|| saying_of(program, power, None).into()),
            );

            Row::of(power.name(), &about, element)
        });

    let notifies = notifying(&chosen.entry, names, notifications);
    let hears_keys = has_shortcuts(
        words::security_global_shortcuts(),
        name,
        chosen.app(),
        shortcuts.get(chosen.app()).copied(),
    );

    [notifies, sees, hears_keys]
        .into_iter()
        .chain(each)
        .collect()
}

fn what_each_may(
    sheet: &mut Sheet,
    administrator: &Administrator,
    programs: &[Entry],
    faces: &Faces,
    permitting: &Permitting,
    notifiers: &Notifiers,
) -> Vec<Row> {
    let said = Said {
        powers: sheet.now(|settings| &mut settings.powers),
        captures: sheet.now(|settings| &mut settings.captures.programs),
        shortcuts: sheet.now(|settings| &mut settings.global_shortcuts.programs),
        notifications: sheet.now(|settings| &mut settings.notifications),
        hours: sheet.now(|settings| &mut settings.time.hours),
    };
    let chosen = permitting.chosen();
    let first = [
        what_others_may(said.powers.unknown),
        choosing(permitting, faces),
    ];

    let of_the_chosen = chosen.map_or_else(Vec::new, |chosen| {
        let names = names_heard(&chosen.entry, programs, notifiers);

        of_the_chosen(chosen, names, &said, administrator, permitting)
    });
    let Said {
        powers,
        shortcuts,
        hours,
        ..
    } = said;
    let with_shortcuts = shortcuts
        .into_iter()
        .filter(|(app, _)| chosen.is_none_or(|chosen| chosen.app() != app))
        .map(|(app, may)| {
            let entry = vde_programs::of_a_window(programs, &app);
            let name = entry.map_or(app.as_str(), |entry| &entry.name);
            let about = format!("{} \u{b7} {app}", words::security_global_shortcuts());

            let mut row = has_shortcuts(name, &about, &app, Some(may));

            row.element = faces.beside(entry, row.element);
            row
        });

    let named = powers
        .programs
        .into_iter()
        .filter(|(program, _)| chosen.is_none_or(|chosen| chosen.key != *program))
        .flat_map(|(program, said)| {
            let (entry, name) = vde_programs::kept_by(programs, &program);
            let name = name.unwrap_or_else(|| program.clone());

            said.into_iter()
                .map(|(power, may)| {
                    let is_forbidden = administrator.forbids(power);
                    let last = used(permitting, &program, power.key(), hours);
                    let about = format!("{} \u{b7} {program}{last}", power.name());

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

    first
        .into_iter()
        .chain(of_the_chosen)
        .chain(named)
        .chain(with_shortcuts)
        .collect()
}

fn saying_of(program: &str, power: Power, may: Option<bool>) -> Change {
    let program = program.to_owned();

    Change::by(move |settings: &mut Settings| match may {
        Some(may) => settings.powers.say(&program, power, may),
        None => settings.powers.forget(&program, power),
    })
}

fn saying_of_the_screen(program: &str, may: Option<bool>) -> Change {
    let program = program.to_owned();

    Change::by(move |settings: &mut Settings| match may {
        Some(may) => {
            settings.captures.programs.insert(program.clone(), may);
        }

        None => {
            settings.captures.programs.remove(&program);
        }
    })
}

const fn name_of(permission: Permission) -> fn() -> &'static str {
    match permission {
        Permission::Camera => words::security_camera,
        Permission::Microphone => words::security_microphone,
        Permission::Location => words::security_location,
        Permission::Wallpaper => words::security_wallpaper,
        Permission::Background => words::security_background,
    }
}

fn deciding(permission: Permission, app: &str, allowed: Option<bool>) -> Message {
    Message::Permitting(Asked::Decide(Decision {
        permission,
        app: app.to_owned(),
        allowed,
    }))
}

fn decided_row(
    name: &str,
    about: &str,
    permission: Permission,
    app: &str,
    is: Option<bool>,
) -> Row {
    let element = Element::setting(
        name,
        about,
        Setting::Choice {
            chosen: is.map(|allowed| usize::from(!allowed)),
            options: vec![
                (
                    words::security_allowed().to_owned(),
                    deciding(permission, app, Some(true)),
                ),
                (
                    words::security_not_allowed().to_owned(),
                    deciding(permission, app, Some(false)),
                ),
            ],
        },
        is.is_some().then(|| deciding(permission, app, None)),
    );

    Row::of(name, about, element)
}

fn through_the_portal(permitting: &Permitting, faces: &Faces, hours: Hours) -> Vec<Row> {
    let Some(decided) = &permitting.decided else {
        return Vec::new();
    };
    let chosen = permitting.chosen();

    let of_the_chosen = chosen.into_iter().flat_map(|chosen| {
        Permission::ALL.map(|permission| {
            let app = chosen.app();
            let is = permitting.is_allowed(permission, app);
            let used = used(permitting, &chosen.key, permission.key(), hours);
            let about = format!("{}{used}", chosen.entry.name);

            decided_row(name_of(permission)(), &about, permission, app, is)
        })
    });
    let others = decided
        .iter()
        .filter(|decided| chosen.is_none_or(|chosen| chosen.app() != decided.app))
        .map(|decided| {
            let known = permitting
                .programs
                .iter()
                .find(|program| program.app() == decided.app);
            let name = match known {
                Some(program) => program.entry.name.as_str(),
                None if decided.app.is_empty() => words::security_without_a_sandbox(),
                None => decided.app.as_str(),
            };
            let used = known.map_or_else(String::new, |program| {
                used(permitting, &program.key, decided.permission.key(), hours)
            });
            let about = format!("{}{used}", name_of(decided.permission)());

            let mut row = decided_row(
                name,
                &about,
                decided.permission,
                &decided.app,
                Some(decided.is_allowed),
            );

            row.element = faces.beside(known.map(|program| &program.entry), row.element);
            row
        });

    of_the_chosen.chain(others).collect()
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
    let with_the_clipboard = sheet.now(|settings| &mut settings.remote_control.clipboard);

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
                    settings.remote_control.clipboard.remove(&program);
                })
            };

            let row = Element::setting(
                &name,
                about_control(&program, may_control, &with_the_clipboard),
                Setting::Told(may.to_owned()),
                Some(forgets.into()),
            );

            Row::of(&name, &program, faces.beside(entry, row))
        })
        .collect()
}

fn who_may_take_the_input(sheet: &mut Sheet, programs: &[Entry], faces: &Faces) -> Vec<Row> {
    let known = sheet.now(|settings| &mut settings.input_capture.programs);
    let with_the_clipboard = sheet.now(|settings| &mut settings.input_capture.clipboard);

    known
        .into_iter()
        .map(|(program, may)| {
            let (entry, name) = vde_programs::kept_by(programs, &program);
            let name = name.unwrap_or_else(|| program.clone());
            let says = |may: bool| {
                let program = program.clone();

                Change::by(move |settings: &mut Settings| {
                    settings.input_capture.programs.insert(program.clone(), may);
                })
            };
            let forgets = {
                let program = program.clone();

                Change::by(move |settings: &mut Settings| {
                    settings.input_capture.programs.remove(&program);
                    settings.input_capture.clipboard.remove(&program);
                })
            };

            let row = Element::setting(
                &name,
                about_control(&program, may, &with_the_clipboard),
                allowed_or_not(may, says),
                Some(forgets.into()),
            );

            Row::of(&name, &program, faces.beside(entry, row))
        })
        .collect()
}

fn about_control(
    program: &str,
    may_control: bool,
    with_the_clipboard: &BTreeMap<String, bool>,
) -> String {
    if may_control && with_the_clipboard.get(program) == Some(&true) {
        format!("{program} · {}", words::security_shares_the_clipboard())
    } else {
        program.to_owned()
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    fill_with(
        sheet,
        &app.administrator,
        &app.shortcuts.programs,
        &app.faces,
        &app.permitting,
        &app.notifiers,
    );
}

fn fill_with(
    sheet: &mut Sheet,
    administrator: &Administrator,
    programs: &[Entry],
    faces: &Faces,
    permitting: &Permitting,
    notifiers: &Notifiers,
) {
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

    let who_may_take_the_input = who_may_take_the_input(sheet, programs, faces);

    if !who_may_take_the_input.is_empty() {
        sheet.group(words::security_sending(), who_may_take_the_input);
    }

    let what_each_may = what_each_may(sheet, administrator, programs, faces, permitting, notifiers);

    sheet.group(words::security_what_each_may(), what_each_may);

    let hours = sheet.now(|settings| &mut settings.time.hours);
    let through_the_portal = through_the_portal(permitting, faces, hours);

    if !through_the_portal.is_empty() {
        sheet.free(
            words::security_through_the_portal(),
            told(words::security_through_the_portal_about()),
        );
        sheet.group("", through_the_portal);
    }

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
        Administrator, Hours, Kind, Notifiers, Offered, PROTOCOLS, Power, Protocol, Settings,
        Strangers,
    };
    use vde_programs::{Entry, Group};
    use vde_status::{Decided, Permission};
    use vde_toolkit::{Element, Setting};

    use super::{
        Choosable, Faces, Permitting, choosable, fill_with, names_heard, notifying, saying,
        saying_of, saying_of_shortcuts, saying_of_the_screen, through_the_portal, what_each_may,
        who_may_control, who_may_see, who_may_take_the_input,
    };
    use crate::{
        Message,
        pages::permitting::Nameable,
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
        const NO_WALL: &str = "Apps outside a sandbox run with your user rights.";
        const FROM_NOW_ON: &str = "the next time an app asks";
        const NOT_BELIEVED: &str = "is not valid, so all permissions are blocked";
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
            &Permitting::default(),
            &Notifiers::default(),
        );
        fill_with(
            &mut mistrusted,
            &broken(),
            &[],
            &Faces::default(),
            &Permitting::default(),
            &Notifiers::default(),
        );

        assert!(said(&decided).contains(NO_WALL));
        assert!(said(&decided).contains(FROM_NOW_ON));
        assert!(said(&decided).contains("have no effect: zwp_of_no_kind_v1"));
        assert!(!said(&decided).contains(NOT_BELIEVED));
        assert!(said(&mistrusted).contains(NOT_BELIEVED));

        assert!(matches!(
            control_of(&decided, LAYERS),
            Setting::Told(chosen) if chosen == "No apps"
        ));
        assert!(matches!(
            control_of(&decided, "ext_data_control_manager_v1"),
            Setting::Choice { options, chosen: Some(0) } if options.len() == 2
        ));
    }

    #[test]
    fn powers_come_first_and_what_cannot_be_done_without_is_not_listed() {
        let mut sheet = Sheet::of(&Settings::default());

        fill_with(
            &mut sheet,
            &Administrator::Silent,
            &[],
            &Faces::default(),
            &Permitting::default(),
            &Notifiers::default(),
        );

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

    fn mail_chosen() -> Permitting {
        let entry = Entry {
            id: "org.example.Mail".to_owned(),
            name: "Mail".to_owned(),
            about: String::new(),
            kind: vde_programs::Kind::Other,
            group: Group::default(),
            icon: None,
            window: None,
            command: "mail".to_owned(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            opens: Vec::new(),
            actions: Vec::new(),
        };

        let mut permitting = Permitting::default();

        permitting.programs = vec![Nameable {
            key: "/usr/bin/mail".to_owned(),
            entry,
        }];
        permitting.chosen = Some("/usr/bin/mail".to_owned());
        permitting.decided = Some(vec![Decided {
            permission: Permission::Camera,
            app: "org.example.Talk".to_owned(),
            is_allowed: false,
        }]);
        permitting
    }

    #[test]
    fn a_program_chosen_is_given_or_refused_each_permission_before_it_asks() {
        let settings = Settings::default();

        let rows = what_each_may(
            &mut Sheet::of(&settings),
            &Administrator::Silent,
            &[],
            &Faces::default(),
            &mail_chosen(),
            &Notifiers::default(),
        );

        assert_eq!(rows.len(), 2 + 3 + Power::ALL.len());
        assert!(rows[2].is_about(&["notifications".to_owned()]));
        assert!(rows[3].is_about(&["screen".to_owned()]));
        assert!(rows[4].is_about(&["global shortcuts".to_owned()]));
        assert!(
            rows[2..]
                .iter()
                .all(|row| row.is_about(&["mail".to_owned()]))
        );

        let mut said = Settings::default();

        saying_of_the_screen("/usr/bin/mail", Some(false)).make(&mut said);

        assert_eq!(said.captures.programs.get("/usr/bin/mail"), Some(&false));

        saying_of_the_screen("/usr/bin/mail", None).make(&mut said);

        assert_eq!(said, Settings::default());
    }

    #[test]
    fn the_switch_of_the_chosen_one_silences_every_name_it_notifies_by() {
        let permitting = mail_chosen();
        let mail = permitting.programs[0].entry.clone();
        let mut notifiers = Notifiers::default();
        let mut settings = Settings::default();

        for name in ["mail", "org.example.Mail", "Chat"] {
            notifiers.add(name);
        }

        let turn = |settings: &mut Settings, is_on_now: bool| {
            let names = names_heard(&mail, std::slice::from_ref(&mail), &notifiers);

            assert_eq!(names, ["Mail", "org.example.Mail"]);

            let row = notifying(&mail, names, &settings.notifications);
            let Element::Setting {
                control:
                    Setting::Switch {
                        is_on,
                        turned: Message::Change(change),
                    },
                ..
            } = &row.element
            else {
                panic!("notifications must be a switch");
            };

            assert_eq!(*is_on, is_on_now);

            change.make(settings);
        };

        turn(&mut settings, true);

        assert_eq!(
            settings.notifications.silenced,
            ["Mail", "org.example.Mail"]
        );

        turn(&mut settings, false);

        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn who_may_have_global_shortcuts_is_listed_and_can_be_forgotten() {
        const TALK: &str = "org.example.Talk";

        let mut settings = Settings::default();

        saying_of_shortcuts(TALK, Some(false)).make(&mut settings);

        let rows = what_each_may(
            &mut Sheet::of(&settings),
            &Administrator::Silent,
            &[],
            &Faces::default(),
            &Permitting::default(),
            &Notifiers::default(),
        );

        assert_eq!(rows.len(), 3);
        assert!(rows[2].is_about(&["talk".to_owned(), "global shortcuts".to_owned()]));

        saying_of_shortcuts(TALK, None).make(&mut settings);

        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn what_the_portal_keeps_is_shown_beside_what_may_be_said_of_the_chosen_one() {
        let rows = through_the_portal(&mail_chosen(), &Faces::default(), Hours::default());

        assert_eq!(rows.len(), Permission::ALL.len() + 1);
        assert!(rows[0].is_about(&["camera".to_owned(), "mail".to_owned()]));
        assert!(rows[Permission::ALL.len()].is_about(&["org.example.talk".to_owned()]));
        assert!(
            through_the_portal(&Permitting::default(), &Faces::default(), Hours::default())
                .is_empty()
        );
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
    fn a_program_that_may_take_the_keys_elsewhere_is_shown_and_may_be_refused() {
        const SENDER: &str = "org.deskflow.deskflow";

        let mut settings = Settings::default();

        assert!(
            who_may_take_the_input(&mut Sheet::of(&settings), &[], &Faces::default()).is_empty()
        );

        settings
            .input_capture
            .programs
            .insert(SENDER.to_owned(), true);

        let rows = who_may_take_the_input(&mut Sheet::of(&settings), &[], &Faces::default());

        assert_eq!(rows.len(), 1);

        let Element::Several(_, parts) = &rows[0].element else {
            panic!("a face and a row");
        };

        assert!(matches!(
            parts.last(),
            Some(Element::Setting {
                control: Setting::Choice {
                    chosen: Some(0),
                    ..
                },
                before: Some(_),
                ..
            })
        ));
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
            &Permitting::default(),
            &Notifiers::default(),
        );

        assert!(matches!(
            &rows[0].element,
            Element::Setting {
                control: Setting::Choice { chosen: Some(1), options },
                before: Some(_),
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
            &Permitting::default(),
            &Notifiers::default(),
        );

        assert_eq!(rows.len(), 4);
        assert!(rows[2].is_about(&["set by".to_owned()]));
        assert!(!rows[3].is_about(&["set by".to_owned()]));
        assert!(rows[2].is_about(&["bar".to_owned(), "desktops".to_owned()]));
        assert!(rows[3].is_about(&["bar".to_owned(), "above other windows".to_owned()]));

        saying_of(BAR, Power::Overlay, None).make(&mut settings);
        saying_of(BAR, Power::Desktops, None).make(&mut settings);

        assert_eq!(settings, Settings::default());
    }
}
