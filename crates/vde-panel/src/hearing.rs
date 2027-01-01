use std::collections::BTreeSet;

use vde_programs::{FLATPAK, LastUsed, of_a_process};
use vde_status::{Behind, Permission, Sound};

#[derive(Debug, Default)]
pub struct Hearing {
    programs: BTreeSet<String>,
}

impl Hearing {
    pub fn changes(&mut self, sound: Option<&Sound>) -> Vec<String> {
        let now: BTreeSet<String> = sound
            .into_iter()
            .flat_map(|sound| &sound.listeners)
            .filter_map(|listener| named(listener.behind.as_ref()?))
            .collect();
        let before = std::mem::replace(&mut self.programs, now);

        before
            .symmetric_difference(&self.programs)
            .cloned()
            .collect()
    }
}

fn named(behind: &Behind) -> Option<String> {
    match behind {
        Behind::App(app) => Some(format!("{FLATPAK}{app}")),
        Behind::Process(process) => of_a_process(*process),
    }
}

pub fn remember(programs: &[String]) {
    for program in programs {
        if let Err(error) = LastUsed::remember(program, Permission::Microphone.key()) {
            eprintln!("vde-panel: when a program used the microphone is not kept: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process;

    use vde_programs::of_a_process;
    use vde_status::{Behind, Listener, Sound};

    use super::Hearing;

    fn heard_by(programs: &[Behind]) -> Sound {
        Sound {
            listeners: programs
                .iter()
                .map(|program| Listener {
                    behind: Some(program.clone()),
                    ..Listener::default()
                })
                .collect(),
            ..Sound::default()
        }
    }

    #[test]
    fn a_use_of_the_microphone_is_told_as_it_begins_and_as_it_ends() {
        const CHAT: &str = "flatpak:org.example.Chat";

        let chat = Behind::App("org.example.Chat".to_owned());
        let notes = Behind::Process(process::id());
        let name_of_notes = of_a_process(process::id()).unwrap();

        let both = heard_by(&[chat.clone(), notes.clone()]);
        let mut hearing = Hearing::default();

        assert_eq!(
            hearing.changes(Some(&heard_by(std::slice::from_ref(&chat)))),
            [CHAT]
        );
        assert!(hearing.changes(Some(&heard_by(&[chat]))).is_empty());
        assert_eq!(hearing.changes(Some(&both)), [name_of_notes.as_str()]);
        assert_eq!(hearing.changes(Some(&heard_by(&[notes]))), [CHAT]);
        assert_eq!(hearing.changes(None), [name_of_notes]);
    }
}
