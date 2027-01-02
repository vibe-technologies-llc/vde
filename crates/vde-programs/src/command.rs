use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io, mem,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
};

use vde_core::address_of;

use crate::{
    chromium::is_told_of_the_keyring,
    entry::Entry,
    error::{Error, Result},
    programs,
    recent_files::RecentFiles,
    terminals::terminal,
    used::Used,
};

const APART: [&str; 3] = ["/usr/bin/setsid", "--fork", "--"];

enum Given<'a> {
    Files(&'a [PathBuf]),
    Address(&'a str),
}

#[derive(Debug, Default)]
struct Word {
    text: Option<OsString>,
    stands_for_nothing: bool,
}

impl Word {
    fn begins(&mut self) -> &mut OsString {
        self.text.get_or_insert_default()
    }

    fn is_empty(&self) -> bool {
        self.text.as_ref().is_none_or(|text| text.is_empty())
    }

    fn takes_what_is_given(&self, after: &str) -> bool {
        let is_all_there_is = after
            .strip_prefix(['f', 'F', 'u', 'U'])
            .is_some_and(|after| after.starts_with('"'));
        let is_plain = self.text.as_ref().is_none_or(|text| {
            text.as_bytes()
                .iter()
                .all(|letter| letter.is_ascii_alphanumeric() || b"-_=:./".contains(letter))
        });

        is_all_there_is && is_plain
    }

    fn takes(&mut self, given: Option<OsString>) {
        match given {
            Some(given) => self.begins().push(given),
            None => self.stands_for_nothing = true,
        }
    }

    fn takes_all(&mut self, given: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
        let mut given = given.into_iter();

        if self.is_empty() {
            self.stands_for_nothing = true;
            given.collect()
        } else {
            self.takes(given.next());
            Vec::new()
        }
    }

    fn said(self) -> Option<OsString> {
        let is_left_out = self.stands_for_nothing && self.is_empty();

        self.text.filter(|_| !is_left_out)
    }
}

impl Given<'_> {
    const fn files(&self) -> &[PathBuf] {
        match self {
            Self::Files(files) => files,
            Self::Address(_) => &[],
        }
    }

    fn addresses(&self) -> Vec<OsString> {
        match self {
            Self::Files(files) => files
                .iter()
                .map(|file| OsString::from(address_of(file)))
                .collect(),

            Self::Address(address) => vec![OsString::from(address)],
        }
    }
}

pub fn start(entry: &Entry, environment: &[(&str, String)]) -> Result<()> {
    open(entry, &[], environment)
}

pub fn run(command: &str, environment: &[(&str, String)]) -> Result<()> {
    if command.trim().is_empty() {
        return open_a_terminal(None, environment);
    }

    let name = command.split(' ').next().unwrap_or(command).to_owned();

    begin(&Entry::of_a_command(name, command.to_owned()), environment)
}

pub fn open_a_terminal(folder: Option<&Path>, environment: &[(&str, String)]) -> Result<()> {
    let words = terminal().ok_or(Error::NoTerminalFound)?.alone;
    let name = words[0].to_string_lossy().into_owned();
    run_words(name, words, folder, environment)
}

pub(crate) fn run_words(
    name: String,
    words: Vec<OsString>,
    folder: Option<&Path>,
    environment: &[(&str, String)],
) -> Result<()> {
    let entry = Entry {
        folder: folder.map(|folder| folder.to_string_lossy().into_owned()),
        ..Entry::of_a_command(name.clone(), name)
    };

    let mut child = spawned(&entry, words, environment)?;

    thread::spawn(move || child.wait());
    Ok(())
}

pub fn begin(entry: &Entry, environment: &[(&str, String)]) -> Result<()> {
    let mut child = begun(entry, &[], environment)?;

    thread::spawn(move || child.wait());
    Ok(())
}

pub fn open(entry: &Entry, files: &[PathBuf], environment: &[(&str, String)]) -> Result<()> {
    let takes_one_at_a_time = !entry.command.contains("%F") && !entry.command.contains("%U");

    if files.len() > 1 && takes_one_at_a_time {
        return files
            .iter()
            .try_for_each(|file| open(entry, std::slice::from_ref(file), environment));
    }

    let mut child = begun(entry, files, environment)?;
    let (entry, files) = (entry.clone(), files.to_vec());

    thread::spawn(move || {
        remember_the_use_of(&entry.id);
        RecentFiles::remember(&files, &entry);
        child.wait()
    });
    Ok(())
}

pub fn open_the_drive(device: &Path, environment: &[(&str, String)]) -> Result<()> {
    const OPENS_THE_DRIVE: &str = "--drive";

    let Some(mut files) = programs::own("vde-files") else {
        return Ok(());
    };

    files.command = files
        .command
        .replace("%f", &format!("{OPENS_THE_DRIVE} %f"));
    open(&files, &[device.to_owned()], environment)
}

pub fn offer_the_download(link: &str) -> Result<()> {
    const OFFERS: &str = "--offer";

    let Some(mut downloads) = programs::own("vde-fetch") else {
        return Ok(());
    };

    downloads.command = downloads.command.replace("%U", &format!("{OFFERS} %U"));

    let mut child = spawned(&downloads, words_to_visit(&downloads, link), &[])?;

    thread::spawn(move || child.wait());
    Ok(())
}

pub fn visit(entry: &Entry, address: &str, environment: &[(&str, String)]) -> Result<()> {
    let mut child = spawned(entry, words_to_visit(entry, address), environment)?;
    let id = entry.id.clone();

    thread::spawn(move || {
        remember_the_use_of(&id);
        child.wait()
    });
    Ok(())
}

fn remember_the_use_of(id: &str) {
    if programs::of_an_id(id).is_some() {
        Used::remember(id);
    }
}

fn words_to_visit(entry: &Entry, address: &str) -> Vec<OsString> {
    let given = Given::Address(address);
    let takes_an_address = entry.command.contains("%u") || entry.command.contains("%U");

    if takes_an_address {
        words_given(&entry.command, &entry.name, &given)
    } else {
        words_given(&format!("{} %u", entry.command), &entry.name, &given)
    }
}

fn begun(entry: &Entry, files: &[PathBuf], environment: &[(&str, String)]) -> Result<Child> {
    let words = words_of(&entry.command, &entry.name, files);

    spawned(entry, words, environment)
}

fn spawned(
    entry: &Entry,
    mut words: Vec<OsString>,
    environment: &[(&str, String)],
) -> Result<Child> {
    let name = || entry.name.clone();
    let set_by_the_command: Vec<(OsString, OsString)> =
        words.iter().map_while(|word| set_in(word)).collect();

    words.drain(..set_by_the_command.len());

    if words.is_empty() {
        return Err(Error::NothingToStart { name: name() });
    }

    is_told_of_the_keyring(&mut words);

    if entry.is_in_a_terminal {
        let terminal = terminal().ok_or_else(|| Error::NoTerminal { name: name() })?;

        words.splice(0..0, terminal.running());
    }

    let folder = folder_for(entry);

    if !programs::is_own(Path::new(&words[0])) {
        can_be_run(&words[0], folder.as_deref()).map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => Error::NotInstalled {
                name: name(),
                program: Path::new(&words[0])
                    .file_name()
                    .unwrap_or(&words[0])
                    .to_string_lossy()
                    .into_owned(),
            },
            io::ErrorKind::PermissionDenied => Error::NotMarkedAsAProgram { name: name() },
            _ => Error::NotStarted {
                name: name(),
                source,
            },
        })?;
        words.splice(0..0, watched_in_a_scope_of(entry));
        words.splice(0..0, APART.map(OsString::from));
    }

    let mut command = Command::new(&words[0]);
    let pad_environment = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|runtime| vde_pads::read_session_env_file(&runtime))
        .unwrap_or_default();

    command
        .args(&words[1..])
        .envs(pad_environment)
        .envs(environment.iter().map(|(name, said)| (name, said)))
        .envs(set_by_the_command)
        .stdin(Stdio::null())
        .process_group(0);

    if let Some(folder) = folder {
        command.current_dir(folder);
    }

    command.spawn().map_err(|source| Error::NotStarted {
        name: name(),
        source,
    })
}

fn set_in(word: &OsStr) -> Option<(OsString, OsString)> {
    let letters = word.as_bytes();
    let (name, said) = letters.split_at(letters.iter().position(|letter| *letter == b'=')?);
    let is_a_name = name.first().is_some_and(|letter| !letter.is_ascii_digit())
        && name
            .iter()
            .all(|letter| letter.is_ascii_alphanumeric() || *letter == b'_');
    let owned = |letters| OsStr::from_bytes(letters).to_owned();

    is_a_name.then(|| (owned(name), owned(&said[1..])))
}

fn watched_in_a_scope_of(entry: &Entry) -> Vec<OsString> {
    const WATCHES: &str = "--watch";

    let beginner = env::current_exe()
        .map(|this| this.with_file_name("vde-begin"))
        .ok()
        .filter(|beginner| beginner.is_file());

    beginner
        .map(|beginner| {
            let told = [
                WATCHES,
                &entry.name,
                entry.icon.as_deref().unwrap_or_default(),
                &entry.id,
            ];

            [beginner.into_os_string()]
                .into_iter()
                .chain(told.map(OsString::from))
                .collect()
        })
        .unwrap_or_default()
}

pub fn found(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        return Some(PathBuf::from(program)).filter(|path| path.is_file());
    }

    on_the_path(OsStr::new(program)).into_iter().next()
}

pub fn can_run(program: &str) -> bool {
    can_be_run(OsStr::new(program), None).is_ok()
}

fn on_the_path(program: &OsStr) -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();

    env::split_paths(&path)
        .map(|folder| folder.join(program))
        .filter(|path| path.is_file())
        .collect()
}

fn can_be_run(program: &OsStr, folder: Option<&Path>) -> io::Result<()> {
    let is_run = |path: &Path| {
        fs::metadata(path)
            .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
    };
    let is_a_path = program.as_bytes().contains(&b'/');
    let places: Vec<PathBuf> = if is_a_path {
        vec![folder.map_or_else(|| PathBuf::from(program), |folder| folder.join(program))]
    } else {
        on_the_path(program)
    };

    if places.iter().any(|place| is_run(place)) {
        Ok(())
    } else if places.iter().any(|place| place.exists()) {
        Err(io::ErrorKind::PermissionDenied.into())
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

pub(crate) fn has_a_terminal() -> bool {
    terminal().is_some()
}

fn folder_for(entry: &Entry) -> Option<PathBuf> {
    entry
        .folder
        .as_ref()
        .map(PathBuf::from)
        .or_else(env::home_dir)
        .filter(|folder: &PathBuf| Path::is_dir(folder))
}

pub(crate) fn words_of(command: &str, name: &str, files: &[PathBuf]) -> Vec<OsString> {
    words_given(command, name, &Given::Files(files))
}

fn words_given(command: &str, name: &str, given: &Given<'_>) -> Vec<OsString> {
    let mut words: Vec<OsString> = Vec::new();
    let mut word = Word::default();
    let mut is_quoted = false;
    let mut letters = command.chars();

    while let Some(letter) = letters.next() {
        match letter {
            '"' => {
                is_quoted = !is_quoted;
                word.begins();
            }

            '\\' if is_quoted => word.begins().extend(
                letters
                    .next()
                    .map(|letter| OsString::from(String::from(letter))),
            ),
            ' ' | '\t' | '\n' if !is_quoted => words.extend(mem::take(&mut word).said()),

            '%' if is_quoted && !word.takes_what_is_given(letters.as_str()) => {
                word.begins().push("%");

                if letters.as_str().starts_with('%') {
                    letters.next();
                }
            }

            '%' => match letters.next() {
                Some('%') => word.begins().push("%"),
                Some('c') => word.begins().push(name),
                Some('f') => word.takes(given.files().first().map(OsString::from)),
                Some('u') => word.takes(given.addresses().into_iter().next()),

                Some('F') => words.extend(word.takes_all(given.files().iter().map(OsString::from))),
                Some('U') => words.extend(word.takes_all(given.addresses())),

                _ => {}
            },

            letter => word.begins().push(letter.encode_utf8(&mut [0; 4])),
        }
    }

    words.extend(word.said());
    words
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsString,
        fs,
        os::unix::ffi::OsStringExt,
        path::{Path, PathBuf},
        process, thread,
        time::Duration,
    };

    use super::{begun, found, words_of, words_to_visit};
    use crate::{
        entry::{Entry, Group, Kind},
        error::Error,
    };

    fn entry(command: &str) -> Entry {
        Entry {
            id: "sample".to_owned(),
            name: "Sample".to_owned(),
            about: String::new(),
            kind: Kind::Other,
            group: Group::Other,
            icon: None,
            window: None,
            command: command.to_owned(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            opens: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn once_written(file: &Path) -> String {
        let said = (0..500)
            .find_map(|_| {
                thread::sleep(Duration::from_millis(10));
                fs::read_to_string(file).ok()
            })
            .unwrap();

        fs::remove_file(file).unwrap();
        said
    }

    #[test]
    fn a_command_is_cut_into_words_and_told_of_no_files() {
        for (command, words) in [
            ("editor %F", vec!["editor"]),
            ("editor  --name=%c  %u", vec!["editor", "--name=A B"]),
            (
                r#"sh -c "echo \"\$HOME\" 50%" "" "#,
                vec!["sh", "-c", r#"echo "$HOME" 50%"#, ""],
            ),
            ("print 50%%", vec!["print", "50%"]),
            ("%U", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(words_of(command, "A B", &[]), words, "{command}");
        }

        let files = ["/a b", "/c"].map(PathBuf::from);

        assert_eq!(
            words_of("editor %F -n", "", &files),
            ["editor", "/a b", "/c", "-n"]
        );
        assert_eq!(words_of("editor %f", "", &files), ["editor", "/a b"]);
        assert_eq!(
            words_of("editor --file=%f --on", "", &files),
            ["editor", "--file=/a b", "--on"]
        );
        assert_eq!(words_of("editor \"%f\"", "", &files), ["editor", "/a b"]);
        assert_eq!(words_of("editor \"%f\" %f", "", &[]), ["editor"]);
        assert_eq!(
            words_of("sh -c \"show %f; %f\"", "", &files),
            ["sh", "-c", "show %f; %f"]
        );
    }

    #[test]
    fn addresses_are_given_for_u_and_paths_for_f() {
        let special = PathBuf::from("/a #b?c%d");
        let raw = PathBuf::from(OsString::from_vec(b"/\x80\xff".to_vec()));

        let files = [special.clone(), raw.clone()];

        assert_eq!(
            words_of("editor %u", "", &files),
            ["editor", "file:///a%20%23b%3Fc%25d"]
        );
        assert_eq!(
            words_of("editor %U", "", &files),
            ["editor", "file:///a%20%23b%3Fc%25d", "file:///%80%FF"]
        );
        assert_eq!(
            words_of("editor %f", "", &files),
            [OsString::from("editor"), OsString::from(&special)]
        );
        assert_eq!(
            words_of("editor %F", "", &files),
            [
                OsString::from("editor"),
                OsString::from(&special),
                OsString::from(&raw),
            ]
        );
    }

    #[test]
    fn an_address_stands_where_the_command_has_room_for_it_and_else_at_its_end() {
        const ADDRESS: &str = "https://example.org/a b";

        for (command, words) in [
            (
                "flatpak run org.example.App @@u %u @@",
                vec!["flatpak", "run", "org.example.App", "@@u", ADDRESS, "@@"],
            ),
            ("browser %U --new", vec!["browser", ADDRESS, "--new"]),
            ("browser --new", vec!["browser", "--new", ADDRESS]),
            ("browser %f", vec!["browser", ADDRESS]),
        ] {
            assert_eq!(words_to_visit(&entry(command), ADDRESS), words, "{command}");
        }
    }

    #[test]
    fn a_program_that_is_there_starts_and_one_that_is_not_says_so() {
        assert!(
            begun(&entry("true %U"), &[], &[])
                .unwrap()
                .wait()
                .unwrap()
                .success()
        );
        assert!(matches!(
            begun(&entry("/no/such/program"), &[], &[]),
            Err(Error::NotInstalled { name, program }) if name == "Sample" && program == "program"
        ));
        assert!(matches!(
            begun(&entry("%U"), &[], &[]),
            Err(Error::NothingToStart { .. })
        ));
    }

    #[test]
    fn what_a_command_sets_before_its_program_is_told_to_that_program() {
        let told = env::temp_dir().join(format!("vde-sets-{}", process::id()));
        let command = format!(
            "VDE_SAYS=a=b _VDE_2=\"c d\" sh -c \"echo $VDE_SAYS $_VDE_2 > '{}.new'; mv '{0}.new' '{0}'\"",
            told.display()
        );

        begun(&entry(&command), &[], &[]).unwrap().wait().unwrap();

        assert_eq!(once_written(&told).trim(), "a=b c d");
        assert!(matches!(
            begun(&entry("VDE_SAYS=a"), &[], &[]),
            Err(Error::NothingToStart { .. })
        ));
        assert!(matches!(
            begun(&entry("/no/such=program"), &[], &[]),
            Err(Error::NotInstalled { .. })
        ));
    }

    #[test]
    fn what_is_started_for_the_person_is_no_child_of_who_started_it() {
        let told = env::temp_dir().join(format!("vde-apart-{}", process::id()));
        let command = format!(
            "sh -c \"cut -d ' ' -f 4 /proc/$$/stat > '{}.new'; mv '{0}.new' '{0}'\"",
            told.display()
        );

        begun(&entry(&command), &[], &[]).unwrap().wait().unwrap();

        assert_ne!(once_written(&told).trim(), process::id().to_string());
    }

    #[test]
    fn a_file_that_cannot_be_run_is_said_not_to_have_started() {
        let file = env::temp_dir().join(format!("vde-no-program-{}", process::id()));

        fs::write(&file, "").unwrap();

        assert!(matches!(
            begun(&entry(file.to_str().unwrap()), &[], &[]),
            Err(Error::NotMarkedAsAProgram { .. })
        ));

        fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_program_is_found_by_its_name_or_its_path() {
        let path = found("sh").unwrap();

        assert_eq!(found(path.to_str().unwrap()), Some(path));
        assert_eq!(found("no-such-program"), None);
        assert_eq!(found("/no/such/program"), None);
    }
}
