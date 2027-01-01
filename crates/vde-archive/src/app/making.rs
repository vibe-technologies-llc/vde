use std::path::{Path, PathBuf};

use vde_core::Secret;
use vde_packing::{Format, Level};
use vde_toolkit::Desk;

use super::{ArchiveApp, Message, NewArchiveState, Stage};
use crate::{
    words,
    worker::{self, SourceProbe},
};

impl ArchiveApp {
    pub(super) fn begin_new_archive(&mut self, sources: Vec<PathBuf>, desk: &Desk<Message>) {
        if sources.is_empty() {
            return;
        }

        let save_in = sources
            .first()
            .and_then(|path| path.parent())
            .map_or_else(|| self.default_folder.clone(), Path::to_path_buf);
        let default_name = match sources.as_slice() {
            [only] => {
                let name = only.file_name().unwrap_or_default();

                Path::new(name)
                    .file_stem()
                    .unwrap_or(name)
                    .to_string_lossy()
                    .into_owned()
            }

            _ => save_in
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| words::app_name().to_owned()),
        };

        self.new_archive = Some(NewArchiveState {
            sources: sources.clone(),
            name: default_name,
            format: Format::Zip,
            level: Level::Normal,
            save_in,
            password: Secret::default(),
            show_password: false,
            probe: SourceProbe::default(),
        });
        self.set_stage(Stage::NewArchive);
        worker::probe_sources(sources, desk.post());
    }
}
