use std::path::{Path, PathBuf};

use vde_core::Secret;
use vde_packing::{Format, Level};
use vde_toolkit::Desk;

use super::{Archive, ArchiveApp, Message, WorkingState, can_be_a_name};
use crate::{
    words,
    worker::{self, SourceProbe},
};

#[derive(Clone, Debug)]
pub struct NewArchiveState {
    pub sources: Vec<PathBuf>,
    pub name: String,
    pub format: Format,
    pub level: Level,
    pub save_in: PathBuf,
    pub password: Secret,
    pub show_password: bool,
    pub probe: SourceProbe,
}

impl ArchiveApp {
    pub(super) fn begin_new_archive(&mut self, sources: Vec<PathBuf>, desk: &Desk<Message>) {
        if sources.is_empty() {
            return;
        }

        let save_in = sources
            .first()
            .and_then(|path| path.parent())
            .map_or_else(|| self.downloads.clone(), Path::to_path_buf);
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

        self.own.step_back();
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
        worker::probe_sources(sources, desk.post());
    }

    pub(super) fn shape_new_archive(&mut self, said: Message) {
        let Some(state) = &mut self.new_archive else {
            return;
        };

        match said {
            Message::SourcesProbed(probe) => state.probe = probe,
            Message::NewNameTyped(name) => state.name = name,
            Message::NewFormat(format) => state.format = format,
            Message::NewLevel(level) => state.level = level,
            Message::NewFolderChosen(folder) => state.save_in = folder,
            Message::NewPasswordTyped(secret) => state.password = secret,
            Message::NewTogglePassword => state.show_password = !state.show_password,
            _ => {}
        }
    }

    pub(super) fn start_pack_work(&mut self, desk: &mut Desk<Message>) {
        let ready = |state: &mut NewArchiveState| can_be_a_name(state.name.trim());
        let Some(state) = self.new_archive.take_if(ready) else {
            return;
        };

        let file_name = format!("{}{}", state.name.trim(), state.format.ending());
        let password = (state.format.supports_password() && !state.password.is_empty())
            .then_some(state.password);
        let tab = if self.shown().is_empty() && self.shown().working.is_none() {
            self.tabs.focused().id
        } else {
            self.open_a_tab(Archive::default())
        };
        let working = WorkingState::begun(
            words::packing_title(&file_name),
            Some(state.save_in.clone()),
        );

        worker::start_pack(
            working.number,
            state.sources,
            state.save_in,
            file_name,
            state.format,
            state.level,
            password,
            working.stop.clone(),
            working.behind.clone(),
            super::working::stay_of(desk),
            desk.post(),
        );

        if let Some(archive) = self.open.get_mut(&tab) {
            archive.begins_to_work(working);
        }
    }
}
