mod beginning;
mod chromium;
mod command;
mod double_click;
mod drawn_icons;
mod entry;
mod error;
mod fitted;
mod folders;
mod icons;
mod mimes;
mod monitors;
mod openers;
pub mod own_icons;
mod own_theme;
mod permitted;
mod programs;
mod recent_files;
mod screen_reader;
mod sounds;
mod terminals;
mod used;
mod were_open;
mod words;

pub use vde_kin::{
    APP_IMAGE, FLATPAK, SCRIPT, is_the_portal, names_of, of_a_command, of_a_process,
};

pub use crate::{
    beginning::{Beginner, Beginners, Sandboxed, is_an_app_id},
    command::{
        begin, can_run, found, offer_the_download, open, open_a_terminal, open_the_drive, run,
        start, visit,
    },
    double_click::{DoubleClickRuns, holds_text, is_a_program, run_a_file},
    drawn_icons::{DrawnIcons, FINER, Kinds, WantedIcon},
    entry::{Action, Entry, Group, Kind, said_in},
    error::{Error, Result},
    folders::{of_data, own_folder, own_folder_said_in, own_folders},
    icons::{Dress, Icons, Shelf, icon_of, icon_themes, pointer_themes},
    mimes::{FOLDER, Mimes},
    monitors::{task_manager, task_managers},
    openers::Openers,
    permitted::LastUsed,
    programs::{
        FONTS_OPENED, PICTURES_SHOWN, all, behind, is_the_window_of, kept_as, kept_by, of_a_file,
        of_a_window, of_an_id, own,
    },
    recent_files::RecentFiles,
    screen_reader::{begin_the_screen_reader, can_speak, end_the_screen_reader, screen_reader},
    sounds::{SoundTheme, sound_themes},
    terminals::{choose_the_terminal, terminals},
    used::{Used, written_whole},
    were_open::WereOpen,
};
