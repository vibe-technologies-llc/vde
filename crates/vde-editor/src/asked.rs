use std::{ffi::OsString, path::PathBuf};

use vde_core::{address_of, path_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked(pub Vec<(PathBuf, Option<Place>)>);

impl Place {
    fn read(said: &str) -> Option<Self> {
        let (line, column) = said.split_once([':', ',']).unwrap_or((said, "1"));

        Some(Self {
            line: line.parse().ok()?,
            column: column.parse().ok()?,
        })
    }
}

impl Asked {
    pub fn by(arguments: impl IntoIterator<Item = OsString>) -> Self {
        let mut place = None;
        let mut asked = Vec::new();

        for argument in arguments {
            let led_to = argument
                .to_str()
                .and_then(|said| said.strip_prefix('+'))
                .and_then(Place::read);

            if led_to.is_some() {
                place = led_to;
            } else {
                asked.push((path_said(argument), place.take()));
            }
        }

        Self(asked)
    }

    pub fn said(&self) -> String {
        self.0
            .iter()
            .map(|(path, place)| {
                let address = address_of(path);

                place.map_or_else(
                    || address.clone(),
                    |Place { line, column }| format!("{address}#{line}:{column}"),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn heard(said: &str) -> Self {
        Self(
            said.lines()
                .filter_map(|line| {
                    let (address, place) = line.split_once('#').unwrap_or((line, ""));

                    Some((path_of(address)?, Place::read(place)))
                })
                .collect(),
        )
    }
}

fn path_said(said: OsString) -> PathBuf {
    let path = said
        .to_str()
        .and_then(path_of)
        .unwrap_or_else(|| PathBuf::from(&said));

    std::path::absolute(&path).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::{Asked, Place};

    #[test]
    fn a_line_before_a_file_is_told_along_to_the_editor_that_runs() {
        let asked = Asked::by(["+12:5", "/lake/a #1.rs", "/lake/b.rs", "+7", "/c"].map(Into::into));

        assert_eq!(
            asked.0,
            [
                (
                    "/lake/a #1.rs".into(),
                    Some(Place {
                        line: 12,
                        column: 5
                    })
                ),
                ("/lake/b.rs".into(), None),
                ("/c".into(), Some(Place { line: 7, column: 1 })),
            ]
        );
        assert_eq!(Asked::heard(&asked.said()), asked);
    }

    #[test]
    fn a_file_whose_name_begins_with_a_plus_is_a_file() {
        assert_eq!(
            Asked::by(["/lake/+notes".into(), "+notes".into()]).0.len(),
            2
        );
    }
}
