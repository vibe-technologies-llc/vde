use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use vde_programs::{DoubleClickRuns, Entry, Error, Mimes, Openers, holds_text, run_a_file};
use vde_toolkit::Desk;

use crate::{
    files::{Files, Message, told},
    keeping, words,
};

const TEXT: &str = "text/plain";

struct ProgramFile {
    path: PathBuf,
    kind: String,
    editor: Option<Entry>,
    runner: Option<Entry>,
}

impl ProgramFile {
    fn open(
        &self,
        runs: Option<&DoubleClickRuns>,
        mimes: &Mimes,
        environment: &[(&str, String)],
    ) -> Option<String> {
        let path = std::slice::from_ref(&self.path);

        let opened = if runs.is_some_and(|runs| runs.holds(&self.path)) {
            match run_a_file(&self.path, &self.kind, mimes, environment) {
                Err(error @ Error::NothingRunsIt { .. }) => match &self.runner {
                    Some(runner) => vde_programs::open(runner, path, environment),
                    None => Err(error),
                },

                run => run,
            }
        } else {
            match self.editor.as_ref().filter(|_| holds_text(&self.path)) {
                Some(editor) => vde_programs::open(editor, path, environment),
                None => return Some(words::run_not_allowed(name_of(&self.path))),
            }
        };

        opened.err().map(|error| told(&error))
    }
}

impl Files {
    pub fn double_click_runs(&self) -> Option<DoubleClickRuns> {
        self.runs_kept_in
            .clone()
            .map(DoubleClickRuns::kept_in)
            .or_else(DoubleClickRuns::of_the_person)
    }

    pub fn open_program_files(&self, files: Vec<(PathBuf, String)>, desk: &Desk<Message>) {
        let programs: Vec<ProgramFile> = files
            .into_iter()
            .map(|(path, kind)| self.program_file(path, kind))
            .collect();
        let (runs, mimes, openers, post) = (
            self.double_click_runs(),
            Arc::clone(&self.mimes),
            Arc::clone(&self.openers),
            desk.post(),
        );

        thread::spawn(move || {
            let environment = vde_toolkit::said_to_a_new_program();

            for program in programs {
                if let Some(address) = keeping::address_in(&program.path) {
                    let said = visited(&address, &openers, &mimes, &environment);

                    if let Some(said) = said {
                        post.send(Message::Say(said));
                    }

                    continue;
                }

                if let Some(said) = program.open(runs.as_ref(), &mimes, &environment) {
                    post.send(Message::Say(said));
                }
            }
        });
    }

    pub fn run_on_double_click(&mut self, is_run: bool, desk: &Desk<Message>) {
        let path = match self.doing.about.all.as_slice() {
            [one] => one.path.clone(),
            _ => return,
        };
        let Some(runs) = self.double_click_runs() else {
            return;
        };

        if let Some(shown) = &mut self.doing.properties {
            shown.facts.is_run_by_double_click = Some(is_run);
        }

        let post = desk.post();

        thread::spawn(move || {
            if let Err(error) = runs.set(&path, is_run) {
                post.send(Message::Say(told(&error)));
            }
        });
    }

    fn program_file(&self, path: PathBuf, kind: String) -> ProgramFile {
        let is_an_editor = |program: &&Entry| {
            program
                .opens
                .iter()
                .any(|opened| self.mimes.known_as(opened) == TEXT)
        };
        let of_its_kind = self.openers.of(&kind, &self.mimes);

        let editor = of_its_kind
            .iter()
            .copied()
            .find(is_an_editor)
            .or_else(|| self.openers.of(TEXT, &self.mimes).first().copied())
            .cloned();
        let runner = of_its_kind
            .iter()
            .copied()
            .find(|program| !is_an_editor(program))
            .cloned();

        ProgramFile {
            path,
            kind,
            editor,
            runner,
        }
    }
}

fn visited(
    address: &str,
    openers: &Openers,
    mimes: &Mimes,
    environment: &[(&str, String)],
) -> Option<String> {
    let (scheme, _) = address.split_once(':')?;
    let scheme = scheme.to_lowercase();

    match openers
        .of(&format!("x-scheme-handler/{scheme}"), mimes)
        .first()
    {
        Some(program) => vde_programs::visit(program, address, environment)
            .err()
            .map(|error| told(&error)),
        None => Some(words::nothing_opens_links().to_owned()),
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    use vde_programs::{Entry, Openers};
    use vde_toolkit::{App, Desk};

    use crate::{
        files::{Files, Message},
        words,
    };

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-running-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn script(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);

            fs::write(&path, "#!/bin/sh\n: > \"$0.ran\"\n").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        fn files(&self, openers: Openers) -> Files {
            let mut files = Files::new(self.0.clone());

            files.runs_kept_in = Some(self.0.join("double-click-runs"));
            files.openers = Arc::new(openers);
            files
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn appears(file: &Path) -> bool {
        let began = Instant::now();

        while !file.exists() && began.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(10));
        }

        file.exists()
    }

    #[test]
    fn a_script_is_run_by_a_double_click_only_once_that_very_file_was_allowed() {
        let folder = Scratch::new("allowed");
        let (script, other) = (folder.script("tidy.sh"), folder.script("other.sh"));
        let mut files = folder.files(Openers::default());
        let mut desk = Desk::default();

        files.update(Message::Open(vec![script.clone()]), &mut desk);

        assert!(matches!(
            desk.next_posted(Duration::from_secs(10)),
            Some(Message::Say(said)) if said == words::run_not_allowed("tidy.sh")
        ));
        assert!(!folder.0.join("tidy.sh.ran").exists());

        files
            .double_click_runs()
            .unwrap()
            .set(&script, true)
            .unwrap();
        files.update(Message::Open(vec![script]), &mut desk);

        assert!(appears(&folder.0.join("tidy.sh.ran")));

        files.update(Message::Open(vec![other]), &mut desk);

        assert!(matches!(
            desk.next_posted(Duration::from_secs(10)),
            Some(Message::Say(said)) if said == words::run_not_allowed("other.sh")
        ));
        assert!(!folder.0.join("other.sh.ran").exists());
    }

    #[test]
    fn a_script_that_was_not_allowed_opens_in_the_text_editor_and_not_in_what_would_run_it() {
        let folder = Scratch::new("editor");
        let script = folder.script("tidy.sh");
        let program = |id: &str, opens: &str, leaves: &str| Entry {
            opens: vec![opens.to_owned()],
            ..Entry::of_a_command(
                id.to_owned(),
                format!("cp %f {}", folder.0.join(leaves).display()),
            )
        };
        let openers = Openers::with(
            vec![
                program("runner", "application/x-shellscript", "run-by-runner"),
                program("editor", "text/plain", "read-by-editor"),
            ],
            &[],
        );

        let mut files = folder.files(openers);

        files.update(Message::Open(vec![script]), &mut Desk::default());

        assert!(appears(&folder.0.join("read-by-editor")));
        assert!(!folder.0.join("run-by-runner").exists());
        assert!(!folder.0.join("tidy.sh.ran").exists());
    }
}
