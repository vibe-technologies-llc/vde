use vde_toolkit::{Element, Setting, widgets::Question};
use vde_words::common;
use vde_work::{HardeningErrand, Lockdown, LockdownStance, LockedBy, NotHeld, SKIPPED_BY};

use super::{Asked, drops, said, told};
use crate::{Message, sheet::Row, words};

pub fn row_of(stance: &LockdownStance, awaited: Option<HardeningErrand>) -> Row {
    let name = words::hardening_lockdown();
    let Some(now) = stance.now else {
        return told(
            name,
            words::hardening_not_in_this_kernel(),
            words::hardening_not_supported(),
        );
    };

    let wanted = match awaited {
        Some(HardeningErrand::Lockdown(level)) => Some(level),
        _ => None,
    };
    let note = if wanted.is_some() {
        Some(words::keys_awaits_the_password().to_owned())
    } else {
        note_on(stance)
    };
    let is_ours = stance.is_changed && note.is_none();
    let explained = match now {
        Lockdown::Off => words::hardening_lockdown_off_about(),
        Lockdown::Integrity if is_ours => words::hardening_lockdown_integrity_early(),
        Lockdown::Confidentiality if is_ours => words::hardening_lockdown_confidentiality_early(),
        Lockdown::Integrity => words::hardening_lockdown_integrity_about(),
        Lockdown::Confidentiality => words::hardening_lockdown_confidentiality_about(),
    };
    let about = note.map_or_else(
        || explained.to_owned(),
        |note| format!("{note} \u{b7} {explained}"),
    );

    let text = said::lockdown(wanted.unwrap_or(now)).to_owned();
    let control = if stance.offered.len() > 1 {
        let offered = stance
            .offered
            .iter()
            .map(|&level| {
                (
                    said::lockdown(level).to_owned(),
                    Message::SystemSecurity(Asked::Lock(level)),
                )
            })
            .collect();

        drops(text, offered)
    } else {
        Setting::Told(text)
    };
    let reset = stance
        .is_changed
        .then_some(does(HardeningErrand::Lockdown(Lockdown::Off)));

    Row::of(name, &about, Element::setting(name, &about, control, reset))
}

fn note_on(stance: &LockdownStance) -> Option<String> {
    if let Some(file) = &stance.not_ours {
        return Some(words::hardening_set_by(file.display().to_string()));
    }

    if let Some(why) = stance.not_held {
        return Some(match why {
            NotHeld::Skipped => words::hardening_lockdown_skipped(SKIPPED_BY),
            NotHeld::Failed(level) => words::hardening_lockdown_not_held(said::lockdown(level)),
        });
    }

    if let Some(after) = stance.after_a_restart {
        return Some(words::hardening_after_a_restart(said::lockdown(after)));
    }

    let note = match stance.locked_by {
        Some(LockedBy::CommandLine) => words::hardening_lockdown_by_command_line(),
        Some(LockedBy::Kernel) => words::hardening_lockdown_by_kernel(),
        Some(LockedBy::SecureBoot) => words::hardening_lockdown_by_secure_boot(),
        Some(LockedBy::SomethingElse) => words::hardening_lockdown_by_something_else(),
        None if !stance.has_systemd => words::hardening_lockdown_no_systemd(),

        None => return None,
    };

    Some(note.to_owned())
}

pub fn question_before(
    level: Lockdown,
    stance: &LockdownStance,
    can_hibernate: bool,
) -> Option<Question<Message>> {
    let now = stance.now?;
    let next = stance.after_a_restart.unwrap_or(now);

    if level <= now.min(next) {
        return None;
    }

    let drivers = said::drivers(&stance.unsigned_modules);
    let is_graphics_lost = !stance.unsigned_graphics.is_empty();
    let is_raised = now != Lockdown::Off && level > now;

    let (title, about, yes) = if is_graphics_lost {
        (
            words::hardening_lockdown_ask_graphics(),
            words::hardening_lockdown_ask_graphics_about(
                said::drivers(&stance.unsigned_graphics),
                SKIPPED_BY,
            ),
            words::hardening_lockdown_turn_on_anyway(),
        )
    } else if is_raised {
        (
            words::hardening_lockdown_ask_raise(),
            words::hardening_lockdown_ask_about(SKIPPED_BY),
            words::hardening_lockdown_raise(),
        )
    } else {
        (
            words::hardening_lockdown_ask(),
            words::hardening_lockdown_ask_about(SKIPPED_BY),
            words::hardening_lockdown_turn_on(),
        )
    };

    let hibernation = (can_hibernate && now == Lockdown::Off)
        .then(|| words::hardening_lockdown_stops_hibernation().to_owned());
    let tracing = (level == Lockdown::Confidentiality)
        .then(|| words::hardening_lockdown_stops_tracing().to_owned());
    let loaded = (!drivers.is_empty()).then(|| words::hardening_lockdown_stops_loaded(drivers));
    let until = is_graphics_lost.then(|| words::hardening_lockdown_until_a_restart().to_owned());

    let lines = [
        until,
        hibernation,
        tracing,
        Some(words::hardening_lockdown_stops_drivers().to_owned()),
        loaded,
    ]
    .into_iter()
    .flatten()
    .flat_map(|stops| in_lines(&stops));

    Some(
        Question::new(
            title.to_owned(),
            about,
            yes,
            does(HardeningErrand::Lockdown(level)),
        )
        .or(common::cancel())
        .showing(lines)
        .unless_sure(),
    )
}

const fn does(errand: HardeningErrand) -> Message {
    Message::SystemSecurity(Asked::Do(errand))
}

fn in_lines(text: &str) -> Vec<String> {
    const WIDEST: usize = 46;

    let mut lines: Vec<String> = Vec::new();

    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + word.chars().count() < WIDEST => {
                line.push(' ');
                line.push_str(word);
            }

            _ => lines.push(word.to_owned()),
        }
    }

    lines
}
