use std::{
    io::stdin,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::Arc,
    thread,
};

use parking_lot::Mutex;
use rustix::net::sockopt::socket_acceptconn;
use vde_kin::{Kin, Session};
use vde_vault::{Change, Line, Place, Reply, Request, RingChange, opened_door};

use crate::{
    error::{Error, Result},
    safe::{Opened, Refusal, Safe},
};

pub fn attended(
    path: &Path,
    safe: Arc<Mutex<Safe>>,
    locks_with_the_screen: fn() -> bool,
) -> Result<()> {
    let door = match handed_over(stdin(), path) {
        Some(door) => door,
        None => opened_door(path).map_err(|source| Error::NoDoor { source })?,
    };

    thread::spawn(move || {
        let mut session = Session::of_this_process();

        for stream in door_of(&door) {
            if session.knows(&stream) == Kin::Stranger {
                eprintln!("vde-secrets: a program that is not of VDE was at the door");
                continue;
            }

            let safe = Arc::clone(&safe);

            thread::spawn(move || serves(Line::over(stream), &safe, locks_with_the_screen));
        }
    });
    Ok(())
}

fn handed_over(by: impl AsFd, path: &Path) -> Option<UnixListener> {
    let held = by.as_fd();

    if !socket_acceptconn(held).unwrap_or(false) {
        return None;
    }

    let door: OwnedFd = held.try_clone_to_owned().ok()?;

    Some(UnixListener::from(door)).filter(|door| {
        door.local_addr()
            .is_ok_and(|at| at.as_pathname() == Some(path))
    })
}

fn door_of(door: &UnixListener) -> impl Iterator<Item = UnixStream> {
    door.incoming().filter_map(|stream| {
        stream
            .inspect_err(|error| eprintln!("vde-secrets: nobody came through the door: {error}"))
            .ok()
    })
}

fn serves(mut line: Line, safe: &Mutex<Safe>, locks_with_the_screen: fn() -> bool) {
    while let Ok(request) = line.hears::<Request>() {
        if request == Request::Watches {
            tells_of_changes(&mut line, safe);
            return;
        }

        let reply = answer(&mut safe.lock(), request, locks_with_the_screen);

        if line.says(&reply).is_err() {
            return;
        }
    }
}

fn tells_of_changes(line: &mut Line, safe: &Mutex<Safe>) {
    let news = safe.lock().listens();

    while news.recv_blocking().is_ok() {
        while news.try_recv().is_ok() {}

        if line.says(&Reply::Changed).is_err() {
            return;
        }
    }
}

pub fn answer(safe: &mut Safe, request: Request, locks_with_the_screen: fn() -> bool) -> Reply {
    let done = match request {
        Request::Stands => return Reply::Stands(safe.stands()),

        Request::Opens {
            recipe,
            key,
            is_checked,
        } => safe
            .opens(recipe, &key, is_checked)
            .map(|opened| match opened {
                Opened::Open => Reply::Done,
                Opened::WrongKey => Reply::WrongKey,
            }),

        Request::BeginsAnew => safe.begins_anew().map(|_| Reply::Done),
        Request::Closes => safe.closes().map(|()| Reply::Done),

        Request::ScreenIsLocked => {
            if locks_with_the_screen() {
                safe.shuts_for_now(true);
                safe.closes().map(|()| Reply::Done)
            } else {
                Ok(Reply::Done)
            }
        }

        Request::ScreenIsOpen => {
            safe.shuts_for_now(false);
            Ok(Reply::Done)
        }

        Request::Lists => safe.listed().map(Reply::Listed),

        Request::Reveals(place) => {
            safe.is_used();
            safe.item(&place)
                .map(|item| Reply::Revealed(item.value.clone()))
        }

        Request::Changes { place, change } => changed(safe, &place, change).map(|()| Reply::Done),
        Request::AddsARing { label } => safe.adds_a_ring(&label, false, "").map(|_| Reply::Done),

        Request::ChangesTheRing { ring, change } => match change {
            RingChange::Label(label) => safe.names_the_ring(&ring, &label),
            RingChange::IsTheUsual => safe.makes_usual(&ring),
            RingChange::IsRemoved => safe.removes_the_ring(&ring),
        }
        .map(|()| Reply::Done),

        Request::Rules { program, rule } => safe
            .rules(|content| content.is_ruled(program, rule))
            .map(|()| Reply::Done),

        Request::ForgetsTheOwn { program } => safe
            .rules(|content| {
                content.own.remove(&program);
            })
            .map(|()| Reply::Done),

        Request::ForgetsWhatWasRead => safe
            .rules(vde_vault::Content::forgets_what_was_read)
            .map(|()| Reply::Done),

        Request::AsksBeforeReading(asks) => safe
            .rules(|content| content.asks = Some(asks))
            .map(|()| Reply::Done),

        Request::HeedIsTaken => safe
            .rules(|content| content.heed = None)
            .map(|()| Reply::Done),

        Request::Copies { recipe, key } => safe.copied(recipe, &key).map(Reply::Copied),

        Request::BringsBack { copy, key } => safe
            .brings_back(&copy, &key)
            .map(|many| Reply::BroughtBack { many }),

        Request::BeginsWithACopy {
            copy,
            key,
            recipe,
            login,
        } => safe
            .begins_with_a_copy(&copy, &key, (recipe, &login))
            .map(|many| Reply::BroughtBack { many }),

        Request::HasMoved { program, to } => safe.has_moved(&program, &to).map(|()| Reply::Done),

        Request::Watches => Ok(Reply::Done),
    };

    done.unwrap_or_else(|refusal| match refusal {
        Refusal::Closed => Reply::IsClosed,
        Refusal::NotThere => Reply::IsNotThere,
        Refusal::Vault(vde_vault::Error::WrongKey) => Reply::WrongKey,

        other => {
            eprintln!("vde-secrets: {other}");
            Reply::Failed {
                why: other.to_string(),
            }
        }
    })
}

fn changed(safe: &mut Safe, place: &Place, change: Change) -> std::result::Result<(), Refusal> {
    match change {
        Change::Label(label) => safe.changes(place, |item| item.label = label),
        Change::Value(value) => safe.changes(place, |item| item.value = value),
        Change::MovesTo(ring) => safe.moves(place, &ring),
        Change::IsForgotten => safe.forgets(place),

        Change::IsNoLongerReadBy(program) => safe.changes(place, |item| {
            item.readers.remove(&program);
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::net::{UnixListener, UnixStream},
        process,
    };

    use super::handed_over;

    #[test]
    fn the_door_that_the_session_opened_is_taken_and_nothing_else_is() {
        let folder = env::temp_dir().join(format!("vde-secrets-door-{}", process::id()));
        let path = folder.join("vde-secrets");

        fs::create_dir_all(&folder).unwrap();

        let door = UnixListener::bind(&path).unwrap();
        let taken = handed_over(&door, &path).unwrap();
        let _come = UnixStream::connect(&path).unwrap();

        assert!(taken.accept().is_ok());
        assert!(handed_over(&door, &folder.join("another")).is_none());
        assert!(handed_over(UnixStream::pair().unwrap().0, &path).is_none());
        assert!(handed_over(fs::File::open("/dev/null").unwrap(), &path).is_none());

        fs::remove_dir_all(folder).unwrap();
    }
}
