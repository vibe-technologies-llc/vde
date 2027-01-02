use std::{
    fs,
    path::{Path, PathBuf},
    slice, thread,
};

use vde_load::Who;
use vde_programs::{FOLDER, Mimes, Openers, open, own};
use vde_toolkit::Post;

use crate::{app::Message, words};

pub fn finds_the_file_of(who: Who, name: String, post: Post<Message>) {
    thread::spawn(move || {
        post.send(match file_of(who) {
            Some(path) => Message::ShowsTheFolder(path),
            None => Message::Failed(words::file_not_found(name)),
        });
    });
}

fn file_of(who: Who) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{}/exe", who.pid))
        .ok()
        .filter(|path| path.exists())
}

pub fn shows(path: PathBuf) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || shown(&path));
}

fn shown(path: &Path) {
    let environment = vde_toolkit::said_to_a_new_program();

    let opened = match own("vde-files") {
        Some(mut files) => {
            files.command = files.command.replace("%f", "--show %f");
            open(&files, slice::from_ref(&path.to_path_buf()), &environment)
        }

        None => {
            let folder = path.parent().unwrap_or(path).to_path_buf();
            let openers = Openers::load();

            match openers.of(FOLDER, &Mimes::load()).first() {
                Some(program) => open(program, slice::from_ref(&folder), &environment),
                None => Ok(()),
            }
        }
    };

    if let Err(error) = opened {
        eprintln!("vde-tasks: {} was not shown: {error}", path.display());
    }
}

pub fn runs(command: String, post: Post<Message>) {
    thread::spawn(move || {
        if let Err(error) = vde_programs::run(&command, &vde_toolkit::said_to_a_new_program()) {
            eprintln!("vde-tasks: {command} was not run: {error}");
            post.send(Message::Failed(words::not_started(command)));
        }
    });
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use vde_load::Who;

    use super::file_of;

    #[test]
    fn the_file_of_a_process_is_found_while_it_runs() {
        let who = Who {
            pid: process::id(),
            began: 0,
        };

        assert_eq!(file_of(who), env::current_exe().ok());
        assert_eq!(file_of(Who { pid: 0, began: 0 }), None);
    }
}
