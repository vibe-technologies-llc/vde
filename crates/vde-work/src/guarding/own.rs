use std::collections::BTreeMap;

use crate::guarding::{
    hardening::{Hardening, Key},
    plan::lines_of,
};

const HEAD: &str =
    "# Written by VDE, Settings, System security. What is changed here by hand is lost.\n";
const BEFORE: &str = "# before ";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub values: BTreeMap<Hardening, i64>,
    pub before: BTreeMap<String, i64>,
}

impl Own {
    pub fn read(text: &str) -> Option<Self> {
        let rest = text.strip_prefix(HEAD)?;
        let lines = lines_of(rest);

        let values = Hardening::ALL
            .into_iter()
            .filter_map(|hardening| {
                let value = hardening.patterns().find_map(|pattern| {
                    let line = lines.iter().rfind(|line| line.path == pattern)?;

                    line.value.as_ref()?.parse().ok()
                })?;

                Some((hardening, value))
            })
            .collect();
        let before = rest
            .lines()
            .filter_map(|line| {
                let (path, value) = line.strip_prefix(BEFORE)?.split_once(" = ")?;

                Some((path.to_owned(), value.parse().ok()?))
            })
            .collect();

        Some(Self { values, before })
    }

    pub fn written(&self, is_here: impl Fn(&Key) -> bool) -> String {
        let before = self
            .before
            .iter()
            .map(|(path, value)| format!("{BEFORE}{path} = {value}\n"));
        let values = self.values.iter().flat_map(|(hardening, value)| {
            hardening
                .keys()
                .iter()
                .filter(|key| is_here(key))
                .flat_map(|key| key.patterns())
                .map(move |pattern| format!("{} = {value}\n", pattern.replace('/', ".")))
        });

        std::iter::once(HEAD.to_owned())
            .chain(before)
            .chain(values)
            .collect()
    }
}
