use vde_printing::{
    Activity, Cause, Chosen, Colour, Found, Hold, Job, JobState, Level, Paper, Printer, Quality,
    Reached, Severity, Sides, Stuff, Subject, Supply, Tray, Trouble, Whose,
};
use vde_toolkit::Tone;
use vde_words::numbers;
use vde_work::PrintingTrouble;

use crate::words;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub told: String,
    pub tone: Tone,
}

pub fn shortened(text: &str) -> String {
    const LONGEST: usize = 60;

    cut_at(text, LONGEST)
}

pub fn cut_at(text: &str, longest: usize) -> String {
    if text.chars().count() <= longest {
        return text.to_owned();
    }

    let kept: String = text.chars().take(longest).collect();

    format!("{}…", kept.trim_end())
}

pub fn trouble(trouble: &Trouble, printer: &Printer) -> Option<Standing> {
    let has_toner = printer
        .supplies
        .iter()
        .any(|supply| supply.stuff == Stuff::Toner);

    let told = match &trouble.cause {
        Cause::PaperLow => words::printers_paper_low(),
        Cause::PaperOut => words::printers_paper_out(),
        Cause::PaperJam => words::printers_paper_jam(),
        Cause::CoverOpen => words::printers_cover_open(),
        Cause::InkLow if has_toner => words::printers_toner_low(),
        Cause::InkLow => words::printers_ink_low(),
        Cause::InkOut if has_toner => words::printers_toner_out(),
        Cause::InkOut => words::printers_ink_out(),
        Cause::SignInNeeded => words::printers_sign_in(),
        Cause::Paused => return None,
        _ if trouble.severity == Severity::Note => return None,
        Cause::NotReached => words::printers_not_reached(),
        Cause::Written(_) => words::printers_needs_attention(),
    };
    let tone = match trouble.severity {
        Severity::Error => Tone::Danger,
        Severity::Warning => Tone::Warning,
        Severity::Note => Tone::Faint,
    };

    Some(Standing {
        told: told.to_owned(),
        tone,
    })
}

pub fn troubles(printer: &Printer) -> Vec<Standing> {
    let mut all: Vec<Standing> = Vec::new();

    for one in &printer.troubles {
        if let Some(standing) = trouble(one, printer)
            && !all.iter().any(|known| known.told == standing.told)
        {
            all.push(standing);
        }
    }

    all
}

pub fn activity(printer: &Printer) -> String {
    let told = match printer.activity {
        Activity::Stopped => words::printers_paused(),
        Activity::Printing => words::printers_printing(),
        Activity::Ready if !printer.takes_jobs => words::printers_takes_no_jobs(),

        Activity::Ready if printer.jobs_waiting > 0 => {
            return words::printers_waiting(printer.jobs_waiting);
        }

        Activity::Ready => words::printers_ready(),
    };

    told.to_owned()
}

pub fn standing(printer: &Printer) -> Standing {
    let worst = printer
        .troubles
        .iter()
        .find_map(|one| Some((one.severity, trouble(one, printer)?)));

    let is_busy = printer.activity != Activity::Ready;

    match worst {
        Some((Severity::Error, standing)) => standing,
        Some((Severity::Warning, standing)) if !is_busy => standing,

        _ => Standing {
            told: activity(printer),
            tone: Tone::Faint,
        },
    }
}

pub fn about_found(found: &Found) -> String {
    let way = match found.reached {
        Reached::ByCable => Some(words::printers_by_cable().to_owned()),
        Reached::OnThisComputer => Some(words::printers_on_this_computer().to_owned()),
        Reached::OverTheNetwork => None,
    };
    let model = found.model.clone().filter(|model| *model != found.called);

    [model, found.place.clone(), way]
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .map(|part| shortened(&part))
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn group_of_the_supplies(supplies: &[Supply]) -> &'static str {
    let has = |stuff: Stuff| supplies.iter().any(|supply| supply.stuff == stuff);

    if has(Stuff::Ink) {
        words::printers_ink()
    } else if has(Stuff::Toner) {
        words::printers_toner()
    } else {
        words::printers_supplies()
    }
}

pub fn name_of_a_supply(supply: &Supply) -> String {
    let instead = match supply.stuff {
        Stuff::Ink => words::printers_ink(),
        Stuff::Toner => words::printers_toner(),
        Stuff::Waste => words::printers_waste(),
        Stuff::Other => words::printers_supply(),
    };

    supply
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| instead.to_owned())
}

pub fn level(supply: &Supply) -> String {
    match supply.level {
        Level::Unknown => words::printers_level_unknown().to_owned(),
        Level::SomeLeft => words::printers_some_left().to_owned(),

        Level::Percent(share) => {
            let share = numbers().whole(u64::from(share));

            match supply.stuff {
                Stuff::Waste => words::printers_level_full(share),
                _ if supply.wants_care => words::printers_level_low(share),
                _ => words::printers_level(share),
            }
        }
    }
}

pub fn document(job: &Job) -> String {
    job.document
        .clone()
        .filter(|document| !document.trim().is_empty())
        .unwrap_or_else(|| words::printers_job_hidden().to_owned())
}

pub fn job(job: &Job) -> String {
    let state = match &job.state {
        JobState::Held(Hold::UntilSignedIn) => words::printers_job_needs_sign_in().to_owned(),
        JobState::Held(_) => words::printers_job_held().to_owned(),
        JobState::Stopped => words::printers_job_stopped().to_owned(),

        JobState::Printing => match job.pages {
            Some(pages) if (1..=pages).contains(&job.pages_printed) => {
                words::printers_job_printing_page(
                    numbers().whole(u64::from(job.pages_printed)),
                    numbers().whole(u64::from(pages)),
                )
            }

            _ => words::printers_job_printing().to_owned(),
        },

        JobState::Waiting | JobState::Done | JobState::Cancelled | JobState::Failed => {
            words::printers_job_waiting().to_owned()
        }
    };

    match &job.whose {
        Whose::Mine => state,
        Whose::Other(name) => format!("{state} · {}", shortened(name)),
        Whose::Hidden => format!("{state} · {}", words::printers_job_of_another()),
    }
}

pub fn subject(about: Subject) -> &'static str {
    match about {
        Subject::Paper => words::printers_paper(),
        Subject::Sides => words::printers_sides(),
        Subject::Colour => words::printers_colour(),
        Subject::Quality => words::printers_quality(),
        Subject::Tray => words::printers_tray(),
    }
}

pub fn chosen(chosen: &Chosen) -> String {
    let told = match chosen {
        Chosen::Paper(Paper { name, .. }) => return shortened(name),
        Chosen::Tray(tray) => return self::tray(tray),

        Chosen::Sides(Sides::One) => words::printers_sides_one(),
        Chosen::Sides(Sides::BothTurnedOverTheLongEdge) => words::printers_sides_long(),
        Chosen::Sides(Sides::BothTurnedOverTheShortEdge) => words::printers_sides_short(),

        Chosen::Colour(Colour::AsTheDocumentIs) => words::printers_colour_document(),
        Chosen::Colour(Colour::InColour) => words::printers_colour_on(),
        Chosen::Colour(Colour::Monochrome) => words::printers_colour_off(),

        Chosen::Quality(Quality::Draft) => words::printers_quality_draft(),
        Chosen::Quality(Quality::Normal) => words::printers_quality_normal(),
        Chosen::Quality(Quality::Best) => words::printers_quality_best(),
    };

    told.to_owned()
}

fn tray(tray: &Tray) -> String {
    let told = match tray {
        Tray::Automatic => words::printers_tray_automatic(),
        Tray::Main => words::printers_tray_main(),
        Tray::Manual => words::printers_tray_manual(),
        Tray::Top => words::printers_tray_top(),
        Tray::Middle => words::printers_tray_middle(),
        Tray::Bottom => words::printers_tray_bottom(),
        Tray::Side => words::printers_tray_side(),
        Tray::Envelopes => words::printers_tray_envelopes(),
        Tray::Photos => words::printers_tray_photos(),
        Tray::LargeCapacity => words::printers_tray_large(),
        Tray::Numbered(number) => return words::printers_tray_numbered(number),
        Tray::Written(name) => return shortened(name),
    };

    told.to_owned()
}

pub fn failed(trouble: &PrintingTrouble) -> Option<&'static str> {
    Some(match trouble {
        PrintingTrouble::Dismissed => return None,

        PrintingTrouble::NotAllowed | PrintingTrouble::SignInNeeded => {
            words::printers_failed_not_allowed()
        }

        PrintingTrouble::NameTaken => words::printers_failed_name_taken(),
        PrintingTrouble::NotAnAddress => words::printers_address_wrong(),
        PrintingTrouble::NotReached { .. } => words::printers_failed_not_reached(),
        PrintingTrouble::NoSuchPrinter => words::printers_failed_gone(),
        PrintingTrouble::NoSuchJob(_) => words::printers_failed_job_gone(),
        PrintingTrouble::NotAChoice => words::printers_failed_not_offered(),
        PrintingTrouble::TakesNoJobs => words::printers_takes_no_jobs(),
        PrintingTrouble::NoService => words::printers_not_running(),

        PrintingTrouble::NoHelper
        | PrintingTrouble::NotAName
        | PrintingTrouble::NotAText
        | PrintingTrouble::NotAJob(_)
        | PrintingTrouble::NotPossible { .. }
        | PrintingTrouble::Refused { .. }
        | PrintingTrouble::NoAnswer
        | PrintingTrouble::NotKept => words::printers_failed(),
    })
}
