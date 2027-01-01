use std::{collections::BTreeSet, fs, path::PathBuf};

use vde_words::Language;
use vde_words_build::{Catalogue, FOLDER, SOURCE, Uses, catalogues_in};

fn told() -> Vec<(PathBuf, Vec<(String, Catalogue)>)> {
    fs::read_dir(crate::root().join("crates"))
        .expect("the crates")
        .map(|entry| entry.expect("a crate").path().join(FOLDER))
        .filter(|folder| folder.is_dir())
        .map(|folder| {
            let catalogues = catalogues_in(&folder).unwrap_or_else(|error| panic!("{error}"));

            (folder, catalogues)
        })
        .collect()
}

#[test]
fn every_crate_that_speaks_does_so_in_each_language_that_is_offered() {
    let known: BTreeSet<&str> = Language::ALL.map(Language::code).into();
    let offered: BTreeSet<&str> = Language::OFFERED.map(Language::code).into();

    for (folder, catalogues) in told() {
        let spoken: BTreeSet<&str> = catalogues.iter().map(|(language, _)| &**language).collect();

        assert!(spoken.is_superset(&offered), "{}", folder.display());
        assert!(spoken.is_subset(&known), "{}", folder.display());
    }
}

#[test]
fn no_message_waits_for_its_translation_into_a_language_that_is_offered() {
    let mut missing = Vec::new();

    for (folder, catalogues) in told() {
        let (_, source) = &catalogues[0];
        let offered = catalogues[1..]
            .iter()
            .filter(|(language, _)| Language::coded(language).is_some_and(Language::is_offered));

        for (language, catalogue) in offered {
            let translated: BTreeSet<&str> = catalogue.names().collect();

            missing.extend(
                source
                    .names()
                    .filter(|name| !translated.contains(name))
                    .map(|name| format!("{}/{language}.ftl: {name}", folder.display())),
            );
        }
    }

    assert!(
        missing.is_empty(),
        "not translated:\n{}",
        missing.join("\n")
    );
}

#[test]
fn a_translation_leaves_out_no_more_than_a_count() {
    let mut dropped = Vec::new();

    for (folder, catalogues) in told() {
        let (source_language, source) = &catalogues[0];

        assert_eq!(source_language, SOURCE);

        for (language, catalogue) in &catalogues[1..] {
            for name in catalogue.names() {
                let kept = catalogue.variables_of(name);

                dropped.extend(
                    source
                        .variables_of(name)
                        .into_iter()
                        .filter(|(variable, uses)| {
                            *uses == Uses::Shown && !kept.contains_key(variable)
                        })
                        .map(|(variable, _)| {
                            format!(
                                "{}/{language}.ftl: {name} without ${variable}",
                                folder.display()
                            )
                        }),
                );
            }
        }
    }

    assert!(dropped.is_empty(), "left out:\n{}", dropped.join("\n"));
}
