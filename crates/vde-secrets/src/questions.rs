use vde_words::common;
use vde_work::{Asked, Given, KeptSecret, Leave, WantsSecrets, WantsTheKeyring};

use crate::{
    error::NotAsked,
    host::{Asks, Reshaping, Wants},
    safe::Deed,
    words,
};

pub struct Windows;

impl Asks for Windows {
    fn to_open(&self, program: &str, asked: &Asked) -> Result<(), NotAsked> {
        WantsTheKeyring {
            program: program.to_owned(),
        }
        .put(asked)
        .map_err(|source| NotAsked::NoWindow { source })
    }

    fn for_leave(&self, wants: &Wants, asked: &Asked) -> Result<Option<Given>, NotAsked> {
        WantsSecrets {
            program: wants.program.clone(),
            doing: wants.doing,
            kept: wants
                .items
                .iter()
                .map(|item| KeptSecret {
                    label: item.label.clone(),
                    by: item.by.clone(),
                })
                .collect(),
        }
        .put(asked)
        .map_err(|source| NotAsked::NoWindow { source })
    }

    fn to_reshape(&self, wants: &Reshaping, asked: &Asked) -> Result<bool, NotAsked> {
        let entries = vde_programs::all();
        let (_, name) = vde_programs::kept_by(&entries, &wants.program);

        question(wants, name.as_deref())
            .put(asked)
            .map(|granted| granted.is_some())
            .map_err(|source| NotAsked::NoWindow { source })
    }
}

fn question(wants: &Reshaping, program: Option<&str>) -> Leave {
    let called = shown(&wants.called);

    let (title, about, grants) = match &wants.deed {
        Deed::Renames(to) => (
            program.map_or_else(
                || words::program_would_rename().to_owned(),
                words::named_would_rename,
            ),
            words::would_be_called(called, shown(to)),
            common::rename(),
        ),

        Deed::Removes => (
            program.map_or_else(
                || words::program_would_remove().to_owned(),
                words::named_would_remove,
            ),
            if wants.is_empty {
                words::is_empty(called)
            } else {
                words::goes_with_all_in_it(called)
            },
            words::remove(),
        ),

        Deed::BecomesTheUsual => (
            program.map_or_else(
                || words::program_would_make_it_the_usual().to_owned(),
                words::named_would_make_it_the_usual,
            ),
            words::new_passwords_go_into(called),
            words::make_it_the_usual(),
        ),
    };

    Leave {
        title,
        about,
        grants: grants.to_owned(),
        ..Leave::default()
    }
}

fn shown(name: &str) -> String {
    const LONGEST: usize = 60;

    name.chars()
        .filter(|letter| !letter.is_control())
        .take(LONGEST)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::question;
    use crate::{host::Reshaping, safe::Deed};

    fn wants(is_empty: bool, deed: Deed) -> Reshaping {
        Reshaping {
            program: "/usr/bin/gh".to_owned(),
            called: "Wo\nrk".to_owned(),
            is_empty,
            deed,
        }
    }

    #[test]
    fn a_question_about_a_keyring_says_what_would_become_of_it() {
        let renames = question(&wants(true, Deed::Renames("a".repeat(500))), Some("GitHub"));
        let empty = question(&wants(true, Deed::Removes), None);
        let full = question(&wants(false, Deed::Removes), None);

        assert_eq!(renames.title, "GitHub wants to rename a keyring");
        assert_eq!(
            renames.about,
            format!("“Work” will be renamed to “{}”.", "a".repeat(60))
        );
        assert_eq!(renames.grants, "Rename");
        assert_eq!(empty.title, "An app wants to delete a keyring");
        assert_eq!(empty.about, "“Work” is empty.");
        assert_eq!(empty.grants, "Delete");
        assert!(full.about.contains("everything in it"));
        assert!(full.also.is_empty());
    }

    #[test]
    fn a_question_about_the_usual_keyring_says_where_passwords_would_go() {
        let usual = question(&wants(false, Deed::BecomesTheUsual), Some("GitHub"));

        assert_eq!(usual.title, "GitHub wants to change the default keyring");
        assert_eq!(usual.about, "New passwords will be saved in “Work”.");
        assert_eq!(usual.grants, "Make default");
    }
}
