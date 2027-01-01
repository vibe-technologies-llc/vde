use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub fn place_of(name: &str) -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
        .map(|folder| folder.join("vde").join(name))
}

pub fn keep(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }

    let beside = path.with_added_extension("new");

    fs::write(&beside, text)?;
    fs::rename(&beside, path)
}
