use std::{
    path::{Path, PathBuf},
    slice, thread,
};

use vde_programs::{FOLDER, Mimes, Openers, is_a_program, open, own};

pub const TOKEN: &str = "XDG_ACTIVATION_TOKEN";

pub fn opens(path: PathBuf, token: Option<String>) {
    thread::spawn(move || {
        let mimes = Mimes::load();
        let kind = mimes.of_a_file(&path);

        if kind != FOLDER && is_a_program(&mimes, &kind) {
            shown(&path, token);
        } else {
            opened(&path, &kind, &mimes, token);
        }
    });
}

pub fn shows(path: PathBuf, token: Option<String>) {
    thread::spawn(move || shown(&path, token));
}

fn shown(path: &Path, token: Option<String>) {
    let folder = path.parent().unwrap_or(path);

    match own("vde-files") {
        Some(mut files) if path.exists() => {
            files.command = files.command.replace("%f", "--show %f");

            if let Err(error) = open(&files, &[path.to_path_buf()], &said(token)) {
                eprintln!("vde-fetch: {} was not shown: {error}", path.display());
            }
        }

        _ => opened(folder, FOLDER, &Mimes::load(), token),
    }
}

fn opened(path: &Path, kind: &str, mimes: &Mimes, token: Option<String>) {
    let path = path.to_path_buf();
    let openers = Openers::load();

    if let Some(program) = openers.of(kind, mimes).first()
        && let Err(error) = open(program, slice::from_ref(&path), &said(token))
    {
        eprintln!("vde-fetch: {} was not opened: {error}", path.display());
    }
}

fn said(token: Option<String>) -> Vec<(&'static str, String)> {
    token.map(|token| (TOKEN, token)).into_iter().collect()
}
