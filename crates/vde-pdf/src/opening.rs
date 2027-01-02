use std::{
    ffi::OsString,
    path::{self, PathBuf},
};

use vde_core::{address_of, path_of};
use vde_programs::{Mimes, Openers, own_folder};
use vde_toolkit::said_to_a_new_program;
use vde_work::{Choosing, Rule, Sort, Wanted};

use crate::{
    error::{Error, Result},
    words,
};

pub const PDF: &str = "application/pdf";

pub fn said_by(arguments: impl IntoIterator<Item = OsString>) -> String {
    arguments
        .into_iter()
        .map(|said| {
            let path = said
                .to_str()
                .and_then(path_of)
                .unwrap_or_else(|| PathBuf::from(&said));

            address_of(&path::absolute(&path).unwrap_or(path))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn heard(said: &str) -> Vec<PathBuf> {
    said.lines().filter_map(path_of).collect()
}

pub fn chosen(folder: Option<PathBuf>, asker: Option<String>) -> Result<Vec<PathBuf>> {
    let choosing = Choosing {
        title: words::open_a_document().to_owned(),
        wanted: Wanted::Files { several: true },
        folder: folder
            .or_else(|| own_folder("XDG_DOCUMENTS_DIR", "Documents"))
            .filter(|folder| folder.is_dir()),
        parent: asker,
        sorts: vec![Sort {
            name: words::pdf_documents().to_owned(),
            rules: vec![Rule::OfAKind(PDF.to_owned())],
        }],
        ..Choosing::default()
    };
    let chosen = choosing
        .put(&vde_work::Asked::default())
        .map_err(|source| Error::NotChosen { source })?;

    Ok(chosen.map(|chosen| chosen.paths).unwrap_or_default())
}

pub fn visit(address: &str) -> Result<()> {
    const OPENED: [&str; 3] = ["http", "https", "mailto"];

    let scheme = address
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase())
        .filter(|scheme| OPENED.contains(&scheme.as_str()))
        .ok_or_else(|| Error::LinkOfAnOddKind {
            address: address.to_owned(),
        })?;
    let openers = Openers::load();

    let program = openers
        .of(&format!("x-scheme-handler/{scheme}"), &Mimes::load())
        .first()
        .copied()
        .ok_or(Error::NothingOpensLinks { scheme })?;

    vde_programs::visit(program, address, &said_to_a_new_program())
        .map_err(|source| Error::LinkNotOpened { source })
}

pub fn show_in_files(path: &std::path::Path) {
    let said = said_to_a_new_program();

    if let Some(mut files) = vde_programs::own("vde-files") {
        files.command = files.command.replace("%f", "--show %f");

        let _ = vde_programs::open(&files, &[path.to_path_buf()], &said);
    } else if let Some(folder) = path.parent()
        && let Some(entry) = Openers::load()
            .of(vde_programs::FOLDER, &Mimes::load())
            .first()
    {
        let _ = vde_programs::open(entry, &[folder.to_path_buf()], &said);
    }
}

#[cfg(test)]
mod tests {
    use super::{heard, said_by, visit};
    use crate::error::Error;

    #[test]
    fn files_are_told_to_the_reader_that_runs_whatever_their_names() {
        let said = said_by(["/lake/a b#1.pdf", "file:///lake/c%20d.pdf"].map(Into::into));

        assert_eq!(
            heard(&said),
            ["/lake/a b#1.pdf", "/lake/c d.pdf"].map(std::path::PathBuf::from)
        );
        assert!(heard("").is_empty());
    }

    #[test]
    fn a_link_that_would_run_or_open_something_here_is_refused() {
        for address in ["file:///etc/passwd", "javascript:alert(1)", "nothing"] {
            assert!(matches!(visit(address), Err(Error::LinkOfAnOddKind { .. })));
        }
    }
}
