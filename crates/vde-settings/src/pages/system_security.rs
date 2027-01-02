mod locking;
mod said;

use std::{collections::BTreeMap, thread};

use vde_toolkit::{
    Desk, Element, Ground, Post, Setting, Tone, in_a_card,
    widgets::{Icon, Question},
};
use vde_words::common;
use vde_work::{
    Guards, Hardening, HardeningErrand, HardeningTrouble, Iommu, Lockdown, LockdownStance, Machine,
    SecureBoot, Stance, Standing, Weakness, hardening_does,
};

use crate::{
    Message, SettingsApp,
    sheet::{Fold, Head, Row, Sheet, value_of},
    words,
};

const PROCESSOR: &str = "protection of the processor";
const WEAKNESSES: &str = "weaknesses of the processor";

type Does = fn(HardeningErrand) -> Result<(), HardeningTrouble>;

#[derive(Clone, Debug)]
pub enum Asked {
    Looked(Box<Found>),
    Choose(Hardening, i64),
    Lock(Lockdown),
    Do(HardeningErrand),
    Done(Result<(), HardeningTrouble>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    Kernel,
    Apps,
    Memory,
    Files,
    Network,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub machine: Machine,
    pub lockdown: LockdownStance,
    pub stances: BTreeMap<Hardening, Stance>,
    pub has_changes: bool,
}

#[derive(Default)]
pub struct SystemSecurity {
    door: Option<(Guards, Does)>,
    found: Option<Box<Found>>,
    awaited: Option<HardeningErrand>,
}

impl Found {
    fn read(guards: &Guards) -> Self {
        Self {
            machine: Machine::of_this_computer(),
            lockdown: guards.lockdown(),
            stances: Hardening::ALL
                .into_iter()
                .filter_map(|hardening| Some((hardening, guards.stance(hardening)?)))
                .collect(),
            has_changes: guards.has_changes(),
        }
    }
}

impl SystemSecurity {
    pub fn of_the_machine() -> Self {
        Self {
            door: Some((Guards::of_the_system(), hardening_does)),
            ..Self::default()
        }
    }

    pub fn seen_at_once() -> Self {
        Self {
            found: Some(Box::new(Found::read(&Guards::of_the_system()))),
            ..Self::default()
        }
    }

    pub fn look(&self, post: &Post<Message>) {
        let Some((guards, _)) = self.door.clone() else {
            return;
        };
        let post = post.clone();

        thread::spawn(move || {
            let found = Box::new(Found::read(&guards));

            post.send(Message::SystemSecurity(Asked::Looked(found)))
        });
    }

    pub fn take(&mut self, asked: Asked, can_hibernate: bool, desk: &mut Desk<Message>) {
        match asked {
            Asked::Looked(found) => self.found = Some(found),

            Asked::Choose(hardening, value) => match question_before(hardening, value) {
                Some(question) => desk.ask(question),
                None => self.asks(HardeningErrand::Set(hardening, value), desk),
            },

            Asked::Lock(level) => {
                let question = self.found.as_ref().and_then(|found| {
                    locking::question_before(level, &found.lockdown, can_hibernate)
                });

                match question {
                    Some(question) => desk.ask(question),
                    None => self.asks(HardeningErrand::Lockdown(level), desk),
                }
            }

            Asked::Do(errand) => self.asks(errand, desk),

            Asked::Done(done) => {
                self.awaited = None;

                if let Some(why) = done.err().and_then(|trouble| told_of(&trouble)) {
                    desk.say(why);
                }

                self.look(&desk.post());
            }
        }
    }

    fn asks(&mut self, errand: HardeningErrand, desk: &mut Desk<Message>) {
        if self.awaited.is_some() {
            desk.say(words::keys_awaits_the_password());
            return;
        }

        let Some((_, does)) = self.door else {
            return;
        };
        let post = desk.post();

        self.awaited = Some(errand);

        thread::spawn(move || post.send(Message::SystemSecurity(Asked::Done(does(errand)))));
    }

    #[cfg(test)]
    pub fn having(found: Found) -> Self {
        Self {
            found: Some(Box::new(found)),
            ..Self::default()
        }
    }

    fn wanted_of(&self, asked: Hardening) -> Option<i64> {
        match self.awaited {
            Some(HardeningErrand::Set(hardening, value)) if hardening == asked => Some(value),
            _ => None,
        }
    }
}

fn question_before(hardening: Hardening, value: i64) -> Option<Question<Message>> {
    let (title, about, yes) = match (hardening, value) {
        (Hardening::Tracing, 2..) => (
            words::hardening_tracing_ask(),
            words::hardening_tracing_ask_about(),
            words::hardening_restrict(),
        ),

        (Hardening::UserNamespaces, 0) => (
            words::hardening_user_namespaces_ask(),
            words::hardening_user_namespaces_ask_about(),
            common::turn_off(),
        ),

        (Hardening::Kexec, 1) => (
            words::hardening_kexec_ask(),
            words::hardening_kexec_ask_about(),
            common::turn_off(),
        ),

        _ => return None,
    };
    let does = Message::SystemSecurity(Asked::Do(HardeningErrand::Set(hardening, value)));

    Some(
        Question::new(title.to_owned(), about.to_owned(), yes, does)
            .or(common::cancel())
            .unless_sure(),
    )
}

fn told_of(trouble: &HardeningTrouble) -> Option<String> {
    eprintln!("vde-settings: system security was not changed: {trouble}");

    match trouble {
        HardeningTrouble::Dismissed => None,
        HardeningTrouble::NotAllowed => Some(words::hardening_failed_not_allowed().to_owned()),

        HardeningTrouble::SetElsewhere { file } => {
            Some(words::hardening_set_by(file.display().to_string()))
        }

        HardeningTrouble::NotOurs { file } => {
            Some(words::hardening_failed_not_ours(file.display().to_string()))
        }

        HardeningTrouble::NotSupported { .. } | HardeningTrouble::NoLockdown => {
            Some(words::hardening_not_in_this_kernel().to_owned())
        }

        HardeningTrouble::NoSystemd => Some(words::hardening_lockdown_no_systemd().to_owned()),

        HardeningTrouble::NoHelper
        | HardeningTrouble::NotKnown { .. }
        | HardeningTrouble::NotKept { .. }
        | HardeningTrouble::NotTaken { .. } => Some(words::hardening_failed().to_owned()),
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    fill_with(sheet, &app.system_security, &|key| app.fold(key));
}

fn fill_with(sheet: &mut Sheet, page: &SystemSecurity, fold: &dyn Fn(&str) -> Fold) {
    const BELOW: f32 = 8.0;

    let Some(found) = &page.found else {
        return;
    };
    let machine = &found.machine;
    let [boots, lockdown, signed, checks] = of_the_start(page, found);
    let weaknesses = weaknesses(machine.weaknesses.as_deref(), fold);

    let of_the_processor = [signed, checks]
        .into_iter()
        .chain(of_the_processor(machine))
        .collect();

    sheet.picture("", BELOW, summary(found));
    sheet.group("", vec![boots, lockdown, weaknesses]);

    let changeable = |all: &[Hardening]| -> Vec<Row> {
        all.iter()
            .map(|hardening| row_of(page, *hardening, found.stances.get(hardening)))
            .collect()
    };
    let opens = |area: Area, rows: Vec<Row>| {
        let loose = area.loose_in(found);
        let told = if loose == 0 {
            in_a_card::small(words::hardening_nothing_loose(), Tone::Faint)
        } else {
            in_a_card::small(words::hardening_could_be_stricter(loose), Tone::Warning)
        };
        let head = Head::of(area.name(), "", vec![told]).with_a_sign(area.sign());

        Row::opening(head, fold(area.key()), rows).only_to_open()
    };

    let all = Area::ALL
        .into_iter()
        .map(|area| match area {
            Area::Memory => opens(area, of_the_memory(machine)),
            _ => opens(area, changeable(area.holds())),
        })
        .collect::<Vec<_>>();
    let processor = Row::opening(
        Head::of(
            words::hardening_group_processor(),
            "",
            vec![in_a_card::small(
                words::hardening_nothing_loose(),
                Tone::Faint,
            )],
        )
        .with_a_sign(Icon::Processor),
        fold(PROCESSOR),
        of_the_processor,
    );

    sheet.group(
        words::hardening_protection(),
        std::iter::once(processor).chain(all).collect(),
    );

    if found.has_changes {
        let reset = Setting::Press {
            text: words::hardening_reset_button().to_owned(),
            means: Some(Message::SystemSecurity(Asked::Do(
                HardeningErrand::ResetAll,
            ))),
        };

        sheet.group(
            "",
            vec![row(
                words::hardening_reset(),
                words::hardening_reset_about(),
                reset,
            )],
        );
    }
}

fn summary(found: &Found) -> Element<Message> {
    const AROUND: f32 = 14.0;
    const BETWEEN: u16 = 14;

    let open = found
        .machine
        .weaknesses
        .iter()
        .flatten()
        .filter(|weakness| weakness.standing == Standing::Vulnerable)
        .count();
    let loose: usize = Area::ALL.iter().map(|area| area.loose_in(found)).sum();
    let is_well = open == 0 && found.machine.secure_boot != SecureBoot::Off;
    let title = if is_well {
        words::hardening_is_well_protected()
    } else {
        words::hardening_is_less_protected()
    };
    let about = if loose == 0 {
        words::hardening_nothing_loose().to_owned()
    } else {
        words::hardening_could_be_stricter(loose)
    };
    let folds: Vec<String> = Area::ALL
        .iter()
        .filter(|area| area.loose_in(found) > 0)
        .map(|area| area.key().to_owned())
        .collect();
    let show = (!folds.is_empty()).then(|| {
        in_a_card::button(
            "what could be stricter",
            words::hardening_show_them(),
            (Tone::Plain, None),
            Some(Message::Unfold(folds)),
        )
    });
    let (sign, is_lit) = if is_well {
        (Icon::Shield, true)
    } else {
        (Icon::Unshielded, false)
    };

    let parts = [
        in_a_card::dot(sign, is_lit),
        in_a_card::bold_words(title, about),
    ]
    .into_iter()
    .chain(show)
    .collect();

    vde_toolkit::Area {
        ground: Ground::Card,
        around: (AROUND, AROUND),
        ..vde_toolkit::Area::of("how well it is protected", Element::apart(BETWEEN, parts))
    }
    .into()
}

impl Area {
    const ALL: [Self; 5] = [
        Self::Kernel,
        Self::Apps,
        Self::Memory,
        Self::Files,
        Self::Network,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Kernel => words::hardening_group_kernel(),
            Self::Apps => words::hardening_group_apps(),
            Self::Memory => words::hardening_group_memory(),
            Self::Files => words::hardening_group_files(),
            Self::Network => words::hardening_group_network(),
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Kernel => "protection of the kernel",
            Self::Apps => "protection of apps",
            Self::Memory => "protection of the memory",
            Self::Files => "protection of shared folders",
            Self::Network => "protection of the network",
        }
    }

    const fn sign(self) -> Icon {
        match self {
            Self::Kernel => Icon::Terminal,
            Self::Apps => Icon::Package,
            Self::Memory => Icon::Memory,
            Self::Files => Icon::Folder,
            Self::Network => Icon::Globe,
        }
    }

    const fn holds(self) -> &'static [Hardening] {
        match self {
            Self::Kernel => &[
                Hardening::Tracing,
                Hardening::Performance,
                Hardening::Bpf,
                Hardening::KernelAddresses,
                Hardening::KernelMessages,
                Hardening::Kexec,
                Hardening::SysRq,
            ],
            Self::Apps => &[Hardening::UserNamespaces, Hardening::CoreDumps],
            Self::Memory => &[],
            Self::Files => &[Hardening::Links, Hardening::SharedFiles],
            Self::Network => &[
                Hardening::Redirects,
                Hardening::SourceRoutes,
                Hardening::ReversePath,
                Hardening::SynCookies,
            ],
        }
    }

    fn loose_in(self, found: &Found) -> usize {
        self.holds()
            .iter()
            .filter(|hardening| {
                found
                    .stances
                    .get(hardening)
                    .and_then(|stance| stance.now)
                    .is_some_and(|now| said::is_loose(**hardening, now))
            })
            .count()
    }
}

fn of_the_start(page: &SystemSecurity, found: &Found) -> [Row; 4] {
    let machine = &found.machine;
    let (boots, boots_about) = match machine.secure_boot {
        SecureBoot::On => (common::on(), words::hardening_secure_boot_about()),
        SecureBoot::Off => (common::off(), words::hardening_secure_boot_off_about()),

        SecureBoot::StartedByABios => (
            words::hardening_not_supported(),
            words::hardening_secure_boot_bios(),
        ),

        SecureBoot::NotSupported => (
            words::hardening_not_supported(),
            words::hardening_secure_boot_none(),
        ),
    };
    let (signed, signed_about) = match machine.needs_signed_modules {
        Some(true) => (
            words::hardening_signed_modules_required(),
            words::hardening_signed_modules_required_about(),
        ),

        Some(false) => (
            words::hardening_signed_modules_optional(),
            words::hardening_signed_modules_optional_about(),
        ),

        None => (
            words::hardening_not_supported(),
            words::hardening_not_in_this_kernel(),
        ),
    };
    let (checks, checks_about) = match machine.security_modules.as_deref() {
        Some([]) => (
            common::off(),
            words::hardening_security_modules_none().to_owned(),
        ),

        Some(all) => {
            let names: Vec<&str> = all.iter().map(|name| said::security_module(name)).collect();

            (
                common::on(),
                words::hardening_security_modules_about(names.join(", ")),
            )
        }

        None => (words::hardening_unknown(), String::new()),
    };

    [
        told(words::hardening_secure_boot(), boots_about, boots),
        locking::row_of(&found.lockdown, page.awaited),
        told(words::hardening_signed_modules(), signed_about, signed),
        told(words::hardening_security_modules(), &checks_about, checks),
    ]
}

fn of_the_processor(machine: &Machine) -> [Row; 3] {
    let supported = |has: bool, about: &'static str, yes: &'static str| {
        if has {
            (about, yes)
        } else {
            (
                words::hardening_not_in_this_computer(),
                words::hardening_not_supported(),
            )
        }
    };
    let (stacks_about, stacks) = supported(
        machine.has_shadow_stacks,
        words::hardening_shadow_stacks_about(),
        words::hardening_available(),
    );
    let (tracking_about, tracking) = supported(
        machine.tracks_branches,
        words::hardening_branch_tracking_about(),
        common::on(),
    );
    let (iommu, iommu_about) = match machine.iommu {
        Iommu::On => (common::on(), words::hardening_iommu_about()),

        Iommu::PassesThrough => (
            words::hardening_iommu_passthrough(),
            words::hardening_iommu_passthrough_about(),
        ),

        Iommu::Off => (common::off(), words::hardening_iommu_off_about()),
    };

    [
        told(words::hardening_shadow_stacks(), stacks_about, stacks),
        told(words::hardening_branch_tracking(), tracking_about, tracking),
        told(words::hardening_iommu(), iommu_about, iommu),
    ]
}

fn weaknesses(all: Option<&[Weakness]>, fold: &dyn Fn(&str) -> Fold) -> Row {
    let name = words::hardening_weaknesses();
    let Some(all) = all else {
        return told(name, "", words::hardening_unknown());
    };

    if all.is_empty() {
        return told(name, words::hardening_weaknesses_none(), common::none());
    }

    let open = all
        .iter()
        .filter(|weakness| weakness.standing != Standing::Mitigated)
        .count();
    let (about, tone) = if open == 0 {
        (
            words::hardening_weaknesses_mitigated(all.len()),
            Tone::Success,
        )
    } else {
        (
            words::hardening_weaknesses_open(all.len(), open),
            Tone::Warning,
        )
    };
    let (mitigated, others): (Vec<&Weakness>, Vec<&Weakness>) = all
        .iter()
        .partition(|weakness| weakness.standing == Standing::Mitigated);

    let each = others
        .into_iter()
        .chain(mitigated)
        .map(|weakness| {
            let standing = match weakness.standing {
                Standing::Mitigated => words::hardening_mitigated(),
                Standing::Vulnerable => words::hardening_vulnerable(),
                Standing::Unknown => words::hardening_unknown(),
            };

            told(&weakness.name, &weakness.said, standing)
        })
        .collect();
    let head = Head::of(name, "", vec![in_a_card::small(about.clone(), tone)]);

    let mut row = Row::opening(head, fold(WEAKNESSES), each);

    row.about = about;
    row
}

fn of_the_memory(machine: &Machine) -> Vec<Row> {
    let emptied = |name, about, is_on: Option<bool>| match is_on {
        Some(true) => told(name, about, common::on()),
        Some(false) => told(name, about, common::off()),

        None => told(
            name,
            words::hardening_memory_unknown(),
            words::hardening_unknown(),
        ),
    };

    vec![
        emptied(
            words::hardening_memory_given(),
            words::hardening_memory_given_about(),
            machine.empties_what_is_given,
        ),
        emptied(
            words::hardening_memory_freed(),
            words::hardening_memory_freed_about(),
            machine.empties_what_is_freed,
        ),
    ]
}

fn row_of(page: &SystemSecurity, hardening: Hardening, stance: Option<&Stance>) -> Row {
    let (name, explained) = said::name_and_about(hardening);

    let Some(stance) = stance else {
        let why = if hardening == Hardening::UserNamespaces {
            words::hardening_user_namespaces_unsupported()
        } else {
            words::hardening_not_in_this_kernel()
        };

        return told(name, why, words::hardening_not_supported());
    };

    let wanted = page.wanted_of(hardening);
    let shown = wanted.or(stance.now);
    let note = if wanted.is_some() {
        Some(words::keys_awaits_the_password().to_owned())
    } else if let Some(file) = &stance.set_by {
        Some(words::hardening_set_by(file.display().to_string()))
    } else if let Some(after) = stance.after_a_restart {
        Some(words::hardening_after_a_restart(said::value(
            hardening, after,
        )))
    } else {
        stance
            .holds_until_a_restart
            .then(|| words::hardening_until_a_restart().to_owned())
    };
    let about = note.map_or_else(
        || explained.to_owned(),
        |note| format!("{note} \u{b7} {explained}"),
    );

    let reset = stance
        .is_changed
        .then_some(Message::SystemSecurity(Asked::Do(HardeningErrand::Reset(
            hardening,
        ))));
    let element = Element::setting(
        name,
        &about,
        control(hardening, stance, (shown, wanted.is_some())),
        reset,
    );

    Row::of(name, &about, element)
}

fn control(
    hardening: Hardening,
    stance: &Stance,
    (shown, is_awaited): (Option<i64>, bool),
) -> Setting<Message> {
    let text = shown.map_or_else(
        || words::hardening_unknown().to_owned(),
        |value| said::value(hardening, value),
    );

    if stance.set_by.is_some() {
        return Setting::Told(text);
    }

    let chooses = move |value| Message::SystemSecurity(Asked::Choose(hardening, value));

    if let Some(shown) = shown
        && let [weaker, stronger] = stance.offered[..]
        && let Some(is_on) = said::is_on(hardening, shown)
    {
        let other = if said::is_on(hardening, weaker) == Some(is_on) {
            stronger
        } else {
            weaker
        };

        let turned = chooses(other);

        return if is_awaited {
            Setting::Turning { is_on, turned }
        } else {
            Setting::Switch { is_on, turned }
        };
    }

    let offered = stance
        .offered
        .iter()
        .map(|&value| (said::value(hardening, value), chooses(value)))
        .collect();

    drops(text, offered)
}

fn drops(text: String, offered: Vec<(String, Message)>) -> Setting<Message> {
    let chosen = offered.iter().position(|(name, _)| *name == text);

    match value_of(offered, chosen) {
        Setting::Drops { drops, .. } => Setting::Drops { text, drops },
        other => other,
    }
}

fn told(name: &str, about: &str, said: &str) -> Row {
    row(name, about, Setting::Told(said.to_owned()))
}

fn row(name: &str, about: &str, control: Setting<Message>) -> Row {
    Row::of(name, about, Element::setting(name, about, control, None))
}

#[cfg(test)]
pub mod tests;
