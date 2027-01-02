use std::collections::HashMap;

use vde_core::Picture;
use vde_programs::{Dress, Entry, Shelf};
use vde_toolkit::{config::Settings, theme::Appearance};

use crate::kept::Kept;

#[derive(Clone, Debug)]
pub struct Program {
    pub name: String,
    pub icon: Option<Picture>,
}

#[derive(Clone, Debug, Default)]
pub struct Signs {
    pub programs: HashMap<String, Option<Program>>,
}

#[derive(Debug, Default)]
pub struct Finder {
    entries: Vec<Entry>,
    icons: Shelf,
}

impl Signs {
    pub fn program(&self, kept: &Kept) -> Option<&Program> {
        self.programs.get(kept.program.as_deref()?)?.as_ref()
    }

    pub fn lacks(&self, kept: &Kept) -> bool {
        kept.program
            .as_ref()
            .is_some_and(|app_id| !self.programs.contains_key(app_id))
    }

    pub fn learn(&mut self, found: Self) {
        self.programs.extend(found.programs);
    }
}

impl Finder {
    pub fn finds(&mut self, kept: &[Kept], known: &Signs) -> Signs {
        const PROGRAM: u32 = 32;

        let mut found = Signs::default();
        let wanted: Vec<&Kept> = kept.iter().filter(|kept| known.lacks(kept)).collect();

        if wanted.is_empty() {
            return found;
        }

        let dress = dress_of(&Settings::load().unwrap_or_default());

        for kept in wanted {
            if let Some(app_id) = &kept.program
                && !known.programs.contains_key(app_id)
            {
                if vde_programs::of_a_window(&self.entries, app_id).is_none() {
                    self.entries = vde_programs::all();
                }

                let program =
                    vde_programs::of_a_window(&self.entries, app_id).map(|entry| Program {
                        name: entry.name.clone(),
                        icon: entry
                            .icon
                            .as_deref()
                            .and_then(|icon| self.icons.icons(&dress).drawn(icon, PROGRAM)),
                    });

                found.programs.insert(app_id.clone(), program);
            }
        }

        found
    }
}

fn dress_of(settings: &Settings) -> Dress {
    Dress {
        theme: settings.icons.theme.clone(),
        folders: settings.folders(),
        is_on_dark: settings.appearance == Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    }
}
