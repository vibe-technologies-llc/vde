use std::{
    path::{Path, PathBuf},
    slice,
};

use vde_programs::{Entry, FOLDER, Mimes, Openers, holds_text, is_a_program};
use vde_toolkit::said_to_a_new_program;

use crate::{
    error::{Error, Result},
    things::{Spot, scheme_of},
};

const TEXT: &str = "text/plain";
const PLACES: [&str; 4] = ["%F", "%f", "%U", "%u"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Itself,
    OnlyItsFolder,
}

pub fn visit(address: &str) -> Result<()> {
    let scheme = scheme_of(address).unwrap_or_default().to_lowercase();
    let openers = Openers::load();
    let mimes = Mimes::load();

    let program = openers
        .of(&format!("x-scheme-handler/{scheme}"), &mimes)
        .first()
        .copied()
        .ok_or(Error::NothingOpensLinks { scheme })?;

    Ok(vde_programs::visit(
        program,
        address,
        &said_to_a_new_program(),
    )?)
}

pub fn open(spot: &Spot) -> Result<Opened> {
    let openers = Openers::load();
    let mimes = Mimes::load();
    let kind = mimes.of_a_file(&spot.path);

    let is_text = spot.path.is_file() && holds_text(&spot.path);
    let may_run = is_a_program(&mimes, &kind);

    if may_run && !is_text {
        show(&spot.path)?;
        return Ok(Opened::OnlyItsFolder);
    }

    let usual = openers
        .of(if may_run { TEXT } else { &kind }, &mimes)
        .first()
        .copied();
    let editor = || openers.of(TEXT, &mimes).first().copied();

    let program = if is_text && spot.line.is_some() {
        usual
            .filter(|program| at_a_line(program, spot).is_some())
            .or_else(editor)
    } else {
        usual.or_else(|| is_text.then(editor).flatten())
    };

    let Some(program) = program else {
        show(&spot.path)?;
        return Ok(Opened::OnlyItsFolder);
    };

    let led = at_a_line(program, spot);

    start(led.as_ref().unwrap_or(program), &spot.path)?;
    Ok(Opened::Itself)
}

pub fn show(path: &Path) -> Result<()> {
    let openers = Openers::load();
    let mimes = Mimes::load();

    let files = openers
        .of(FOLDER, &mimes)
        .first()
        .copied()
        .ok_or(Error::NothingOpensFolders)?;

    if name_of(files) == "vde-files" {
        return start(&saying(files, "--show %f"), path);
    }

    start(
        files,
        path.parent().filter(|_| !path.is_dir()).unwrap_or(path),
    )
}

fn start(program: &Entry, path: &Path) -> Result<()> {
    let path: PathBuf = path.to_owned();

    Ok(vde_programs::open(
        program,
        slice::from_ref(&path),
        &said_to_a_new_program(),
    )?)
}

fn at_a_line(program: &Entry, spot: &Spot) -> Option<Entry> {
    let line = spot.line?;
    let column = spot.column.unwrap_or(1);

    let words = match name_of(program) {
        "vde-editor" | "gedit" | "gnome-text-editor" | "micro" | "kak" | "emacs"
        | "emacsclient" => format!("+{line}:{column} %f"),

        "nano" => format!("+{line},{column} %f"),
        "vi" | "vim" | "nvim" | "gvim" | "less" => format!("+{line} %f"),
        "kate" | "kwrite" => format!("-l {line} -c {column} %f"),

        "code" | "code-insiders" | "codium" | "vscodium" | "cursor" | "windsurf" => {
            format!("--goto %f:{line}:{column}")
        }

        "hx" | "helix" | "zed" | "zeditor" | "subl" | "sublime_text" => {
            format!("%f:{line}:{column}")
        }

        _ => return None,
    };

    PLACES
        .iter()
        .any(|place| program.command.contains(place))
        .then(|| saying(program, &words))
}

fn saying(program: &Entry, words: &str) -> Entry {
    let command = PLACES
        .iter()
        .find(|place| program.command.contains(**place))
        .map_or_else(
            || format!("{} {words}", program.command),
            |place| program.command.replacen(place, words, 1),
        );

    Entry {
        command,
        ..program.clone()
    }
}

fn name_of(program: &Entry) -> &str {
    let first = program
        .command
        .split_whitespace()
        .next()
        .unwrap_or_default();

    first
        .trim_matches('"')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use vde_programs::Entry;

    use super::{at_a_line, saying};
    use crate::things::Spot;

    fn told(command: &str) -> Option<String> {
        let spot = Spot {
            path: "/lake/src/main.rs".into(),
            line: Some(12),
            column: Some(5),
        };
        let program = Entry::of_a_command("Editor".to_owned(), command.to_owned());

        at_a_line(&program, &spot).map(|program| program.command)
    }

    #[test]
    fn each_editor_is_told_the_line_its_own_way_and_others_are_not() {
        let way = |command| told(command).unwrap();

        assert_eq!(
            way("/usr/lib/vde/vde-editor %F"),
            "/usr/lib/vde/vde-editor +12:5 %f"
        );
        assert_eq!(way("kate -b %U"), "kate -b -l 12 -c 5 %f");
        assert_eq!(way("/usr/bin/code %F"), "/usr/bin/code --goto %f:12:5");
        assert_eq!(way("zeditor %U"), "zeditor %f:12:5");
        assert_eq!(told("firefox %u"), None);
        assert_eq!(told("nvim"), None);
    }

    #[test]
    fn files_is_asked_to_show_what_lies_in_a_folder() {
        let files = Entry::of_a_command("Files".to_owned(), "/usr/lib/vde/vde-files %f".to_owned());

        assert_eq!(
            saying(&files, "--show %f").command,
            "/usr/lib/vde/vde-files --show %f"
        );
    }
}
