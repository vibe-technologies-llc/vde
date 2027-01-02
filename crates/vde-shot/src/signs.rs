use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    thread,
};

use vde_core::Picture;
use vde_programs::{Dress, Shelf};
use vde_toolkit::{config::Settings, theme::Appearance};

#[derive(Clone, Debug)]
pub struct Sign {
    pub name: String,
    pub icon: Option<Picture>,
}

#[derive(Clone, Debug, Default)]
pub struct Signs(Arc<OnceLock<HashMap<String, Sign>>>);

impl Signs {
    pub fn of(&self, program: &str) -> Option<&Sign> {
        self.0.get()?.get(program)
    }

    #[cfg(test)]
    pub fn known<const COUNT: usize>(signs: [(&str, Sign); COUNT]) -> Self {
        let signs: HashMap<_, _> = signs
            .map(|(program, sign)| (program.to_owned(), sign))
            .into();

        Self(Arc::new(OnceLock::from(signs)))
    }

    pub fn look_for(&self, programs: Vec<String>, told: impl FnOnce() + Send + 'static) {
        if programs.is_empty() || self.0.get().is_some() {
            return;
        }

        let known = Arc::clone(&self.0);

        thread::spawn(move || {
            known.get_or_init(|| found(programs));
            told();
        });
    }
}

fn found(programs: Vec<String>) -> HashMap<String, Sign> {
    const SIDE: u32 = 32;

    let settings = Settings::load().unwrap_or_default();
    let dress = Dress {
        theme: settings.icons.theme.clone(),
        folders: settings.folders(),
        is_on_dark: settings.appearance == Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    };
    let entries = vde_programs::all();
    let mut shelf = Shelf::default();

    let icons = shelf.icons(&dress);

    programs
        .into_iter()
        .filter_map(|program| {
            let entry = vde_programs::of_a_window(&entries, &program)?;
            let sign = Sign {
                name: entry.name.clone(),
                icon: entry
                    .icon
                    .as_deref()
                    .and_then(|icon| icons.drawn(icon, SIDE)),
            };

            Some((program, sign))
        })
        .collect()
}
