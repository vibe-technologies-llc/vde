use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error as _,
    rc::Rc,
};

use vde_config::{
    ADMINISTRATORS_FILE, Administrator, Hours, Kind, Notifications, Notifiers, Offered, PROTOCOLS,
    Power, Powers, Protocol, Settings, Strangers, without_effect,
};
use vde_programs::Entry;
use vde_status::{Decision, Permission};
use vde_toolkit::{
    Area, Drawn, Element, Setting, Text, Tone, Wide,
    in_a_card::{self, CardRow},
    widgets::{Icon, Ink, Rect, Size},
};

use crate::{
    Message, SettingsApp,
    faces::Faces,
    pages::{
        fingers,
        parts::Part,
        permitting::{Asked, Permitting},
        security_keys,
        shortcuts::called,
    },
    sheet::{Change, Fold, Head, Row, Sheet, value_of},
    words,
};

pub const PROGRAM: &str = "program to permit";

const SCREEN: &str = "screen";
const FACE: f32 = 20.0;
const ASKED_ABOUT_MOST: [&str; 10] = [
    "ext_image_copy_capture_manager_v1",
    "ext_foreign_toplevel_list_v1",
    "zwlr_foreign_toplevel_manager_v1",
    "ext_data_control_manager_v1",
    "zwp_virtual_keyboard_manager_v1",
    "zwlr_virtual_pointer_manager_v1",
    "zwlr_layer_shell_v1",
    "ext_session_lock_manager_v1",
    "zwlr_output_manager_v1",
    "zwp_input_method_manager_v2",
];

#[derive(Debug, PartialEq, Eq)]
struct Choosable {
    chosen: Offered,
    options: Vec<Offered>,
    is_bounded: bool,
}

#[derive(Clone, Copy)]
enum Cell {
    Empty,
    Allowed,
    Blocked,
    Asks,
}

struct Program {
    key: Option<String>,
    app: Option<String>,
    name: String,
    entry: Option<Entry>,
}

struct Page<'a> {
    administrator: &'a Administrator,
    programs: &'a [Entry],
    faces: &'a Faces,
    permitting: &'a Permitting,
    notifiers: &'a Notifiers,
    is_narrow: bool,
    grown: f32,
    fold: &'a dyn Fn(&str) -> Fold,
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
    let does = without_the_stop(protocol.about());

    let about = bound_by.map_or_else(|| does.to_owned(), |by| format!("{by} \u{b7} {does}"));
    let is_said = person.contains_key(protocol.interface) && options.len() > 1;
    let undo = is_said.then(|| saying(protocol, protocol.usually_offered()).into());
    let control = if options.len() > 1 {
        value_of(
            options
                .iter()
                .map(|&offered| (named(offered).to_owned(), saying(protocol, offered).into()))
                .collect(),
            options.iter().position(|offered| *offered == chosen),
        )
    } else {
        Setting::Told(named(chosen).to_owned())
    };

    let sought = format!("{about} {}", protocol.interface);
    let element = Element::setting(protocol.name(), about, control, undo).told(protocol.interface);

    Row::of(protocol.name(), &sought, element)
}

fn without_the_stop(about: &str) -> &str {
    match about.strip_suffix('.') {
        Some(sentence) if !sentence.contains(". ") => sentence,
        _ => about,
    }
}

fn rows(person: &BTreeMap<String, Offered>, administrator: &Administrator) -> (Vec<Row>, Vec<Row>) {
    let row_of = |protocol| row(protocol, person, administrator);

    let first = ASKED_ABOUT_MOST
        .iter()
        .filter_map(|interface| {
            PROTOCOLS
                .iter()
                .find(|protocol| protocol.interface == *interface)
        })
        .map(row_of)
        .collect();
    let others = [Kind::Power, Kind::Harmless]
        .into_iter()
        .flat_map(|kind| {
            PROTOCOLS
                .iter()
                .filter(move |protocol| protocol.kind == kind)
        })
        .filter(|protocol| !ASKED_ABOUT_MOST.contains(&protocol.interface))
        .map(row_of)
        .collect();

    (first, others)
}

fn told(text: impl Into<String>) -> Element<Message> {
    Element::prose(text, Tone::Faint)
}

fn allowed_or_not(may: bool, says: impl Fn(bool) -> Change) -> Setting<Message> {
    said_or_not(Some(may), says)
}

fn said_or_not(may: Option<bool>, says: impl Fn(bool) -> Change) -> Setting<Message> {
    let control = value_of(
        vec![
            (words::security_allowed().to_owned(), says(true).into()),
            (words::security_not_allowed().to_owned(), says(false).into()),
        ],
        may.map(|may| usize::from(!may)),
    );

    match (may, control) {
        (None, Setting::Drops { drops, .. }) => Setting::Drops {
            text: words::security_not_said().to_owned(),
            drops,
        },
        (_, control) => control,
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
        value_of(
            choices
                .iter()
                .map(|&(name, choice)| (name.to_owned(), says_of_others(choice).into()))
                .collect(),
            choices.iter().position(|(_, choice)| *choice == unknown),
        ),
        (unknown != Strangers::Refused).then(|| says_of_others(Strangers::Refused).into()),
    );

    Row::of(words::security_other_programs(), about, others)
}

fn names_heard(chosen: &Entry, programs: &[Entry], notifiers: &Notifiers) -> Vec<String> {
    let others = notifiers
        .all()
        .into_iter()
        .filter(|name| !name.eq_ignore_ascii_case(&chosen.name))
        .filter(|name| called(programs, name).is_some_and(|entry| entry.id == chosen.id));

    std::iter::once(chosen.name.clone()).chain(others).collect()
}

fn notifying(name: &str, names: Vec<String>, notifications: &Notifications) -> Row {
    let is_silenced = names.iter().any(|name| notifications.is_silenced(name));
    let told = if is_silenced {
        words::notifications_quiet_about()
    } else {
        ""
    };
    let about = format!("{name} {told}");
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
        told,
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
        "",
        said_or_not(may, |may| saying_of_shortcuts(app, Some(may))),
        may.is_some().then(|| saying_of_shortcuts(app, None).into()),
    );

    Row::of(name, about, element)
}

fn of_the_program(
    (key, app, name): (Option<&str>, Option<&str>, &str),
    names: Vec<String>,
    said: &Said,
    administrator: &Administrator,
    permitting: &Permitting,
) -> Vec<Row> {
    let hours = said.hours;
    let sees = key.map(|program| {
        let may_see = said.captures.get(program).copied();
        let about = format!("{name}{}", used(permitting, program, SCREEN, hours));
        let element = Element::setting(
            words::security_see_the_screen(),
            last_used(permitting, program, SCREEN, hours),
            said_or_not(may_see, |may| saying_of_the_screen(program, Some(may))),
            may_see
                .is_some()
                .then(|| saying_of_the_screen(program, None).into()),
        );

        Row::of(words::security_see_the_screen(), &about, element)
    });
    let decided = app.filter(|_| permitting.decided.is_some()).map(|app| {
        Permission::ALL.map(|permission| {
            let is = permitting.is_allowed(permission, app);
            let told = key.map_or_else(String::new, |key| {
                last_used(permitting, key, permission.key(), hours)
            });

            decided_row((name_of(permission)(), name), &told, permission, app, is)
        })
    });
    let hears_keys = app.filter(|app| !app.is_empty()).map(|app| {
        has_shortcuts(
            words::security_global_shortcuts(),
            name,
            app,
            said.shortcuts.get(app).copied(),
        )
    });
    let notifies = (!names.is_empty()).then(|| notifying(name, names, &said.notifications));

    let powers = key.into_iter().flat_map(|program| {
        Power::ALL
            .into_iter()
            .map(|power| of_a_power((program, name), power, said, administrator, permitting))
    });

    sees.into_iter()
        .chain(decided.into_iter().flatten())
        .chain(notifies)
        .chain(hears_keys)
        .chain(powers)
        .collect()
}

fn of_a_power(
    (program, name): (&str, &str),
    power: Power,
    said: &Said,
    administrator: &Administrator,
    permitting: &Permitting,
) -> Row {
    let may = said.powers.said_of(program, power);
    let is_forbidden = administrator.forbids(power);
    let last = last_used(permitting, program, power.key(), said.hours);

    let told = if is_forbidden {
        words::security_set_by_admin().to_owned()
    } else {
        last
    };
    let control = if is_forbidden {
        Setting::Told(words::security_not_allowed().to_owned())
    } else {
        said_or_not(may, |may| saying_of(program, power, Some(may)))
    };
    let about = format!("{name} {program} {told}");

    let element = Element::setting(
        power.name(),
        told,
        control,
        may.is_some()
            .then(|| saying_of(program, power, None).into()),
    );

    Row::of(power.name(), &about, element)
}

fn last_used(of: &Permitting, program: &str, permission: &str, hours: Hours) -> String {
    of.last_used(program, permission, hours).unwrap_or_default()
}

impl Program {
    fn all(said: &Said, programs: &[Entry], permitting: &Permitting) -> Vec<Self> {
        let keys: BTreeSet<&String> = said
            .powers
            .programs
            .keys()
            .chain(said.captures.keys())
            .chain(permitting.chosen.iter())
            .collect();
        let mut all: Vec<Self> = keys
            .into_iter()
            .map(|key| {
                let known = permitting.programs.iter().find(|known| known.key == *key);
                let (entry, name) = vde_programs::kept_by(programs, key);
                let entry = known.map(|known| &known.entry).or(entry).cloned();

                Self {
                    key: Some(key.clone()),
                    app: known.map(|known| known.app().to_owned()),
                    name: entry
                        .as_ref()
                        .map(|entry| entry.name.clone())
                        .or(name)
                        .unwrap_or_else(|| key.clone()),
                    entry,
                }
            })
            .collect();
        let apps: BTreeSet<&str> = permitting
            .decided
            .iter()
            .flatten()
            .map(|decided| decided.app.as_str())
            .chain(said.shortcuts.keys().map(String::as_str))
            .collect();

        for app in apps {
            if all.iter().any(|one| one.app.as_deref() == Some(app)) {
                continue;
            }

            let known = permitting.programs.iter().find(|known| known.app() == app);
            let entry = known
                .map(|known| &known.entry)
                .or_else(|| vde_programs::of_a_window(programs, app))
                .cloned();
            let name = match &entry {
                Some(entry) => entry.name.clone(),
                None if app.is_empty() => words::security_without_a_sandbox().to_owned(),
                None => app.to_owned(),
            };

            all.push(Self {
                key: known.map(|known| known.key.clone()),
                app: Some(app.to_owned()),
                name,
                entry,
            });
        }

        all.sort_by_cached_key(|one| one.name.to_lowercase());
        all
    }

    fn fold(&self) -> String {
        let of = self.key.as_deref().or(self.app.as_deref());

        format!("permissions of {}", of.unwrap_or_default())
    }

    fn cells(&self, said: &Said, permitting: &Permitting, names: &[String]) -> [Cell; 5] {
        let of = |may: Option<bool>| match may {
            Some(true) => Cell::Allowed,
            Some(false) => Cell::Blocked,
            None => Cell::Empty,
        };
        let decided = |permission| {
            of(self
                .app
                .as_deref()
                .and_then(|app| permitting.is_allowed(permission, app)))
        };
        let sees = of(self
            .key
            .as_ref()
            .and_then(|key| said.captures.get(key).copied()));
        let is_silenced = names
            .iter()
            .any(|name| said.notifications.is_silenced(name));

        let notifies = if names.is_empty() {
            Cell::Empty
        } else {
            of(Some(!is_silenced))
        };

        [
            sees,
            decided(Permission::Camera),
            decided(Permission::Microphone),
            decided(Permission::Location),
            notifies,
        ]
    }
}

impl Cell {
    fn view(self, place: usize, wide: f32) -> Element<Message> {
        const SIGN: f32 = 16.0;

        let inner = match self {
            Self::Allowed => in_a_card::sign_of(SIGN, Icon::Check, Tone::Success),
            Self::Blocked => in_a_card::sign_of(SIGN, Icon::Prohibited, Tone::Danger),
            Self::Asks => in_a_card::small(words::security_ask_me(), Tone::Faint),
            Self::Empty => Element::gap(0.0),
        };

        in_a_column(format!("cell {place}"), wide, inner)
    }
}

fn in_a_column(key: String, wide: f32, inner: Element<Message>) -> Element<Message> {
    Area {
        wide: Wide::Fixed(wide),
        ..Area::of(key, Element::middle(inner))
    }
    .into()
}

fn heads_of_the_columns(is_narrow: bool, grown: f32) -> Element<Message> {
    const SIGN: f32 = 16.0;
    const TALL: f32 = 34.0;
    const CARET: f32 = 14.0;

    let columns = [
        (Icon::Screen, words::security_see_the_screen()),
        (Icon::Camera, words::security_camera()),
        (Icon::Microphone, words::security_microphone()),
        (Icon::Place, words::security_location()),
        (Icon::Bell, words::security_notifications()),
    ];
    let wide = column_of(is_narrow, grown);

    let heads = columns.into_iter().map(|(sign, name)| {
        let drawn = Element::Drawn(Drawn {
            wide: Some(wide),
            tall: TALL,
            draw: Rc::new(move |within, on| {
                let wear = *on.wear;
                let side = on.of(SIGN);
                let line = if is_narrow { 0.0 } else { on.of(13.0) };

                let top = within.y + (within.height - side - line - on.of(2.0)) / 2.0;
                let at = Rect {
                    y: top,
                    height: side,
                    ..within
                };
                let below = Rect {
                    y: at.bottom() + on.of(2.0),
                    height: line,
                    ..within
                };

                on.icon_within(at, SIGN, sign, wear.faint, wear.raised);

                if !is_narrow {
                    on.middle(
                        below,
                        name,
                        Ink::of(wear.faint, wear.raised).sized(Size::OfAPicture),
                    );
                }
            }),
        });

        Area {
            wide: Wide::Fixed(wide),
            told: Some(name.to_owned()),
            ..Area::of(format!("head-{name}"), drawn)
        }
        .into()
    });
    let name = Element::Text(Text {
        text: words::security_an_app().to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: true,
    });

    let parts = [name, Element::Spread]
        .into_iter()
        .chain(heads)
        .chain([Element::blank(CARET, CARET)])
        .collect();

    CardRow::of("columns of the permissions", parts).view()
}

fn column_of(is_narrow: bool, grown: f32) -> f32 {
    if is_narrow { 28.0 } else { 62.0 * grown }
}

fn what_each_may(sheet: &mut Sheet, app: &Page<'_>) -> Vec<Row> {
    let said = Said {
        powers: sheet.now(|settings| &mut settings.powers),
        captures: sheet.now(|settings| &mut settings.captures.programs),
        shortcuts: sheet.now(|settings| &mut settings.global_shortcuts.programs),
        notifications: sheet.now(|settings| &mut settings.notifications),
        hours: sheet.now(|settings| &mut settings.time.hours),
    };
    let asks = sheet.now(|settings| &mut settings.captures.asks);
    let wide = column_of(app.is_narrow, app.grown);
    let row_of = |lead: Element<Message>, name: &str, cells: [Cell; 5], fold: Fold, rows| {
        let end = cells
            .into_iter()
            .enumerate()
            .map(|(place, cell)| cell.view(place, wide))
            .collect();
        let head = Head {
            lead: Some(lead),
            ..Head::of(name, "", end)
        };

        Row::opening(head, fold, rows)
    };

    let programs = Program::all(&said, app.programs, app.permitting);
    let of_programs = programs.into_iter().map(|program| {
        let names = program.entry.as_ref().map_or_else(Vec::new, |entry| {
            names_heard(entry, app.programs, app.notifiers)
        });
        let cells = program.cells(&said, app.permitting, &names);
        let rows = of_the_program(
            (
                program.key.as_deref(),
                program.app.as_deref(),
                &program.name,
            ),
            names,
            &said,
            app.administrator,
            app.permitting,
        );
        let face = in_a_card::pictured(app.faces.of(program.entry.as_ref()), Icon::Window, FACE);

        row_of(
            face,
            &program.name,
            cells,
            (app.fold)(&program.fold()),
            rows,
        )
        .only_to_open()
    });
    let of_others = {
        let asks_first = sheet.switch(
            words::security_ask_before(),
            words::security_ask_before_about(),
            |settings| &mut settings.captures.asks,
        );
        let sees = if asks { Cell::Asks } else { Cell::Allowed };
        let decides = if app.permitting.decided.is_some() {
            Cell::Asks
        } else {
            Cell::Empty
        };
        let others = what_others_may(said.powers.unknown).shown_as(words::security_powers());

        row_of(
            in_a_card::sign_of(FACE, Icon::More, Tone::Faint),
            words::security_other_programs(),
            [sees, decides, decides, decides, Cell::Allowed],
            (app.fold)("permissions of all others"),
            vec![asks_first, others],
        )
        .only_to_open()
    };
    let add = Row::of(
        words::security_another_program(),
        words::security_another_program_about(),
        in_a_card::adding(
            "an app to permit",
            words::security_another_program(),
            PROGRAM,
        ),
    );

    of_programs.chain([of_others, add]).collect()
}

pub fn options(permitting: &Permitting) -> Vec<(String, Message)> {
    permitting
        .programs
        .iter()
        .map(|program| {
            (
                program.entry.name.clone(),
                Message::Permitting(Asked::Choose(program.key.clone())),
            )
        })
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
    (name, program): (&str, &str),
    told: &str,
    permission: Permission,
    app: &str,
    is: Option<bool>,
) -> Row {
    let options = vec![
        (
            words::security_allowed().to_owned(),
            deciding(permission, app, Some(true)),
        ),
        (
            words::security_not_allowed().to_owned(),
            deciding(permission, app, Some(false)),
        ),
    ];
    let control = match (
        is,
        value_of(options, is.map(|allowed| usize::from(!allowed))),
    ) {
        (None, Setting::Drops { drops, .. }) => Setting::Drops {
            text: words::security_ask_me().to_owned(),
            drops,
        },
        (_, control) => control,
    };
    let element = Element::setting(
        name,
        told,
        control,
        is.is_some().then(|| deciding(permission, app, None)),
    );

    Row::of(name, &format!("{program} {app} {told}"), element)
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

            Row::of(&name, &program, faces.in_a_card_beside(entry, row))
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

            Row::of(&name, &program, faces.in_a_card_beside(entry, row))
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

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, part: Option<Part>) {
    let page = Page {
        administrator: &app.administrator,
        programs: &app.shortcuts.programs,
        faces: &app.faces,
        permitting: &app.permitting,
        notifiers: &app.notifiers,
        is_narrow: app.is_narrow(),
        grown: app.grown(),
        fold: &|key| app.fold(key),
    };

    match part {
        Some(Part::FingerprintAndKeys) => ways_to_sign_in(sheet, app),
        Some(Part::DesktopAccess) => page.access(sheet),
        _ => page.permissions(sheet),
    }
}

impl Page<'_> {
    fn permissions(&self, sheet: &mut Sheet) {
        self.warnings(sheet);

        let what_each_may = what_each_may(sheet, self);
        let controls = who_may_control(sheet, self.programs, self.faces);
        let takes = who_may_take_the_input(sheet, self.programs, self.faces);

        sheet.group(
            "",
            std::iter::once(Row::of(
                "",
                "",
                heads_of_the_columns(self.is_narrow, self.grown),
            ))
            .chain(what_each_may)
            .collect(),
        );

        if !controls.is_empty() {
            sheet.group(words::security_controlling(), controls);
        }

        if !takes.is_empty() {
            sheet.group(words::security_sending(), takes);
        }

        let through_the_portal = self
            .permitting
            .decided
            .is_some()
            .then(words::security_through_the_portal_about);
        let notes: Vec<&str> = through_the_portal
            .into_iter()
            .chain([words::security_no_wall()])
            .collect();

        sheet.note(notes.join(" "));
    }

    fn access(&self, sheet: &mut Sheet) {
        const BELOW: f32 = 12.0;

        let person = sheet.now(|settings| &mut settings.protocols);
        let (first, others) = rows(&person, self.administrator);

        sheet.picture(
            "",
            BELOW,
            Element::prose(words::security_access_about(), Tone::Faint),
        );
        self.warnings(sheet);
        sheet.group("", first);

        if !others.is_empty() {
            let head = Head::of(
                words::security_everything_else(others.len()),
                words::security_everything_else_about(),
                Vec::new(),
            );

            sheet.group(
                "",
                vec![Row::opening(head, (self.fold)("other interfaces"), others)],
            );
        }

        sheet.note(words::security_from_now_on());
    }

    fn warnings(&self, sheet: &mut Sheet) {
        let person = sheet.now(|settings| &mut settings.protocols);
        let without: Vec<&str> = without_effect(&person)
            .map(|(interface, _)| interface)
            .collect();

        if let Administrator::Unusable(unusable) = self.administrator {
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
    }
}

fn ways_to_sign_in(sheet: &mut Sheet, app: &SettingsApp) {
    const WIDE: f32 = 98.0;
    const NARROW: f32 = 76.0;

    let of_fingers = fingers::fill(sheet, &app.fingers);
    let of_keys = security_keys::fill(sheet, &app.security_keys);

    let has = (of_fingers.is_some(), of_keys.is_some());
    let fingers = of_fingers.unwrap_or_default();
    let keys = of_keys.unwrap_or_default();
    let wide = if app.is_narrow() {
        NARROW
    } else {
        WIDE * app.grown()
    };

    let all = [
        (
            (words::security_uses_unlock(), ""),
            [fingers.unlocks, keys.unlocks],
        ),
        (
            (
                words::security_uses_log_in(),
                words::security_uses_log_in_about(),
            ),
            [fingers.signs_in, keys.signs_in],
        ),
        (
            (
                words::security_uses_questions(),
                words::security_uses_questions_about(),
            ),
            [fingers.answers, keys.answers],
        ),
    ];
    let columns: Vec<usize> = [has.0, has.1]
        .into_iter()
        .enumerate()
        .filter_map(|(place, is_there)| is_there.then_some(place))
        .collect();

    if all.iter().all(|(_, uses)| uses.iter().all(Option::is_none)) {
        return;
    }

    let names = [words::fingers_group(), words::keys_unnamed()];
    let head = std::iter::once(Element::Spread)
        .chain(columns.iter().map(|place| {
            in_a_column(
                format!("way {place}"),
                wide,
                in_a_card::small(names[*place], Tone::Faint),
            )
        }))
        .collect();
    let head = CardRow::of("ways to sign in", head).view();
    let mut found = Vec::new();
    let mut shown = Vec::new();

    for (place, ((name, about), uses)) in all.into_iter().enumerate() {
        if uses.iter().all(Option::is_none) {
            continue;
        }

        let cells = columns.iter().map(|column| {
            let inner = uses[*column].as_ref().map_or_else(
                || Element::gap(0.0),
                |row| {
                    row.element
                        .clone()
                        .with_its_setting(|name, about, _| {
                            name.clear();
                            about.clear();
                        })
                        .called(row.name.clone())
                },
            );

            in_a_column(format!("use {place} {column}"), wide, inner)
        });
        let parts = std::iter::once(in_a_card::words(name, about))
            .chain(cells)
            .collect();
        let least = if about.is_empty() {
            CardRow::<Message>::ONE_LINE
        } else {
            CardRow::<Message>::TWO_LINES
        };

        shown.push(Row::of(
            "",
            "",
            CardRow {
                least,
                ..CardRow::of(format!("use {place}"), parts)
            }
            .view(),
        ));
        found.extend(uses.into_iter().flatten());
    }

    shown.insert(0, Row::of("", "", head));
    sheet.group(words::security_uses(), shown);
    sheet.found(words::security_uses(), found);
    sheet.note(words::security_uses_note());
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
        Administrator, Kind, Notifiers, Offered, PROTOCOLS, Power, Protocol, Settings, Strangers,
    };
    use vde_programs::{Entry, Group};
    use vde_status::{Decided, Permission};
    use vde_toolkit::{Drops, Element, Setting};

    use super::{
        ASKED_ABOUT_MOST, Choosable, Faces, Part, Permitting, choosable, fill, names_heard,
        notifying, saying, saying_of, saying_of_shortcuts, saying_of_the_screen, what_others_may,
        who_may_control, who_may_take_the_input,
    };
    use crate::{
        Message, SettingsApp,
        pages::permitting::Nameable,
        sheet::{Body, Row, Sheet},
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

    fn app_with(settings: &Settings, administrator: Administrator) -> SettingsApp {
        SettingsApp {
            settings: settings.clone(),
            administrator: administrator.into(),
            ..SettingsApp::default()
        }
    }

    fn sheet_of(app: &SettingsApp, part: Part) -> Sheet {
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, app, Some(part));
        sheet
    }

    fn rows_of(app: &SettingsApp, part: Part) -> Vec<Row> {
        sheet_of(app, part)
            .groups
            .into_iter()
            .flat_map(|group| match group.body {
                Body::Rows(rows) => rows,
                Body::Free(_) => Vec::new(),
            })
            .collect()
    }

    fn name_of(program: &str) -> String {
        vde_programs::kept_by(&[], program).1.unwrap()
    }

    fn row_named(app: &SettingsApp, name: &str) -> Vec<Row> {
        let found = rows_of(app, Part::AppPermissions)
            .into_iter()
            .find(|row| row.name == name);

        found
            .and_then(|row| row.opens)
            .map(|opens| opens.rows)
            .unwrap_or_default()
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

        let decided = app_with(&settings, ruled(LAYERS, Offered::Nobody));
        let mistrusted = app_with(&Settings::default(), broken());
        let permissions = said(&sheet_of(&decided, Part::AppPermissions));
        let access = said(&sheet_of(&decided, Part::DesktopAccess));

        assert!(permissions.contains(NO_WALL));
        assert!(access.contains(FROM_NOW_ON));
        assert!(access.contains("have no effect: zwp_of_no_kind_v1"));
        assert!(!access.contains(NOT_BELIEVED));
        assert!(said(&sheet_of(&mistrusted, Part::DesktopAccess)).contains(NOT_BELIEVED));

        let control_of = |interface: &str| {
            let sought = [interface.to_owned()];
            let row = rows_of(&decided, Part::DesktopAccess)
                .into_iter()
                .find(|row| row.is_about(&sought))
                .unwrap();

            match row.element {
                Element::Told(_, inner) => match *inner {
                    Element::Setting { control, .. } => control,
                    _ => panic!("no setting of {interface}"),
                },
                _ => panic!("no setting of {interface}"),
            }
        };

        assert!(matches!(
            control_of(LAYERS),
            Setting::Told(chosen) if chosen == "No apps"
        ));

        let Setting::Drops {
            text,
            drops: Drops::Menu(menu),
        } = control_of("ext_data_control_manager_v1")
        else {
            panic!("nothing to choose from");
        };

        assert_eq!(text, "Apps outside a sandbox");
        assert_eq!(menu()[0].len(), 2);
    }

    #[test]
    fn what_is_asked_about_most_comes_first_and_what_cannot_be_done_without_is_not_listed() {
        let app = app_with(&Settings::default(), Administrator::Silent);
        let mut most = rows_of(&app, Part::DesktopAccess);

        let others = most.pop().and_then(|row| row.opens).unwrap().rows;

        for wanted in &PROTOCOLS {
            let interface = [wanted.interface.to_owned()];
            let is_in = |rows: &[Row]| rows.iter().any(|row| row.is_about(&interface));

            let is_asked_about_most = ASKED_ABOUT_MOST.contains(&wanted.interface);
            let is_listed = matches!(wanted.kind, Kind::Power | Kind::Harmless);

            assert_eq!(is_in(&most), is_asked_about_most, "{}", wanted.name());
            assert_eq!(
                is_in(&others),
                is_listed && !is_asked_about_most,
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

        let app = app_with(&settings, Administrator::Silent);
        let sees = row_named(&app, &name_of(FILMS)).remove(0);

        assert_eq!(sees.name, "Screen");
        assert!(matches!(
            sees.element,
            Element::Setting {
                before: Some(_),
                ..
            }
        ));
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
        let app = SettingsApp {
            permitting: mail_chosen(),
            ..app_with(&Settings::default(), Administrator::Silent)
        };
        let rows = row_named(&app, "Mail");
        let has = |name: &str| rows.iter().any(|row| row.name == name);

        assert_eq!(rows.len(), 3 + Permission::ALL.len() + Power::ALL.len());
        assert!(has("Notifications") && has("Screen") && has("Global shortcuts"));
        assert!(rows.iter().all(|row| row.is_about(&["mail".to_owned()])));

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

            let row = notifying("Mail", names, &settings.notifications);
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

        let rows = row_named(&app_with(&settings, Administrator::Silent), TALK);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Global shortcuts");

        saying_of_shortcuts(TALK, None).make(&mut settings);

        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn what_the_portal_keeps_is_shown_and_not_offered_where_it_keeps_nothing() {
        let with = SettingsApp {
            permitting: mail_chosen(),
            ..app_with(&Settings::default(), Administrator::Silent)
        };
        let talk = row_named(&with, "org.example.Talk");
        let mut without = app_with(&Settings::default(), Administrator::Silent);

        without.permitting = mail_chosen();
        without.permitting.decided = None;

        let camera = |rows: &[Row]| rows.iter().any(|row| row.name == "Camera");

        assert!(camera(&talk) && camera(&row_named(&with, "Mail")));
        assert!(!camera(&row_named(&without, "Mail")));
        assert!(row_named(&without, "org.example.Talk").is_empty());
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
                control: Setting::Drops { text, .. },
                before: Some(_),
                ..
            }) if text == "Allowed"
        ));
    }

    #[test]
    fn what_is_said_of_other_programs_is_one_of_three() {
        let Element::Setting {
            control:
                Setting::Drops {
                    text,
                    drops: Drops::Menu(menu),
                },
            before: Some(_),
            ..
        } = what_others_may(Strangers::Asked).element
        else {
            panic!("nothing to choose from");
        };

        assert_eq!(text, "Ask");
        assert_eq!(menu()[0].len(), 3);
    }

    #[test]
    fn each_power_of_a_program_is_listed_and_can_be_changed_or_forgotten() {
        const BAR: &str = "/usr/bin/bar";

        let mut settings = Settings::default();

        saying_of(BAR, Power::Overlay, Some(false)).make(&mut settings);
        saying_of(BAR, Power::Desktops, Some(true)).make(&mut settings);

        let administrator = ruled("ext_workspace_manager_v1", Offered::Nobody);
        let rows = row_named(&app_with(&settings, administrator), &name_of(BAR));
        let of = |power: Power| rows.iter().find(|row| row.name == power.name()).unwrap();

        assert!(of(Power::Desktops).is_about(&["set by".to_owned()]));
        assert!(!of(Power::Overlay).is_about(&["set by".to_owned()]));
        assert!(matches!(
            &of(Power::Overlay).element,
            Element::Setting {
                control: Setting::Drops { text, .. },
                before: Some(_),
                ..
            } if text == "Blocked"
        ));

        saying_of(BAR, Power::Overlay, None).make(&mut settings);
        saying_of(BAR, Power::Desktops, None).make(&mut settings);

        assert_eq!(settings, Settings::default());
    }
}
