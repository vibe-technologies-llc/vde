mod again;
mod app;
mod asked;
mod asking;
mod before;
mod blinking;
#[cfg(test)]
mod cell_pictures;
mod cells;
#[cfg(test)]
mod drawn_as_designed;
mod early;
mod elsewhere;
mod errand;
mod error;
mod flood;
mod keeper;
mod kept;
mod keybinds;
mod labels;
mod opening;
mod outside;
mod pane;
mod paned;
#[cfg(test)]
mod pictures;
mod remote;
mod schemes;
mod searching;
mod shell;
mod shells;
mod things;
mod transfer;
mod view;
mod waiting;
mod words;

use std::{
    env,
    io::{self, IsTerminal},
    os::unix::net::UnixStream,
    process::ExitCode,
    sync::Arc,
};

use vde_toolkit::{Arrival, Started, config::Settings};

use crate::{
    app::{AGAIN, Terminals},
    asked::{Asked, HELP, Start, TOKEN},
    asking::Rooms,
    early::ComesEarly,
    errand::{Asker, Awaited, Does, Errand},
    error::{Error, Result},
    keeper::{Keeper, Places},
    outside::Session,
};

fn main() -> ExitCode {
    vde_toolkit::config::speak();

    match done() {
        Ok(code) => code,
        Err(error) => vde_core::outcome("vde-terminal", Err(error)),
    }
}

fn done() -> Result<ExitCode> {
    match Asked::by(env::args_os().skip(1))? {
        Asked::Open(start) => {
            let may_join = !io::stdin().is_terminal();
            let asks_for_nothing = start == Start::default();

            runs(
                (start.asked_in(env::current_dir().ok()), asks_for_nothing),
                may_join,
                None,
            )
        }

        Asked::Ask(errand) => asks(errand),

        Asked::Help => {
            print!("{HELP}");
            Ok(ExitCode::SUCCESS)
        }

        Asked::Version => {
            println!("vde-terminal {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn asks(errand: Errand) -> Result<ExitCode> {
    let here = |start: Start| {
        start
            .asked_in(env::current_dir().ok())
            .with_what_surrounds_us()
    };
    let errand = Errand {
        does: match errand.does {
            Does::OpenAWindow(start) => Does::OpenAWindow(here(start)),

            Does::OpenATab { beside, start } => Does::OpenATab {
                beside,
                start: here(start),
            },

            does => does,
        },
        token: env::var(TOKEN).ok().filter(|token| !token.is_empty()),
        ..errand
    };
    let place = asking::place().ok_or(Error::NotRunning)?;

    match (asking::asks(&place, &errand, io::stdout()), &errand.does) {
        (
            Err(Error::NotRunning),
            Does::OpenAWindow(start)
            | Does::OpenATab {
                beside: None,
                start,
            },
        ) => runs((start.clone(), false), true, Some(&errand)),

        (answered, _) => answered,
    }
}

fn runs(
    (start, asks_for_nothing): (Start, bool),
    may_join: bool,
    errand: Option<&Errand>,
) -> Result<ExitCode> {
    let start = if may_join {
        start.with_what_surrounds_us()
    } else {
        start
    };
    let again = if asks_for_nothing { AGAIN } else { "" };
    let said = format!("{again}{}", start.said());
    let alone = if may_join {
        match Started::as_the_only("vde-terminal", &said) {
            Ok(Started::Already) => return Ok(ExitCode::SUCCESS),
            Ok(Started::Alone(alone)) => Some(alone),

            Err(error) => {
                eprintln!("vde-terminal: it runs on its own: {error}");
                None
            }
        }
    } else {
        None
    };

    before::takes_over_what_was_set_in_vibeterm();

    let keeper = alone.as_ref().and_then(|_| kept_in(Places::usual()?));
    let early = ComesEarly::starting(
        &start,
        keeper
            .as_ref()
            .filter(|_| asks_for_nothing)
            .and_then(|keeper| keeper.waits_first()),
    );

    let rooms = Arc::<Rooms>::default();
    let place = asking::place().filter(|_| alone.is_some());

    if let Some(place) = &place
        && let Err(error) = asking::listens(place, Arc::clone(&rooms))
    {
        eprintln!("vde-terminal: it cannot be asked from outside: {error}");
    }

    let waited = errand
        .filter(|errand| errand.waits)
        .and_then(|errand| Some((errand, UnixStream::pair().ok()?)))
        .and_then(|(errand, (ours, theirs))| {
            let asker = Asker::over(theirs).ok()?;
            let ticket = rooms.ticket_for(Awaited { asker, waits: true });

            Some((errand, ours, ticket))
        });
    let ticket = waited.as_ref().map(|(_, _, ticket)| *ticket);
    let said = format!("{again}{}", Start { ticket, ..start }.said());

    let ended = vde_toolkit::run_in_a_house(alone, said, move |arrival| match arrival {
        Arrival::Asked(said) => {
            let ticket = Start::heard(&said).ticket;

            Terminals::asked(&said, keeper.as_ref(), early.taken())
                .remembering_its_size()
                .telling(Session::default())
                .lodged_in(&rooms, ticket)
        }

        Arrival::Moved(parcel) => Terminals::welcoming(parcel)
            .kept_by(keeper.as_ref())
            .telling(Session::default())
            .lodged_in(&rooms, None),
    });

    if let Some(place) = &place {
        asking::stops_listening(place);
    }

    ended?;

    waited.map_or(Ok(ExitCode::SUCCESS), |(errand, ours, _)| {
        asking::answered(ours, errand, io::stdout())
    })
}

fn kept_in(places: Places) -> Option<Arc<Keeper>> {
    let settings = Settings::load().unwrap_or_default();
    let keeper = Arc::new(Keeper::over(places, settings.terminal.restores));

    keeper.saves_by_itself();
    Some(keeper)
}
