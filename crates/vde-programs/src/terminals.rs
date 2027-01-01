use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    command::{found, words_of},
    entry::{Entry, Kind, said_in},
    error::{Error, Result},
    folders::of_data,
    openers::{kept, own_folder},
    programs::ENDING,
};

const OWN: &str = "vde-terminal";
const CHOSEN_FOR_VDE: &str = "vde-xdg-terminals.list";
const CHOSEN_FOR_ALL: &str = "xdg-terminals.list";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub alone: Vec<OsString>,
    before_a_command: Option<String>,
}

impl Terminal {
    pub fn running(self) -> Vec<OsString> {
        let before = self.before_a_command.map(OsString::from);

        self.alone.into_iter().chain(before).collect()
    }

    fn known(program: impl Into<OsString>, before_a_command: &str) -> Self {
        Self {
            alone: vec![program.into()],
            before_a_command: Some(before_a_command.to_owned()).filter(|word| !word.is_empty()),
        }
    }

    fn told(text: &str, is_installed: impl Fn(&str) -> bool) -> Option<Self> {
        let said = said_in(text);
        let alone = words_of(said.get("Exec")?, "", &[]);
        let program = alone.first()?.to_str()?;

        let is_here =
            is_installed(program) && said.get("TryExec").is_none_or(|it| is_installed(it));

        if !is_here {
            return None;
        }

        let name = Path::new(program).file_name()?.to_str()?;
        let before = said
            .get("X-TerminalArgExec")
            .copied()
            .unwrap_or_else(|| usual_before_a_command(name));

        Some(Self {
            before_a_command: Some(before.to_owned()).filter(|word| !word.is_empty()),
            alone,
        })
    }
}

pub fn terminal() -> Option<Terminal> {
    chosen_ids()
        .iter()
        .find_map(|id| Terminal::told(&text_of(id)?, |program| found(program).is_some()))
        .or_else(|| unless_chosen(beside_this_program(), |program| found(program).is_some()))
}

pub fn terminals(entries: &[Entry]) -> Vec<Entry> {
    in_order(entries, &chosen_ids())
}

pub fn choose_the_terminal(id: &str) -> Result<()> {
    let path = own_folder()
        .ok_or(Error::NoFolderForSettings)?
        .join(CHOSEN_FOR_VDE);

    choose_in(&path, id)
}

fn beside_this_program() -> Option<PathBuf> {
    env::current_exe()
        .ok()
        .map(|this| this.with_file_name(OWN))
        .filter(|program| program.is_file())
}

fn unless_chosen(own: Option<PathBuf>, is_installed: impl Fn(&str) -> bool) -> Option<Terminal> {
    const KNOWN: [(&str, &str); 6] = [
        ("vibeterm", "-e"),
        ("xdg-terminal-exec", ""),
        ("alacritty", "-e"),
        ("foot", ""),
        ("kitty", ""),
        ("konsole", "-e"),
    ];

    own.map(|program| Terminal::known(program, "-e"))
        .or_else(|| {
            KNOWN
                .into_iter()
                .find(|(program, _)| is_installed(program))
                .map(|(program, before)| Terminal::known(program, before))
        })
}

fn usual_before_a_command(program: &str) -> &'static str {
    match program {
        "gnome-terminal" | "ptyxis" => "--",
        "xfce4-terminal" => "-x",
        _ => "-e",
    }
}

fn in_order(entries: &[Entry], chosen: &[String]) -> Vec<Entry> {
    const UNLESS_CHOSEN: [&str; 6] = [
        OWN,
        "vibeterm",
        "Alacritty",
        "foot",
        "kitty",
        "org.kde.konsole",
    ];

    let mut terminals: Vec<Entry> = entries
        .iter()
        .filter(|entry| entry.kind == Kind::Terminal)
        .cloned()
        .collect();

    terminals.sort_by_cached_key(|entry| {
        let among_the_chosen = chosen.iter().position(|id| *id == entry.id);
        let among_the_usual = UNLESS_CHOSEN.iter().position(|id| *id == entry.id);

        (
            among_the_chosen.unwrap_or(chosen.len()),
            among_the_usual.unwrap_or(UNLESS_CHOSEN.len()),
            entry.name.to_lowercase(),
        )
    });
    terminals
}

fn choose_in(path: &Path, id: &str) -> Result<()> {
    let not_kept = |source| Error::NotKept {
        path: path.to_path_buf(),
        source,
    };
    let before = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(not_kept(source)),
    };
    let others = before.lines().filter(|line| id_in(line) != Some(id));
    let after: String = std::iter::once(format!("{id}{ENDING}"))
        .chain(others.map(str::to_owned))
        .map(|line| line + "\n")
        .collect();

    if after == before {
        return Ok(());
    }

    kept(path, &after).map_err(not_kept)
}

fn chosen_ids() -> Vec<String> {
    let Some(folder) = own_folder() else {
        return Vec::new();
    };

    [CHOSEN_FOR_VDE, CHOSEN_FOR_ALL]
        .into_iter()
        .filter_map(|list| fs::read_to_string(folder.join(list)).ok())
        .flat_map(|text| ids_in(&text))
        .collect()
}

fn ids_in(text: &str) -> Vec<String> {
    text.lines().filter_map(id_in).map(str::to_owned).collect()
}

fn id_in(line: &str) -> Option<&str> {
    let line = line.trim();

    if line.is_empty() || line.starts_with(['#', '-', '/']) {
        return None;
    }

    let id = line.trim_start_matches('+').split(':').next()?;

    Some(id.strip_suffix(ENDING).unwrap_or(id))
}

fn text_of(id: &str) -> Option<String> {
    let file = format!("{id}{ENDING}");

    of_data()
        .into_iter()
        .map(|folder: PathBuf| folder.join("applications").join(&file))
        .find_map(|path| fs::read_to_string(path).ok())
}

#[cfg(test)]
mod tests {
    use std::{env, ffi::OsString, fs, path::PathBuf, process};

    use super::{Terminal, choose_in, ids_in, in_order, unless_chosen};
    use crate::entry::{Entry, Kind};

    fn program(id: &str, kind: Kind) -> Entry {
        Entry {
            kind,
            ..Entry::of_a_command(id.to_owned(), id.to_owned())
        }
    }

    fn words(all: &[&str]) -> Vec<OsString> {
        all.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_own_terminal_and_then_vibeterm_are_asked_before_what_asks_others() {
        let first = |installed: &[&str]| {
            unless_chosen(None, |program| installed.contains(&program)).map(Terminal::running)
        };
        let own = PathBuf::from("/usr/lib/vde/vde-terminal");

        assert_eq!(
            unless_chosen(Some(own), |_| true).map(Terminal::running),
            Some(words(&["/usr/lib/vde/vde-terminal", "-e"]))
        );

        assert_eq!(
            first(&["konsole", "xdg-terminal-exec", "vibeterm"]),
            Some(words(&["vibeterm", "-e"]))
        );
        assert_eq!(
            first(&["konsole", "xdg-terminal-exec"]),
            Some(words(&["xdg-terminal-exec"]))
        );
        assert_eq!(first(&["konsole"]), Some(words(&["konsole", "-e"])));
        assert_eq!(first(&[]), None);
    }

    #[test]
    fn a_chosen_terminal_says_itself_how_it_runs_a_command() {
        let told = |text: &str| Terminal::told(text, |program| program != "gone");
        let running = |text: &str| told(text).map(Terminal::running);

        assert_eq!(
            running("[Desktop Entry]\nExec=foot --big %u\nX-TerminalArgExec=\n"),
            Some(words(&["foot", "--big"]))
        );
        assert_eq!(
            running("[Desktop Entry]\nExec=/usr/bin/gnome-terminal\n"),
            Some(words(&["/usr/bin/gnome-terminal", "--"]))
        );
        assert_eq!(
            running("[Desktop Entry]\nExec=konsole\n"),
            Some(words(&["konsole", "-e"]))
        );
        assert_eq!(told("[Desktop Entry]\nExec=konsole\nTryExec=gone\n"), None);
        assert_eq!(told("[Desktop Entry]\nExec=gone\n"), None);
    }

    #[test]
    fn a_list_names_terminals_and_not_what_it_leaves_out() {
        let list =
            "# mine\n\n+foot.desktop\n-kitty.desktop\n/execarg_default:a:b\nwez:new-window\n";

        assert_eq!(ids_in(list), ["foot", "wez"]);
    }

    #[test]
    fn the_chosen_terminal_leads_and_the_own_one_leads_unless_one_is_chosen() {
        let all = [
            program("org.kde.konsole", Kind::Terminal),
            program("another", Kind::Terminal),
            program("editor", Kind::Writing),
            program("vibeterm", Kind::Terminal),
            program("vde-terminal", Kind::Terminal),
        ];
        let ids = |chosen: &[&str]| -> Vec<String> {
            let chosen: Vec<String> = chosen.iter().map(|id| (*id).to_owned()).collect();

            in_order(&all, &chosen)
                .into_iter()
                .map(|entry| entry.id)
                .collect()
        };

        assert_eq!(
            ids(&[]),
            ["vde-terminal", "vibeterm", "org.kde.konsole", "another"]
        );
        assert_eq!(
            ids(&["another"]),
            ["another", "vde-terminal", "vibeterm", "org.kde.konsole"]
        );
    }

    #[test]
    fn choosing_puts_a_terminal_first_and_keeps_what_else_is_in_the_list() {
        let folder = env::temp_dir().join(format!("vde-terminals-{}", process::id()));
        let list = folder.join("vde-xdg-terminals.list");

        choose_in(&list, "foot").unwrap();
        choose_in(&list, "vibeterm").unwrap();
        choose_in(&list, "foot").unwrap();

        assert_eq!(
            fs::read_to_string(&list).unwrap(),
            "foot.desktop\nvibeterm.desktop\n"
        );

        fs::remove_dir_all(&folder).unwrap();
    }
}
