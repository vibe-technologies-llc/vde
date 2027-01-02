use std::{fs, io, sync::LazyLock};

use parking_lot::Mutex;
use vde_drives::{Disk, Move};
use vde_toolkit::config::state_file;

const KEPT_AT: &str = "drives/moves";

static NOTING: LazyLock<Mutex<()>> = LazyLock::new(Mutex::default);

pub fn left() -> Vec<Move> {
    state_file(KEPT_AT)
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|text| told_by(&text))
        .unwrap_or_default()
}

pub fn notes(of: &Move, now: Option<&Move>) -> io::Result<()> {
    changes(|all| is_noted(all, of, now))
}

pub fn forgets_those_on(disk: &Disk) -> io::Result<()> {
    let _noting = NOTING.lock();

    if left().iter().any(|left| left.is_on(disk)) {
        keeps(|all| all.retain(|left| !left.is_on(disk)))
    } else {
        Ok(())
    }
}

fn changes(change: impl FnOnce(&mut Vec<Move>)) -> io::Result<()> {
    let _noting = NOTING.lock();

    keeps(change)
}

fn keeps(change: impl FnOnce(&mut Vec<Move>)) -> io::Result<()> {
    let path = state_file(KEPT_AT).ok_or(io::ErrorKind::NotFound)?;
    let mut all = left();

    change(&mut all);

    let text: String = all
        .iter()
        .map(|left| format!("{}\n", left.written()))
        .collect();

    vde_programs::written_whole(&path, &text)?;
    fs::File::open(path.parent().ok_or(io::ErrorKind::NotFound)?)?.sync_all()
}

fn told_by(text: &str) -> Vec<Move> {
    text.lines().filter_map(Move::read).collect()
}

fn is_noted(all: &mut Vec<Move>, of: &Move, now: Option<&Move>) {
    all.retain(|left| left.identity != of.identity);
    all.extend(now.cloned());
}

#[cfg(test)]
mod tests {
    use vde_drives::Move;

    use super::{is_noted, told_by};

    fn moving(identity: &str, done: u64) -> Move {
        Move {
            identity: identity.to_owned(),
            drive: 1_000,
            number: 2,
            from: 40,
            to: 20,
            size: 90,
            done,
        }
    }

    #[test]
    fn a_move_is_noted_once_however_far_it_is_and_gone_once_it_is_done() {
        let (one, other) = (moving("a-1", 0), moving("b-2", 30));
        let mut all = vec![other.clone()];

        is_noted(&mut all, &one, Some(&one));
        is_noted(&mut all, &one, Some(&moving("a-1", 60)));

        assert_eq!(all, [other.clone(), moving("a-1", 60)]);

        is_noted(&mut all, &one, None);

        assert_eq!(all, [other]);
    }

    #[test]
    fn notes_that_make_no_sense_are_passed_over() {
        let kept = moving("a-1", 60);
        let text = format!("nonsense\n{}\n1 2\n", kept.written());

        assert_eq!(told_by(&text), [kept]);
    }
}
