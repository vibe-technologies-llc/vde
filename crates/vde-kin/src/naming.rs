use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

use rustix::{fs::OFlags, process::getuid};

use crate::{
    begun::script_noted_for,
    runtime::{
        Runtime, drives_in, runtime_of, told_to_a_loader, told_to_dotnet, told_to_electron,
        told_to_wine, words_of_a_title,
    },
    wrapper::{HandsOn, Word, handed_on_by, words_in},
};

pub const FLATPAK: &str = "flatpak:";
pub const APP_IMAGE: &str = "appimage:";
pub const SCRIPT: &str = "script:";
pub(crate) const RUNS_AS_NODE: &str = "ELECTRON_RUN_AS_NODE=";
pub(crate) const SHEBANG: &[u8] = b"#!";
const MOST_READ_OF_A_SCRIPT: u64 = 64 * 1024;
const MOUNTS: &str = "mounts:";
const PROCESS: &str = "process:";

enum Short {
    HoldsTheCode,
    TakesTheNext,
    StandsAlone,
}

pub(crate) enum Told {
    Named(String),
    Code,
    Nothing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub own: Option<String>,
    pub others: Vec<String>,
}

pub fn of_a_process(process: u32) -> Option<String> {
    let sandbox = told_plainly(Path::new(&format!("/proc/{process}/root/.flatpak-info")))
        .and_then(|about| flatpak_in(&about));

    sandbox.or_else(|| {
        let program = fs::read_link(format!("/proc/{process}/exe")).ok()?;

        if is_named_by_its_words(&program) {
            script_run_by(&program, process, script_noted_for(process))
        } else {
            Some(named(&program))
        }
    })
}

pub fn lasting_name_of(process: u32) -> Option<String> {
    let name = of_a_process(process).filter(|name| is_its_own(process, name))?;

    if !name.starts_with(SCRIPT) {
        return Some(name).filter(|name| runtime_file_of(process).as_ref() != Some(name));
    }

    if runtime_file_of(process).is_some() && is_of_a_wrapper(&name) {
        return said_by(process).filter(|said| said.starts_with(SCRIPT));
    }

    says_it_runs(process, &name).then_some(name)
}

pub fn names_of(process: u32) -> Names {
    let (own, borrowed) = match of_a_process(process) {
        Some(name) if is_its_own(process, &name) => (Some(name), None),
        name => (None, name),
    };

    if own.as_ref().is_some_and(|own| own.starts_with(FLATPAK)) {
        return Names {
            own,
            others: Vec::new(),
        };
    }

    let mut others = Vec::new();

    for name in [borrowed, said_by(process), runtime_file_of(process)]
        .into_iter()
        .flatten()
    {
        if own.as_ref() != Some(&name) && !others.contains(&name) {
            others.push(name);
        }
    }

    Names { own, others }
}

fn is_its_own(process: u32, name: &str) -> bool {
    if name.starts_with(FLATPAK) {
        told_plainly(Path::new(&format!("/proc/{process}/root/.flatpak-info")))
            .is_some_and(|about| is_told_by_flatpak_too(&about, &runtime_folder()))
    } else {
        sandbox_of(process).is_none()
    }
}

fn is_of_a_wrapper(noted: &str) -> bool {
    noted
        .strip_prefix(SCRIPT)
        .and_then(|script| head_of(Path::new(script)))
        .is_some_and(|head| head.starts_with(SHEBANG))
}

fn runtime_folder() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", getuid().as_raw())))
}

fn is_told_by_flatpak_too(about: &str, runtime_folder: &Path) -> bool {
    let Some(number) = said_in(about, "[Instance]", "instance-id=")
        .filter(|number| number.bytes().all(|digit| digit.is_ascii_digit()))
        .filter(|number| !number.is_empty())
    else {
        return false;
    };
    let kept = runtime_folder.join(".flatpak").join(number).join("info");

    told_plainly(&kept)
        .and_then(|kept| flatpak_in(&kept))
        .is_some_and(|kept| Some(kept) == flatpak_in(about))
}

pub(crate) fn runtime_file_of(process: u32) -> Option<String> {
    let program = fs::read_link(format!("/proc/{process}/exe")).ok()?;

    runtime_of(&program).map(|_| named(&program))
}

fn is_named_by_its_words(program: &Path) -> bool {
    interpreter_in(program).is_some() || runtime_of(program).is_some()
}

fn says_it_runs(process: u32, script: &str) -> bool {
    said_by(process).is_some_and(|said| said == script)
}

fn said_by(process: u32) -> Option<String> {
    let program = fs::read_link(format!("/proc/{process}/exe")).ok()?;

    script_run_by(&program, process, None)
}

fn script_run_by(program: &Path, process: u32, noted: Option<String>) -> Option<String> {
    let words = fs::read(format!("/proc/{process}/cmdline")).ok()?;
    let words = String::from_utf8_lossy(&words);
    let folder = fs::read_link(format!("/proc/{process}/cwd")).ok()?;

    let runtime = runtime_of(program);
    let is_run_as_node = runtime == Some(Runtime::Electron) && is_told_to_be_node(process);

    let title = (runtime == Some(Runtime::Electron) && !is_run_as_node)
        .then(|| words_of_a_title(&words, program, &folder))
        .flatten();
    let words = title.as_deref().unwrap_or(&words);

    let told = if runtime == Some(Runtime::Wine) {
        told_to_wine(words, &folder, drives_of(process).as_deref())
    } else {
        told_by(program, words, &folder, is_run_as_node)?
    };

    match told {
        Told::Named(said) if said.starts_with(SCRIPT) => noted.or(Some(said)),
        Told::Named(said) => Some(said),
        Told::Nothing if runtime.is_some() => noted.or_else(|| Some(named(program))),
        Told::Nothing if has_another_title(words) => noted,
        Told::Code | Told::Nothing => None,
    }
}

fn is_told_to_be_node(process: u32) -> bool {
    fs::read(format!("/proc/{process}/environ")).is_ok_and(|environment| {
        environment
            .split(|byte| *byte == 0)
            .any(|variable| variable.starts_with(RUNS_AS_NODE.as_bytes()))
    })
}

fn drives_of(process: u32) -> Option<PathBuf> {
    let environment = fs::read(format!("/proc/{process}/environ")).ok()?;
    let environment = String::from_utf8_lossy(&environment);
    let said = |name: &str| {
        environment
            .split('\0')
            .filter_map(|line| line.split_once('='))
            .find(|(known, value)| *known == name && value.starts_with('/'))
            .map(|(_, value)| PathBuf::from(value))
    };

    drives_in(said("WINEPREFIX"), said("HOME"))
}

pub(crate) fn told_by(
    program: &Path,
    words: &str,
    folder: &Path,
    is_run_as_node: bool,
) -> Option<Told> {
    if let Some(interpreter) = interpreter_in(program) {
        return Some(told_in(interpreter, words, folder));
    }

    Some(match runtime_of(program)? {
        Runtime::Electron if is_run_as_node => told_in("node", words, folder),
        Runtime::Electron => told_to_electron(words, folder),
        Runtime::Dotnet => told_to_dotnet(words, folder),
        Runtime::Loader => told_to_a_loader(words, folder, is_run_as_node),
        Runtime::Wine => told_to_wine(words, folder, None),
    })
}

fn has_another_title(words: &str) -> bool {
    const IS_A_LOGIN: char = '-';

    words
        .split('\0')
        .next()
        .map(|title| title.trim_start_matches(IS_A_LOGIN))
        .is_some_and(|title| !title.is_empty() && !is_an_interpreter(Path::new(title)))
}

pub fn sandbox_of(process: u32) -> Option<String> {
    const SPEAKS_FOR_A_SANDBOX: &str = "xdg-dbus-proxy";

    let told = PathBuf::from(format!("/proc/{process}"));

    if let Some(flatpak) =
        told_plainly(&told.join("root/.flatpak-info")).and_then(|about| flatpak_in(&about))
    {
        return Some(flatpak);
    }

    let speaks_for_another = fs::read_link(told.join("exe"))
        .is_ok_and(|program| Path::new(&named(&program)).ends_with(SPEAKS_FOR_A_SANDBOX));

    match (mounts_of(&told), mounts_of(Path::new("/proc/self"))) {
        (Ok(theirs), Ok(ours)) if theirs == ours && !speaks_for_another => None,
        (Ok(theirs), Ok(ours)) if theirs != ours => Some(format!("{MOUNTS}{theirs}")),
        _ => Some(format!("{PROCESS}{process}")),
    }
}

fn told_plainly(path: &Path) -> Option<String> {
    const MOST_READ: u64 = 64 * 1024;

    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed())
        .open(path)
        .ok()
        .filter(|file| file.metadata().is_ok_and(|about| about.is_file()))?;
    let mut told = String::new();

    file.take(MOST_READ).read_to_string(&mut told).ok()?;
    Some(told)
}

pub fn of_a_command(command: &str, folders: &[PathBuf]) -> Option<String> {
    of_what_is_begun(&words_in(command), folders, 0)
}

pub(crate) fn of_the_words(words: &[&str], folders: &[PathBuf]) -> Option<String> {
    let words: Vec<Word> = words.iter().map(|word| Word::said(word)).collect();

    of_what_is_begun(&words, folders, 0)
}

fn of_what_is_begun(words: &[Word], folders: &[PathBuf], followed: u8) -> Option<String> {
    let begun = without_env(words);
    let environment = &words[..words.len() - begun.len()];
    let is_run_as_node = environment
        .iter()
        .any(|word| word.text.starts_with(RUNS_AS_NODE));

    let (first, rest) = begun.split_first()?;
    let first = Some(first).filter(|word| is_told_before_it_runs(word))?;

    if Path::new(&first.text).file_name()? == "flatpak" {
        return plainly(rest)
            .skip_while(|word| *word != "run")
            .skip(1)
            .find(|word| !word.starts_with('-'))
            .map(|id| format!("{FLATPAK}{id}"));
    }

    let program = found(&first.text, folders)?;
    let canonical = fs::canonicalize(&program).ok();
    let is_named_by_its_words = canonical.as_deref().filter(|canonical| {
        is_named_by_its_words(canonical)
            && head_of(canonical).is_some_and(|head| !head.starts_with(SHEBANG))
    });

    let Some(canonical) = is_named_by_its_words else {
        let mut arguments = rest.to_vec();

        if is_run_as_node {
            arguments.insert(0, Word::said(&format!("{RUNS_AS_NODE}1")));
        }

        return of_a_file(&program, &arguments, folders, followed);
    };
    let runtime = runtime_of(canonical);
    let is_a_runtime = runtime.is_some();
    let is_all_told = rest
        .iter()
        .all(|word| word.is_known || word.is_a_whole_list() || word.hands_the_arguments_on());
    let told: Vec<&str> = [first.text.as_str()]
        .into_iter()
        .chain(
            rest.iter()
                .filter(|word| !(is_a_runtime && word.is_a_whole_list()))
                .take_while(|word| is_told_before_it_runs(word))
                .map(|word| word.text.as_str()),
        )
        .collect();

    let told = told.join("\0");
    let told = if runtime == Some(Runtime::Wine) {
        let prefix = environment
            .iter()
            .rev()
            .filter(|word| word.is_known)
            .find_map(|word| word.text.strip_prefix("WINEPREFIX="))
            .map(PathBuf::from);

        told_to_wine(
            &told,
            Path::new(""),
            drives_in(prefix, env::home_dir()).as_deref(),
        )
    } else {
        told_by(canonical, &told, Path::new(""), is_run_as_node)?
    };

    match told {
        Told::Named(name) => Some(name)
            .filter(|name| name.starts_with('/') || name.starts_with(&format!("{SCRIPT}/"))),
        Told::Nothing if is_a_runtime && is_all_told => Some(named(canonical)),
        Told::Code | Told::Nothing => None,
    }
}

fn is_told_before_it_runs(word: &Word) -> bool {
    const STANDS_FOR_A_FILE: char = '%';

    word.is_known && !word.text.starts_with(STANDS_FOR_A_FILE)
}

fn plainly(words: &[Word]) -> impl Iterator<Item = &str> {
    words
        .iter()
        .take_while(|word| is_told_before_it_runs(word))
        .map(|word| word.text.as_str())
}

pub(crate) fn without_env(words: &[Word]) -> &[Word] {
    const TAKE_THE_NEXT: [&str; 4] = ["-u", "--unset", "-C", "--chdir"];

    let mut left = words;

    while let Some((first, rest)) = left.split_first() {
        let is_env = Path::new(&first.text)
            .file_name()
            .is_some_and(|name| name == "env");

        if !is_env && !first.is_an_assignment() {
            break;
        }

        left = rest;

        while let Some((option, after)) = left
            .split_first()
            .filter(|(option, _)| is_env && option.text.starts_with('-'))
        {
            let takes_the_next = TAKE_THE_NEXT.contains(&option.text.as_str());

            left = after.get(usize::from(takes_the_next)..).unwrap_or_default();
        }
    }

    left
}

pub(crate) fn folders_of_programs() -> Vec<PathBuf> {
    env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default()
}

pub(crate) fn found(word: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    const MAY_BE_RUN: u32 = 0o111;

    let runs = |path: &PathBuf| {
        fs::metadata(path).is_ok_and(|told| told.is_file() && told.mode() & MAY_BE_RUN != 0)
    };

    if word.starts_with('/') {
        Some(PathBuf::from(word)).filter(runs)
    } else if word.contains('/') {
        None
    } else {
        folders.iter().map(|folder| folder.join(word)).find(runs)
    }
}

pub(crate) fn head_of(path: &Path) -> Option<Vec<u8>> {
    let mut head = Vec::new();

    File::open(path)
        .ok()?
        .take(MOST_READ_OF_A_SCRIPT)
        .read_to_end(&mut head)
        .ok()?;
    Some(head)
}

fn of_a_file(path: &Path, arguments: &[Word], folders: &[PathBuf], followed: u8) -> Option<String> {
    const MOST_FOLLOWED: u8 = 3;

    let head = head_of(path)?;

    let Some(script) = head.strip_prefix(SHEBANG) else {
        return Some(named(&fs::canonicalize(path).ok()?));
    };
    let is_whole = (head.len() as u64) < MOST_READ_OF_A_SCRIPT;
    let script = String::from_utf8_lossy(script);

    let (shebang, text) = script.split_once('\n').unwrap_or((&script, ""));
    let mut runner = shebang.split_whitespace();

    let interpreter = runner.next()?;
    let interpreter = match Path::new(interpreter).file_name()? {
        name if name == "env" => found(
            runner.find(|word| !word.starts_with('-') && !word.contains('='))?,
            folders,
        )?,
        _ => PathBuf::from(interpreter),
    };

    if !is_an_interpreter(&interpreter) {
        return None;
    }

    let next = (is_whole && is_a_shell(&interpreter) && followed < MOST_FOLLOWED)
        .then(|| of_what_it_hands_on_to(text, path, arguments, folders, followed + 1))
        .flatten();

    next.or_else(|| Some(format!("{SCRIPT}{}", whole(path).display())))
}

fn of_what_it_hands_on_to(
    text: &str,
    script: &Path,
    arguments: &[Word],
    folders: &[PathBuf],
    followed: u8,
) -> Option<String> {
    let of = |words: &Vec<Word>| {
        let words: Vec<Word> = words
            .iter()
            .flat_map(|word| {
                if word.hands_the_arguments_on() {
                    arguments.to_vec()
                } else {
                    vec![word.clone()]
                }
            })
            .collect();

        of_what_is_begun(&words, folders, followed)
    };

    match handed_on_by(text, script) {
        HandsOn::Nowhere => None,
        HandsOn::AtItsEnd(words) => of(&words),

        HandsOn::OnTheWay(ways) => {
            let (first, others) = ways.split_first()?;
            let name = of(first)?;

            others
                .iter()
                .all(|words| of(words).as_ref() == Some(&name))
                .then_some(name)
        }
    }
}

pub fn is_the_portal(process: u32) -> bool {
    const ROOT: u32 = 0;

    let told = PathBuf::from(format!("/proc/{process}"));
    let at = told.join("exe");
    let is_installed_so = fs::read_link(&at)
        .is_ok_and(|program| is_where_the_portal_is_installed(Path::new(&named(&program))));

    is_installed_so
        && fs::metadata(&at).is_ok_and(|program| program.uid() == ROOT)
        && is_in_our_mounts(&told)
}

fn is_where_the_portal_is_installed(program: &Path) -> bool {
    const NAMES: [&str; 2] = ["xdg-desktop-portal", ".xdg-desktop-portal-wrapped"];
    const FOLDERS: [&str; 4] = [
        "/usr/libexec",
        "/usr/lib",
        "/usr/local/libexec",
        "/usr/local/lib",
    ];
    const STORE: &str = "/nix/store";
    const WITHIN_A_PACKAGE: &str = "libexec";

    let (Some(name), Some(folder)) = (program.file_name(), program.parent()) else {
        return false;
    };
    let is_of_a_package = folder.ends_with(WITHIN_A_PACKAGE)
        && folder.parent().and_then(Path::parent) == Some(Path::new(STORE));

    NAMES.iter().any(|known| name == *known)
        && (is_of_a_package || FOLDERS.iter().any(|known| folder == Path::new(known)))
}

pub(crate) fn is_in_our_mounts(told: &Path) -> bool {
    mounts_of(told)
        .is_ok_and(|theirs| mounts_of(Path::new("/proc/self")).is_ok_and(|ours| ours == theirs))
}

fn mounts_of(told: &Path) -> io::Result<u64> {
    fs::metadata(told.join("ns/mnt")).map(|mounts| mounts.ino())
}

fn flatpak_in(about: &str) -> Option<String> {
    said_in(about, "[Application]", "name=").map(|name| format!("{FLATPAK}{name}"))
}

fn said_in<'a>(about: &'a str, group: &str, key: &str) -> Option<&'a str> {
    about
        .lines()
        .skip_while(|line| line.trim() != group)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix(key))
        .map(str::trim)
}

pub(crate) fn named(program: &Path) -> String {
    const IS_GONE: &str = " (deleted)";
    const MOUNTED: &str = "/tmp/.mount_";
    const BY_CHANCE: usize = 6;

    let program = program.to_string_lossy();
    let program = program.strip_suffix(IS_GONE).unwrap_or(&program);
    let app_image = program
        .strip_prefix(MOUNTED)
        .and_then(|rest| rest.split_once('/'))
        .and_then(|(folder, within)| {
            let kept = folder.len().checked_sub(BY_CHANCE)?;

            Some(format!("{APP_IMAGE}{}/{within}", folder.get(..kept)?))
        });

    app_image.unwrap_or_else(|| program.to_owned())
}

fn is_an_interpreter(program: &Path) -> bool {
    interpreter_in(program).is_some()
}

fn interpreter_in(program: &Path) -> Option<&'static str> {
    const INTERPRETERS: [&str; 24] = [
        "bash",
        "bun",
        "dash",
        "deno",
        "fish",
        "gjs",
        "gjs-console",
        "guile",
        "java",
        "ksh",
        "lua",
        "luajit",
        "mksh",
        "mono-sgen",
        "node",
        "nu",
        "perl",
        "php",
        "pypy",
        "python",
        "ruby",
        "sh",
        "tclsh",
        "zsh",
    ];

    let name = named(program);
    let name = without_its_version(&name);

    INTERPRETERS.into_iter().find(|known| *known == name)
}

pub(crate) fn is_a_shell(program: &Path) -> bool {
    const SHELLS: [&str; 7] = ["bash", "dash", "fish", "ksh", "mksh", "sh", "zsh"];

    SHELLS.contains(&without_its_version(&named(program)))
}

pub(crate) fn without_its_version(name: &str) -> &str {
    name.rsplit('/')
        .next()
        .unwrap_or_default()
        .trim_end_matches(|letter: char| letter.is_ascii_digit() || matches!(letter, '.' | '-'))
}

fn told_in(interpreter: &str, words: &str, folder: &Path) -> Told {
    const TAKE_THE_NEXT: [&str; 9] = [
        "-I",
        "-W",
        "-X",
        "-classpath",
        "-cp",
        "-r",
        "--import",
        "--module-path",
        "--require",
    ];
    const HAVE_NO_FILE: [&str; 11] = [
        "-", "-C", "-E", "-c", "-e", "-ec", "-lc", "-m", "-p", "--eval", "--print",
    ];

    let mut words = words.split('\0').skip(1).filter(|word| !word.is_empty());

    while let Some(word) = words.next() {
        if HAVE_NO_FILE.contains(&word) {
            return Told::Code;
        }

        if !word.starts_with('-') {
            return Told::Named(format!("{SCRIPT}{}", whole(&folder.join(word)).display()));
        }

        let takes_the_next = match short_in(interpreter, word) {
            Some(Short::HoldsTheCode) => return Told::Code,
            Some(Short::TakesTheNext) => true,
            Some(Short::StandsAlone) => false,
            None => TAKE_THE_NEXT.contains(&word),
        };

        if takes_the_next {
            words.next();
        }
    }

    Told::Nothing
}

fn short_in(interpreter: &str, word: &str) -> Option<Short> {
    let letters = word
        .strip_prefix('-')
        .filter(|rest| !rest.starts_with('-'))?;

    let (code, takes_a_word, ends_it) = match interpreter {
        "bash" | "dash" | "fish" | "ksh" | "mksh" | "sh" | "zsh" => {
            return Some(if letters.contains(['c', 's']) {
                Short::HoldsTheCode
            } else if letters.contains(['o', 'O']) {
                Short::TakesTheNext
            } else {
                Short::StandsAlone
            });
        }

        "python" | "pypy" => ("cm", "WX", ""),
        "perl" => ("eE", "I", "CDFMVdimx"),
        "ruby" => ("e", "CEIr", "FKTWix"),
        "lua" | "luajit" => ("e", "l", ""),
        "php" => ("BERr", "Scdtz", ""),
        "node" => ("ep", "Cr", ""),
        _ => return None,
    };

    for (at, letter) in letters.char_indices() {
        if code.contains(letter) {
            return Some(Short::HoldsTheCode);
        }

        if takes_a_word.contains(letter) {
            let is_last = at + letter.len_utf8() == letters.len();

            return Some(if is_last {
                Short::TakesTheNext
            } else {
                Short::StandsAlone
            });
        }

        if ends_it.contains(letter) {
            break;
        }
    }

    Some(Short::StandsAlone)
}

pub(crate) fn whole(path: &Path) -> PathBuf {
    let mut whole = PathBuf::new();

    for part in path.components() {
        match part {
            Component::CurDir => {}

            Component::ParentDir => {
                whole.pop();
            }

            _ => whole.push(part),
        }
    }

    whole
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Read, Write},
        os::unix::{
            fs::{PermissionsExt, symlink},
            process::CommandExt,
        },
        path::Path,
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use rustix::fs::{CWD, FileType, Mode, mknodat};

    use super::{
        Names, Told, flatpak_in, is_an_interpreter, is_in_our_mounts, is_of_a_wrapper,
        is_the_portal, is_told_by_flatpak_too, is_where_the_portal_is_installed, lasting_name_of,
        mounts_of, named, of_a_command, of_a_process, sandbox_of, says_it_runs, script_run_by,
        told_in, told_plainly,
    };

    fn script_in(interpreter: &str, words: &str, folder: &Path) -> Option<String> {
        match told_in(interpreter, words, folder) {
            Told::Named(script) => Some(script),
            Told::Code | Told::Nothing => None,
        }
    }

    fn once_it_runs(mut child: Child, program: &str) -> Child {
        const PATIENCE: Duration = Duration::from_secs(10);

        let at = format!("/proc/{}/exe", child.id());
        let began = Instant::now();

        let has_its_words = |child: &Child| {
            fs::read(format!("/proc/{}/cmdline", child.id())).is_ok_and(|words| !words.is_empty())
        };

        while fs::read_link(&at).ok().as_deref() != Some(Path::new(program))
            || !has_its_words(&child)
        {
            assert!(
                child.try_wait().unwrap().is_none(),
                "{program} did not begin"
            );
            assert!(began.elapsed() < PATIENCE, "{program} did not begin");

            thread::sleep(Duration::from_millis(10));
        }

        child
    }

    #[test]
    fn a_program_keeps_its_name_when_it_is_updated_or_mounted_elsewhere() {
        for (path, name) in [
            ("/usr/lib/firefox/firefox", "/usr/lib/firefox/firefox"),
            ("/usr/bin/git (deleted)", "/usr/bin/git"),
            (
                "/tmp/.mount_CursorAb12Cd/usr/bin/cursor",
                "appimage:Cursor/usr/bin/cursor",
            ),
            ("/tmp/.mount_x/y", "/tmp/.mount_x/y"),
        ] {
            assert_eq!(named(Path::new(path)), name);
        }
    }

    #[test]
    fn only_a_plain_file_says_who_a_program_is_and_nobody_waits_for_it() {
        let folder = std::env::temp_dir().join(format!("vde-naming-{}", std::process::id()));
        let at = |name: &str| folder.join(name);

        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(at("plain"), "told").unwrap();
        std::os::unix::fs::symlink(at("plain"), at("link")).unwrap();
        mknodat(CWD, at("pipe"), FileType::Fifo, Mode::RUSR, 0).unwrap();

        assert_eq!(told_plainly(&at("plain")).as_deref(), Some("told"));

        for other in ["link", "pipe", ".", "gone"] {
            assert_eq!(told_plainly(&at(other)), None, "{other}");
        }

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_flatpak_is_known_by_its_name_and_not_by_a_line_elsewhere() {
        let about =
            "[Context]\nname=no\n[Application]\nname=org.gnome.Geary\n[Instance]\nname=no\n";

        assert_eq!(
            flatpak_in(about).as_deref(),
            Some("flatpak:org.gnome.Geary")
        );
        assert_eq!(flatpak_in("[Instance]\nname=no\n"), None);
    }

    #[test]
    fn this_program_is_known_by_where_it_lies() {
        let own = std::env::current_exe().unwrap();

        assert_eq!(of_a_process(std::process::id()).as_deref(), own.to_str());
        assert_eq!(of_a_process(u32::MAX), None);
    }

    #[test]
    fn a_program_that_only_calls_itself_the_portal_is_not_it() {
        let folder = std::env::temp_dir().join(format!("vde-portal-{}", std::process::id()));
        let pretends = folder.join("xdg-desktop-portal");

        fs::create_dir_all(&folder).unwrap();
        fs::copy("/bin/sh", &pretends).unwrap();

        let spawned = Command::new(&pretends)
            .args(["-c", "read answer"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut child = once_it_runs(spawned, pretends.to_str().unwrap());

        let is_believed = is_the_portal(child.id());

        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(folder).unwrap();

        assert!(!is_believed);
        assert!(!is_the_portal(std::process::id()));
    }

    #[test]
    fn the_portal_is_looked_for_where_distributions_install_it() {
        for program in [
            "/usr/lib/xdg-desktop-portal",
            "/usr/libexec/xdg-desktop-portal",
            "/usr/local/libexec/xdg-desktop-portal",
            "/nix/store/0c4n-xdg-desktop-portal-1.20.3/libexec/xdg-desktop-portal",
            "/nix/store/0c4n-xdg-desktop-portal-1.20.3/libexec/.xdg-desktop-portal-wrapped",
        ] {
            assert!(
                is_where_the_portal_is_installed(Path::new(program)),
                "{program}"
            );
        }

        for program in [
            "/usr/bin/xdg-desktop-portal",
            "/usr/lib/python3/xdg-desktop-portal",
            "/tmp/usr/lib/xdg-desktop-portal",
            "/home/ada/.local/libexec/xdg-desktop-portal",
            "/run/user/1000/doc/libexec/xdg-desktop-portal",
            "/nix/store/xdg-desktop-portal",
            "/nix/store/0c4n-portal/bin/xdg-desktop-portal",
            "/nix/store/0c4n-portal/share/libexec/xdg-desktop-portal",
            "/usr/lib/xdg-desktop-portal-gtk",
            "appimage:Portal/usr/lib/xdg-desktop-portal",
            "xdg-desktop-portal",
        ] {
            assert!(
                !is_where_the_portal_is_installed(Path::new(program)),
                "{program}"
            );
        }
    }

    #[test]
    fn a_process_that_cannot_be_looked_at_is_in_no_mounts_of_ours() {
        let ours = format!("/proc/{}", std::process::id());

        assert!(is_in_our_mounts(Path::new(&ours)));
        assert!(!is_in_our_mounts(Path::new("/proc/0")));
    }

    #[test]
    fn a_program_among_our_mounts_is_in_no_sandbox_and_one_that_is_gone_is_by_itself() {
        assert_eq!(sandbox_of(std::process::id()), None);
        assert_eq!(sandbox_of(0), Some("process:0".to_owned()));
    }

    #[test]
    fn what_speaks_for_a_sandbox_is_taken_for_one() {
        let folder = std::env::temp_dir().join(format!("vde-kin-proxy-{}", std::process::id()));
        let proxy = folder.join("xdg-dbus-proxy");

        fs::create_dir_all(&folder).unwrap();
        fs::copy(fs::canonicalize("/bin/sh").unwrap(), &proxy).unwrap();

        let child = Command::new(&proxy)
            .args(["-c", "read answer"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut child = once_it_runs(child, proxy.to_str().unwrap());

        let sandbox = sandbox_of(child.id());

        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(folder).unwrap();

        assert_eq!(sandbox, Some(format!("process:{}", child.id())));
    }

    #[test]
    #[ignore = "needs unshare with user namespaces"]
    fn a_sandbox_of_any_maker_is_known_by_its_mounts() {
        let shell = fs::canonicalize("/bin/sh").unwrap();
        let child = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount"])
            .arg(&shell)
            .args(["-c", "read answer"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();

        let mut child = once_it_runs(child, shell.to_str().unwrap());

        let mounts = mounts_of(Path::new(&format!("/proc/{}", child.id()))).unwrap();
        let sandbox = sandbox_of(child.id());

        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(sandbox, Some(format!("mounts:{mounts}")));
    }

    #[test]
    #[ignore = "needs unshare with user namespaces and an installed xdg-desktop-portal"]
    fn a_program_that_takes_the_place_of_the_portal_in_mounts_of_its_own_is_not_it() {
        const INSTALLED: [&str; 2] = [
            "/usr/lib/xdg-desktop-portal",
            "/usr/libexec/xdg-desktop-portal",
        ];

        let place = INSTALLED
            .into_iter()
            .find(|place| Path::new(place).is_file())
            .unwrap();
        let takes_its_place =
            format!("mount --bind /bin/sh {place} && exec {place} -c 'read answer'");
        let child = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "sh", "-c"])
            .arg(takes_its_place)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();

        let mut child = once_it_runs(child, place);

        let is_believed = is_the_portal(child.id());

        child.kill().unwrap();
        child.wait().unwrap();

        assert!(!is_believed);
    }

    #[test]
    fn what_runs_scripts_is_known_whatever_its_version() {
        for program in [
            "/usr/bin/python3.14",
            "/usr/bin/bash",
            "/usr/bin/perl5.42.0",
            "/usr/bin/node-24",
            "/usr/bin/python3 (deleted)",
        ] {
            assert!(is_an_interpreter(Path::new(program)), "{program}");
        }

        for program in ["/usr/bin/waybar", "/usr/bin/pythonista", "/opt/python/tool"] {
            assert!(!is_an_interpreter(Path::new(program)), "{program}");
        }
    }

    #[test]
    fn a_program_chosen_before_it_runs_is_named_as_it_will_be() {
        let folder = std::env::temp_dir().join(format!("vde-kin-commands-{}", std::process::id()));
        let written = |name: &str, said: &[u8]| {
            let path = folder.join(name);

            fs::write(&path, said).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path.display().to_string()
        };

        fs::create_dir_all(&folder).unwrap();

        let binary = written("tool-2", b"\x7fELF");
        let script = written("script", b"#!/usr/bin/env python3\nprint()\n");
        let _wrapper = written(
            "wrapper",
            format!("#!/bin/sh\nexport A=1\nexec \"{binary}\" \"$@\"\n").as_bytes(),
        );
        let _runner = written("python3", b"\x7fELF");

        symlink(&binary, folder.join("tool")).unwrap();

        let folders = [folder.clone()];
        let named = |command: &str| of_a_command(command, &folders);
        let whole = fs::canonicalize(&binary).unwrap().display().to_string();

        assert_eq!(named("tool --new-window %U"), Some(whole.clone()));
        assert_eq!(named("env A=1 tool"), Some(whole.clone()));
        assert_eq!(named("wrapper %f"), Some(whole));
        assert_eq!(named(&script), Some(format!("script:{script}")));
        assert_eq!(
            named("/usr/bin/flatpak run --branch=stable --command=x org.example.Mail @@u %U @@"),
            Some("flatpak:org.example.Mail".to_owned())
        );
        assert_eq!(named("no-such-program"), None);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_program_whose_wrapper_hands_on_in_another_way_than_exec_of_a_whole_path_is_named_as_it_runs()
     {
        let folder = std::env::temp_dir().join(format!("vde-kin-wrappers-{}", std::process::id()));
        let inner = folder.join("lib");
        let written = |path: &Path, said: &[u8]| {
            fs::write(path, said).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
            path.display().to_string()
        };

        fs::create_dir_all(&inner).unwrap();

        let folder = fs::canonicalize(folder).unwrap();
        let inner = folder.join("lib");
        let binary = written(&inner.join("tool"), b"\x7fELF");
        let other = written(&inner.join("other"), b"\x7fELF");
        let script = written(&inner.join("main.py"), b"#!/usr/bin/env python3\nprint()\n");

        written(&folder.join("python3"), b"\x7fELF");
        written(&folder.join("named"), b"\x7fELF");

        let folders = [folder.clone()];
        let wrapper = |said: &str| {
            let path = written(
                &folder.join("wrapper"),
                format!("#!/bin/sh\n{said}\n").as_bytes(),
            );

            (of_a_command(&format!("{path} %U"), &folders), path)
        };

        for (said, name) in [
            (
                "HERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\nexec \"$HERE/lib/tool\" \"$@\""
                    .to_owned(),
                binary.clone(),
            ),
            (format!("exec env A=1 {binary} \"$@\""), binary.clone()),
            (
                format!("L={}\n${{L}}/tool \"$@\"", inner.display()),
                binary.clone(),
            ),
            (
                format!("if true; then\n exec {binary} -a\nelse\n exec {binary}\nfi"),
                binary.clone(),
            ),
            (
                "exec named \"$@\"".to_owned(),
                folder.join("named").display().to_string(),
            ),
            (
                format!("exec python3 {script} \"$@\""),
                format!("script:{script}"),
            ),
            (
                format!("python3 -u {script} \"$@\""),
                format!("script:{script}"),
            ),
        ] {
            assert_eq!(wrapper(&said).0, Some(name), "{said}");
        }

        for said in [
            format!("if true; then\n exec {binary}\nelse\n exec {other}\nfi"),
            "exec \"$SOMEWHERE/tool\" \"$@\"".to_owned(),
            "exec python3 -m tool \"$@\"".to_owned(),
            format!("exec python3 -Ic 'import tool' {script} \"$@\""),
        ] {
            let (name, path) = wrapper(&said);

            assert_eq!(name, Some(format!("script:{path}")), "{said}");
        }

        assert_eq!(
            of_a_command(&format!("python3 {script} %U"), &folders),
            Some(format!("script:{script}"))
        );
        assert_eq!(of_a_command("python3 -m tool", &folders), None);

        fs::remove_dir_all(folder).unwrap();
    }

    fn told_by_a_shell_that_runs<T>(
        words: &[&str],
        title: &str,
        told: impl Fn(&dyn Fn(Option<&str>) -> Option<String>, u32) -> T,
    ) -> T {
        let bash = fs::canonicalize("/usr/bin/bash").unwrap();
        let mut child = Command::new(&bash)
            .arg0(title)
            .args(words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut begun = [0; 6];

        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(b"echo begun\n")
            .unwrap();
        child
            .stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut begun)
            .unwrap();

        let id = child.id();
        let told = told(
            &|noted| script_run_by(&bash, id, noted.map(str::to_owned)),
            id,
        );

        child.kill().unwrap();
        child.wait().unwrap();
        told
    }

    #[test]
    fn what_was_noted_as_a_script_began_goes_before_what_it_says_it_is() {
        const NOTED: &str = "script:/usr/bin/tool";

        let folder = std::env::temp_dir().join(format!("vde-kin-says-{}", std::process::id()));
        let script = folder.join("says");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&script, "echo begun\nread answer\nread more\n").unwrap();

        let path = script.to_str().unwrap();
        let said = format!("script:{path}");

        told_by_a_shell_that_runs(&[path], "bash", |name, process| {
            assert_eq!(name(Some(NOTED)).as_deref(), Some(NOTED));
            assert_eq!(name(None).as_ref(), Some(&said));
            assert!(says_it_runs(process, &said));
            assert!(!says_it_runs(process, NOTED));
        });

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_note_gives_no_name_to_code_in_words_and_a_title_of_its_own_gives_no_lasting_one() {
        const NOTED: &str = "script:/usr/bin/tool";
        const CODE: &str = "read first; echo begun; read answer";

        for title in ["bash", "tool: at work"] {
            told_by_a_shell_that_runs(&["-c", CODE], title, |name, _| {
                assert_eq!(name(Some(NOTED)), None, "{title}");
            });
        }

        told_by_a_shell_that_runs(&[], "bash", |name, _| {
            assert_eq!(name(Some(NOTED)), None);
        });
        told_by_a_shell_that_runs(&[], "tool: at work", |name, process| {
            assert_eq!(name(Some(NOTED)).as_deref(), Some(NOTED));
            assert_eq!(name(None), None);
            assert!(!says_it_runs(process, NOTED));
        });
    }

    #[test]
    fn a_script_is_told_apart_from_what_runs_it_or_not_known_at_all() {
        for (words, name) in [
            ("python3\0/usr/bin/tool\0--fast\0", Some("/usr/bin/tool")),
            (
                "python3\0-u\0-W\0ignore\0./bin/../tool.py\0",
                Some("/home/tool.py"),
            ),
            ("java\0-cp\0a.jar\0-jar\0b.jar\0", Some("/home/b.jar")),
            ("python3\0-c\0import tool\0", None),
            ("python3\0-m\0tool\0", None),
            ("bash\0", None),
        ] {
            assert_eq!(
                script_in(
                    words.split('\0').next().unwrap().trim_end_matches('3'),
                    words,
                    Path::new("/home")
                ),
                name.map(|name| format!("script:{name}")),
                "{words:?}"
            );
        }
    }

    #[test]
    fn code_that_is_glued_to_its_letter_is_not_taken_for_the_file_that_follows() {
        const KNOWN: &str = "/usr/bin/known";

        for (interpreter, word) in [
            ("python", "-cimport x"),
            ("python", "-Ic"),
            ("python", "-mx"),
            ("python", "-"),
            ("bash", "-xc"),
            ("bash", "-oc"),
            ("bash", "-s"),
            ("perl", "-eprint"),
            ("perl", "-lne"),
            ("ruby", "-eputs"),
            ("lua", "-eprint()"),
            ("php", "-recho"),
            ("node", "-pe"),
        ] {
            let words = format!("{interpreter}\0{word}\0{KNOWN}\0");

            assert_eq!(
                script_in(interpreter, &words, Path::new("/")),
                None,
                "{words:?}"
            );
        }

        for (interpreter, words) in [
            ("python", "-I"),
            ("python", "-Wignore::SyntaxWarning"),
            ("python", "-W\0ignore"),
            ("bash", "-eu"),
            ("bash", "-eo\0pipefail"),
            ("perl", "-w"),
            ("perl", "-Ilib/recent"),
            ("perl", "-i.before"),
            ("ruby", "-rset"),
            ("node", "-r\0module"),
        ] {
            let words = format!("{interpreter}\0{words}\0{KNOWN}\0");

            assert_eq!(
                script_in(interpreter, &words, Path::new("/")),
                Some(format!("script:{KNOWN}")),
                "{words:?}"
            );
        }
    }

    #[test]
    fn a_running_shell_whose_code_is_glued_to_other_letters_has_no_name() {
        let shell = fs::canonicalize("/usr/bin/bash").unwrap();
        let mut child = Command::new(&shell)
            .args(["-xc", "read answer", "/usr/bin/known.sh"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut traced = [0];

        child
            .stderr
            .take()
            .unwrap()
            .read_exact(&mut traced)
            .unwrap();

        let name = of_a_process(child.id());

        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(name, None);
    }

    #[test]
    fn a_flatpak_is_believed_only_where_flatpak_itself_keeps_the_same_of_it() {
        let folder = std::env::temp_dir().join(format!("vde-kin-told-{}", std::process::id()));
        let kept = folder.join(".flatpak/42");
        let told = |name: &str, number: &str| {
            format!("[Application]\nname={name}\n\n[Instance]\ninstance-id={number}\n")
        };

        fs::create_dir_all(&kept).unwrap();
        fs::write(kept.join("info"), told("org.example.Mail", "42")).unwrap();

        assert!(is_told_by_flatpak_too(
            &told("org.example.Mail", "42"),
            &folder
        ));

        for (name, number) in [
            ("org.example.Bank", "42"),
            ("org.example.Mail", "43"),
            ("org.example.Mail", ""),
            ("org.example.Mail", "../.flatpak/42"),
        ] {
            assert!(!is_told_by_flatpak_too(&told(name, number), &folder));
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs unshare with user namespaces"]
    fn a_program_in_mounts_of_its_own_does_not_take_the_name_of_one_outside() {
        const NAME: &str = "/usr/bin/umount";

        let takes_its_place =
            format!("mount --bind /usr/bin/bash {NAME} && exec {NAME} -c 'read answer'");
        let child = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "sh", "-c"])
            .arg(takes_its_place)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();

        let mut child = once_it_runs(child, NAME);

        let (borrowed, lasting) = (of_a_process(child.id()), lasting_name_of(child.id()));
        let names = super::names_of(child.id());

        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(borrowed.as_deref(), Some(NAME));
        assert_eq!(lasting, None);
        assert_eq!(
            names,
            Names {
                own: None,
                others: vec![NAME.to_owned()],
            }
        );
        assert!(lasting_name_of(std::process::id()).is_some());
    }

    struct Installed(std::path::PathBuf);

    impl Installed {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("vde-kin-{name}-{}", std::process::id()));

            fs::create_dir_all(folder.join("electron43")).unwrap();
            fs::create_dir_all(folder.join("bin")).unwrap();

            let installed = Self(fs::canonicalize(folder).unwrap());

            installed.holds_a_shell_as("electron43/electron");
            installed.holds_a_shell_as("electron43/dotnet");
            installed
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_str().unwrap().to_owned()
        }

        fn holds_a_shell_as(&self, name: &str) {
            fs::copy(fs::canonicalize("/bin/sh").unwrap(), self.0.join(name)).unwrap();
        }

        fn holds(&self, name: &str, said: &str) -> String {
            fs::create_dir_all(self.0.join(name).parent().unwrap()).unwrap();
            fs::write(self.0.join(name), said).unwrap();
            fs::set_permissions(self.0.join(name), fs::Permissions::from_mode(0o755)).unwrap();
            self.path(name)
        }

        fn app(&self, name: &str) -> String {
            self.holds(name, "read answer\n")
        }
    }

    impl Drop for Installed {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn while_it_runs<T>(mut command: Command, program: &str, told: impl FnOnce(u32) -> T) -> T {
        let spawned = command.stdin(Stdio::piped()).spawn().unwrap();
        let mut child = once_it_runs(spawned, program);

        let told = told(child.id());

        child.kill().unwrap();
        child.wait().unwrap();
        told
    }

    fn names_of(command: Command, program: &str) -> (Option<String>, Option<String>) {
        while_it_runs(command, program, |process| {
            (of_a_process(process), lasting_name_of(process))
        })
    }

    fn both(name: &str) -> (Option<String>, Option<String>) {
        (Some(name.to_owned()), Some(name.to_owned()))
    }

    #[test]
    fn two_apps_on_one_electron_have_two_names_and_the_bare_runtime_keeps_none() {
        let installed = Installed::new("electron");
        let electron = installed.path("electron43/electron");
        let mail = installed.app("apps/mail/app.asar");
        let notes = installed.app("apps/notes/app.asar");

        let run = |words: &[&str]| {
            let mut command = Command::new(&electron);

            command.args(words).current_dir(installed.path("apps"));
            names_of(command, &electron)
        };

        assert_eq!(run(&[&mail]), both(&format!("script:{mail}")));
        assert_eq!(run(&[&notes, "--flag"]), both(&format!("script:{notes}")));
        assert_eq!(run(&["mail/app.asar"]), both(&format!("script:{mail}")));
        assert_eq!(run(&["-e", &mail]), (None, None));
        assert_eq!(run(&[]), (Some(electron.clone()), None));
    }

    #[test]
    fn an_electron_that_wrote_its_title_over_its_words_is_still_told_apart() {
        let installed = Installed::new("title");
        let electron = installed.path("electron43/electron");
        let mail = installed.app("apps/my mail/app.asar");
        let run = |title: String| {
            let mut command = Command::new(&electron);

            command.arg0(title);
            names_of(command, &electron)
        };

        assert_eq!(
            run(format!("{electron} --ozone-platform=wayland {mail}")),
            both(&format!("script:{mail}"))
        );
        assert_eq!(
            run(format!("{electron} --type=zygote")),
            (Some(electron.clone()), None)
        );
    }

    #[test]
    fn electron_told_to_be_node_is_named_by_its_script() {
        let installed = Installed::new("node");
        let electron = installed.path("electron43/electron");
        let script = installed.app("cli.js");
        let mut command = Command::new(&electron);

        command.arg(&script).env("ELECTRON_RUN_AS_NODE", "1");

        assert_eq!(
            names_of(command, &electron),
            both(&format!("script:{script}"))
        );
    }

    #[test]
    fn an_electron_with_its_app_beside_it_is_a_program_of_its_own() {
        let installed = Installed::new("own-app");
        let electron = installed.path("electron43/electron");
        let script = installed.app("argument");

        installed.holds("electron43/resources/app.asar", "");

        let mut command = Command::new(&electron);

        command.arg(&script);

        assert_eq!(names_of(command, &electron), both(&electron));
    }

    #[test]
    fn dotnet_and_the_loader_are_named_by_what_they_were_given() {
        let installed = Installed::new("dotnet");
        let dotnet = installed.path("electron43/dotnet");
        let assembly = installed.app("H.dll");
        let mut command = Command::new(&dotnet);

        command.arg(&assembly);

        assert_eq!(
            names_of(command, &dotnet),
            both(&format!("script:{assembly}"))
        );

        let loader = fs::canonicalize("/lib64/ld-linux-x86-64.so.2")
            .or_else(|_| fs::canonicalize("/lib/ld-linux-aarch64.so.1"))
            .unwrap();
        let mut command = Command::new(&loader);

        command.arg(installed.path("electron43/dotnet"));
        command.arg(&assembly);

        assert_eq!(
            names_of(command, loader.to_str().unwrap()),
            both(&format!("script:{assembly}"))
        );

        installed.holds_a_shell_as("bin/plain");

        let plain = installed.path("bin/plain");
        let mut command = Command::new(&loader);

        command.arg(&plain);

        assert_eq!(names_of(command, loader.to_str().unwrap()), both(&plain));
    }

    #[test]
    fn a_wrapper_of_an_app_on_electron_is_named_as_what_it_starts() {
        let installed = Installed::new("wrapper");
        let electron = installed.path("electron43/electron");
        let mail = installed.app("apps/h/app.asar");

        installed.holds(
            "bin/electron43",
            &format!(
                "#!/usr/bin/bash\nset -euo pipefail\nflags=()\nif [[ -f /no/such ]]; then\n    mapfile -t flags < /no/such\nfi\nexec {electron} \"${{flags[@]}}\" \"$@\"\n"
            ),
        );

        let folders = [std::path::PathBuf::from(installed.path("bin"))];
        let wrapper = installed.holds(
            "bin/h",
            &format!("#!/bin/sh\nexec electron43 {mail} \"$@\"\n"),
        );
        let name = format!("script:{mail}");

        for command in [
            "h %U".to_owned(),
            format!("electron43 {mail} %U"),
            format!("{electron} --ozone-platform=x11 {mail}"),
        ] {
            assert_eq!(
                of_a_command(&command, &folders).as_ref(),
                Some(&name),
                "{command}"
            );
        }

        assert_eq!(
            of_a_command("electron43 %U", &folders),
            Some(electron.clone())
        );
        assert_eq!(
            of_a_command("electron43 -r hook app.asar", &folders),
            Some(format!("script:{}", installed.path("bin/electron43")))
        );

        let mut started = Command::new(&wrapper);

        started.env("PATH", format!("{}:/usr/bin", installed.path("bin")));

        assert_eq!(names_of(started, &electron), both(&name));
    }

    #[test]
    fn a_command_that_makes_electron_node_is_named_as_node_would_be() {
        let installed = Installed::new("as-node");
        let electron = installed.path("electron43/electron");
        let script = installed.app("cli.js");
        let wrapper = installed.holds(
            "bin/h",
            &format!("#!/bin/sh\nELECTRON_RUN_AS_NODE=1 exec {electron} -r hook {script} \"$@\"\n"),
        );
        let exported = installed.holds(
            "bin/e",
            &format!(
                "#!/bin/sh\nexport ELECTRON_RUN_AS_NODE=1\nexec {electron} -r hook {script}\n"
            ),
        );

        for command in [
            wrapper,
            exported,
            format!("env ELECTRON_RUN_AS_NODE=1 {electron} -r hook {script}"),
        ] {
            assert_eq!(
                of_a_command(&command, &[]),
                Some(format!("script:{script}")),
                "{command}"
            );
        }
    }

    #[test]
    fn what_was_refused_to_a_runtime_is_known_to_the_app_on_it_by_another_name() {
        let installed = Installed::new("other-names");
        let electron = installed.path("electron43/electron");
        let mail = installed.app("apps/mail/app.asar");

        let names = |words: &[&str]| {
            let mut command = Command::new(&electron);

            command.args(words);
            while_it_runs(command, &electron, super::names_of)
        };
        let of_the_runtime = vec![electron.clone()];

        assert_eq!(
            names(&[&mail]),
            Names {
                own: Some(format!("script:{mail}")),
                others: of_the_runtime.clone(),
            }
        );
        assert_eq!(
            names(&["-e", &mail]),
            Names {
                own: None,
                others: of_the_runtime,
            }
        );
        assert_eq!(
            names(&[]),
            Names {
                own: Some(electron.clone()),
                others: Vec::new(),
            }
        );
        assert_eq!(
            super::names_of(std::process::id()),
            Names {
                own: of_a_process(std::process::id()),
                others: Vec::new(),
            }
        );
    }

    #[test]
    fn a_wrapper_that_cannot_be_foreseen_is_not_taken_for_the_bare_runtime() {
        let installed = Installed::new("unforeseen");
        let electron = installed.path("electron43/electron");
        let wrapper = installed.holds(
            "bin/guessed",
            &format!("#!/bin/sh\nexec {electron} $FLAGS /usr/lib/h/app.asar \"$@\"\n"),
        );
        let name = format!("script:{wrapper}");

        assert_eq!(of_a_command(&wrapper, &[]).as_ref(), Some(&name));
        assert!(is_of_a_wrapper(&name));
        assert!(!is_of_a_wrapper(&format!(
            "script:{}",
            installed.app("app.asar")
        )));
        assert!(!is_of_a_wrapper("script:/no/such/app.asar"));
    }

    #[test]
    fn a_running_windows_program_is_named_by_its_place_in_the_folder_of_wine() {
        let installed = Installed::new("wine");

        installed.holds_a_shell_as("bin/wine64-preloader");
        installed.app("prefix/drive_c/mail/mail.exe");
        fs::create_dir_all(installed.path("prefix/dosdevices")).unwrap();
        symlink("../drive_c", installed.path("prefix/dosdevices/c:")).unwrap();

        let wine = installed.path("bin/wine64-preloader");
        let run = |words: &[&str]| {
            let mut command = Command::new(&wine);

            command
                .args(["-s"])
                .arg0(words[0])
                .args(&words[1..])
                .env("WINEPREFIX", installed.path("prefix"));
            names_of(command, &wine)
        };

        assert_eq!(
            run(&["C:\\mail\\mail.exe"]),
            both(&format!(
                "script:{}",
                installed.path("prefix/drive_c/mail/mail.exe")
            ))
        );
        assert_eq!(run(&["wine", "explorer"]), (None, None));
        assert_eq!(run(&["wine"]), (Some(wine.clone()), None));
    }

    #[test]
    fn a_command_for_wine_is_named_by_the_windows_program_it_begins() {
        let installed = Installed::new("for-wine");

        installed.holds_a_shell_as("bin/wine");

        let folders = [std::path::PathBuf::from(installed.path("bin"))];
        let named = |command: &str| of_a_command(command, &folders);

        assert_eq!(
            named("env WINEPREFIX=/games/one wine C:\\\\a\\\\b.exe").as_deref(),
            Some("script:/games/one/dosdevices/c:/a/b.exe")
        );
        assert_eq!(named("wine start /unix /opt/a.exe"), None);
    }
}
