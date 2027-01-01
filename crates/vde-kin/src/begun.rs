use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process,
};

use rustix::fs::{XattrFlags, getxattr, setxattr};

use crate::naming::{SCRIPT, is_in_our_mounts, of_the_words};

pub const SCOPE_OF_VDE: &str = "app-VDE-";
const GROUPS: &str = "/sys/fs/cgroup";
const NOTE: &str = "user.vde.script";
const SCOPE: &str = ".scope";
const LETTERS_OF_CHANCE: usize = 8;

pub fn told_apart_by(process: u32, chance: u32) -> String {
    format!("{process:x}{chance:08x}")
}

pub fn notes_the_script_of(words: &[OsString]) -> io::Result<()> {
    let folders: Vec<PathBuf> = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default();
    let words: Option<Vec<&str>> = words.iter().map(|word| word.to_str()).collect();
    let script = words
        .and_then(|words| of_the_words(&words, &folders))
        .filter(|name| name.starts_with(SCRIPT));

    let Some(script) = script else {
        return Ok(());
    };
    let groups = fs::read_to_string("/proc/self/cgroup")?;
    let scope =
        begun_in(&groups, process::id(), Path::new(GROUPS)).ok_or(io::ErrorKind::NotFound)?;

    setxattr(scope, NOTE, script.as_bytes(), XattrFlags::empty())?;
    Ok(())
}

pub(crate) fn script_noted_for(process: u32) -> Option<String> {
    if !is_in_our_mounts(Path::new(&format!("/proc/{process}"))) {
        return None;
    }

    let groups = fs::read_to_string(format!("/proc/{process}/cgroup")).ok()?;

    noted_on(&begun_in(&groups, process, Path::new(GROUPS))?)
}

fn begun_in(groups: &str, process: u32, mounted: &Path) -> Option<PathBuf> {
    let group = groups.lines().find_map(|line| line.strip_prefix("0::/"))?;
    let (_, scope) = group.rsplit_once('/').unwrap_or(("", group));
    let (_, told_apart) = scope
        .strip_prefix(SCOPE_OF_VDE)?
        .strip_suffix(SCOPE)?
        .rsplit_once('-')?;
    let first = told_apart.get(..told_apart.len().checked_sub(LETTERS_OF_CHANCE)?)?;
    let is_the_first = u32::from_str_radix(first, 16) == Ok(process);

    is_the_first.then(|| mounted.join(group))
}

fn noted_on(scope: &Path) -> Option<String> {
    const MOST_READ: usize = 4096;

    let mut note = vec![0; MOST_READ];

    let length = getxattr(scope, NOTE, &mut note[..]).ok()?;

    note.truncate(length);
    String::from_utf8(note)
        .ok()
        .filter(|name| name.starts_with(SCRIPT))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path, process};

    use rustix::fs::{XattrFlags, setxattr};

    use super::{NOTE, begun_in, noted_on, told_apart_by};

    fn groups_of(process: u32) -> String {
        format!(
            "1:net_cls:/\n0::/user.slice/app.slice/app-VDE-a\\x2db-{}.scope\n",
            told_apart_by(process, 7)
        )
    }

    #[test]
    fn only_the_first_process_of_what_vde_began_is_known_by_its_scope() {
        let groups = groups_of(0x2a);
        let scope = "/groups/user.slice/app.slice/app-VDE-a\\x2db-2a00000007.scope";

        assert_eq!(
            begun_in(&groups, 0x2a, Path::new("/groups")).as_deref(),
            Some(Path::new(scope))
        );
        assert_eq!(begun_in(&groups, 0x2b, Path::new("/groups")), None);

        for other in [
            "",
            "0::/",
            "0::/app.slice/app-gnome-a-2a00000007.scope",
            "0::/app.slice/app-VDE-a-2a00000007.service",
            "0::/app.slice/app-VDE-a-7.scope",
            "0::/app.slice/app-VDE-a-2aä0000007.scope",
        ] {
            assert_eq!(begun_in(other, 0x2a, Path::new("/groups")), None, "{other}");
        }
    }

    #[test]
    fn what_was_noted_on_a_scope_is_read_from_it_and_only_the_name_of_a_script_counts() {
        let folder = env::temp_dir().join(format!("vde-kin-note-{}", process::id()));
        let notes = |said: &str| {
            setxattr(&folder, NOTE, said.as_bytes(), XattrFlags::empty()).unwrap();
        };

        fs::create_dir_all(&folder).unwrap();

        assert_eq!(noted_on(&folder), None);

        notes("script:/usr/bin/tool");

        assert_eq!(noted_on(&folder).as_deref(), Some("script:/usr/bin/tool"));

        notes("/usr/bin/waybar");

        assert_eq!(noted_on(&folder), None);

        fs::remove_dir_all(folder).unwrap();
    }
}
