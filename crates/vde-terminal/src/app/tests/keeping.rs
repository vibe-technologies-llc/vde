use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use vde_toolkit::widgets::Side;

use super::*;
use crate::{
    app::{AGAIN, Paning},
    early::ThoseEarly,
    keeper::{Keeper, Places},
    kept,
};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);

        let path = std::env::temp_dir().join(format!(
            "vde-terminal-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(path.join("there")).unwrap();
        Self(path)
    }

    fn places(&self) -> Places {
        Places {
            windows: self.0.join("state/windows"),
            written: Some(self.0.join("run")),
        }
    }

    fn keeper(&self) -> Arc<Keeper> {
        Arc::new(Keeper::over(self.places(), true))
    }

    fn texts(&self) -> Vec<PathBuf> {
        fs::read_dir(self.0.join("run")).map_or_else(
            |_| Vec::new(),
            |files| files.map(|file| file.unwrap().path()).collect(),
        )
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

fn asked(keeper: &Arc<Keeper>, folder: &Path) -> Window {
    let start = Start {
        folder: Some(folder.to_path_buf()),
        ..Start::default()
    };

    Offscreen::of(
        Terminals::asked(
            &format!("{AGAIN}{}", start.said()),
            Some(keeper),
            ThoseEarly::default(),
        ),
        &that_restore(),
        Measure::like(1.0, 8.0, 17.0),
    )
}

fn that_restore() -> Settings {
    let mut settings = Settings::default();

    settings.terminal.restores = true;

    settings
}

fn shows(window: &mut Window, text: &str) {
    wait_for(window, |window| {
        written(window).iter().any(|row| row.contains(text))
    });
}

fn writes(window: &mut Window, text: &str) {
    says(window, GridSaid::Written(format!("{text}\r")));
    shows(window, text);
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_window_comes_back_with_its_tabs_panes_folders_and_text() {
    let folder = Folder::new();
    let there = folder.0.join("there");

    {
        let keeper = folder.keeper();
        let mut window = asked(&keeper, &there);

        writes(&mut window, "mauve");
        window.says(Message::Panes(Paning::Split(Side::Below)));
        writes(&mut window, "teal");
        window.says(Message::NewTab);
        writes(&mut window, "ochre");
        window.says(Message::PreviousTab);
        window.says(Message::LeaveForSure);
    }

    let files = folder.texts();

    assert_eq!(files.len(), 3);
    assert!(files.iter().all(|file| mode_of(file) == 0o600));
    assert_eq!(mode_of(&folder.places().windows), 0o600);
    assert_eq!(mode_of(&folder.0.join("run")), 0o700);

    let keeper = folder.keeper();
    let mut window = asked(&keeper, Path::new("/"));

    let tab = window.app().tabs.focused();

    assert_eq!(window.app().tabs.open().len(), 2);
    assert_eq!(tab.panes().len(), 2);
    assert_eq!(tab.focused(), tab.split().panes()[1]);

    shows(&mut window, "teal");

    let shell = window.app().focused().unwrap().shell().unwrap().clone();

    wait_for(&mut window, |_| shell.folder().as_ref() == Some(&there));
    window.says(Message::NextTab);
    shows(&mut window, "ochre");

    assert!(keeper.takes_what_waits().is_empty());
}

#[test]
fn panes_in_front_start_before_there_is_a_window_and_those_behind_wait() {
    let folder = Folder::new();

    {
        let keeper = folder.keeper();
        let mut window = asked(&keeper, &folder.0);

        writes(&mut window, "mauve");
        window.says(Message::Panes(Paning::Split(Side::Below)));
        writes(&mut window, "teal");
        window.says(Message::NewTab);
        writes(&mut window, "ochre");
        window.says(Message::PreviousTab);
        window.says(Message::LeaveForSure);
    }

    let text = |folder: &Folder| fs::read_to_string(folder.places().windows).unwrap();
    let sizes = |text: &str| -> Vec<_> {
        let windows = kept::understood(text).unwrap();

        windows[0].leaves().iter().map(|leaf| leaf.fit).collect()
    };

    let before = sizes(&text(&folder));

    assert_eq!(before.len(), 3);
    assert!(before.iter().all(Option::is_some));

    let keeper = folder.keeper();
    let terminals = Terminals::asked(AGAIN, Some(&keeper), ThoseEarly::default());
    let tabs = terminals.tabs.open();

    let runs = |tab: usize| -> Vec<bool> {
        let panes = tabs[tab].panes().iter();

        panes
            .map(|place| terminals.panes[&place.id].shell().is_some())
            .collect()
    };

    assert_eq!(runs(0), [true, true]);
    assert_eq!(runs(1), [false]);

    let mut window: Window =
        Offscreen::of(terminals, &that_restore(), Measure::like(1.0, 8.0, 17.0));

    shows(&mut window, "teal");
    window.says(Message::LeaveForSure);

    assert_eq!(sizes(&text(&folder)), before);
}

#[test]
fn what_was_kept_survives_a_crash_and_a_window_that_was_asked_for_something() {
    let folder = Folder::new();

    {
        let keeper = folder.keeper();
        let mut window = asked(&keeper, &folder.0);

        writes(&mut window, "plum");
        keeper.saves();
        std::mem::forget(window);
    }

    {
        let keeper = folder.keeper();
        let window: Window = Offscreen::of(
            Terminals::asked(
                &running("read word").said(),
                Some(&keeper),
                ThoseEarly::default(),
            ),
            &that_restore(),
            Measure::like(1.0, 8.0, 17.0),
        );

        assert_eq!(window.app().tabs.open().len(), 1);

        keeper.saves();
    }

    let mut window = asked(&folder.keeper(), &folder.0);

    shows(&mut window, "plum");
}

#[test]
fn a_tab_that_was_closed_is_forgotten_with_its_text() {
    let folder = Folder::new();
    let keeper = folder.keeper();

    let mut window = asked(&keeper, &folder.0);

    writes(&mut window, "one");
    window.says(Message::NewTab);
    writes(&mut window, "two");
    keeper.saves();

    assert_eq!(folder.texts().len(), 2);

    let second = window.app().tabs.focused().id;

    window.says(Message::CloseForSure(second));
    keeper.saves();

    assert_eq!(folder.texts().len(), 1);

    let first = window.app().tabs.focused().id;

    window.says(Message::CloseForSure(first));

    assert!(folder.texts().is_empty());
    assert!(!folder.places().windows.exists());
}

#[test]
fn nothing_stays_once_it_is_not_wanted() {
    let folder = Folder::new();
    let keeper = folder.keeper();

    let mut window = asked(&keeper, &folder.0);

    writes(&mut window, "secret");
    keeper.saves();

    assert!(folder.places().windows.exists());

    window.says(Change::by(|settings| settings.terminal.restores = false).into());

    assert!(!folder.places().windows.exists());
    assert!(folder.texts().is_empty());

    window.says(Message::LeaveForSure);

    assert!(!folder.places().windows.exists());
}

#[test]
fn a_program_that_was_asked_for_is_not_started_again() {
    let folder = Folder::new();
    let keeper = folder.keeper();
    let mut window: Window = Offscreen::of(
        Terminals::asked(
            &running("echo --password=x; read word").said(),
            Some(&keeper),
            ThoseEarly::default(),
        ),
        &that_restore(),
        Measure::like(1.0, 8.0, 17.0),
    );

    shows(&mut window, "--password=x");
    window.says(Message::LeaveForSure);

    assert!(!folder.places().windows.exists());
    assert!(folder.texts().is_empty());
}

#[test]
fn several_windows_wait_in_one_file() {
    let folder = Folder::new();
    let keeper = folder.keeper();

    let windows = [asked(&keeper, &folder.0), asked(&keeper, &folder.0)];

    for mut window in windows {
        window.says(Message::LeaveForSure);
    }

    let text = fs::read_to_string(folder.places().windows).unwrap();

    assert_eq!(kept::understood(&text).unwrap().len(), 2);

    let mut another: Window = Offscreen::of(
        Terminals::asked(
            &format!("kept {text}"),
            Some(&folder.keeper()),
            ThoseEarly::default(),
        ),
        &that_restore(),
        Measure::like(1.0, 8.0, 17.0),
    );

    let shell = another.app().focused().unwrap().shell().unwrap().clone();

    wait_for(&mut another, |_| shell.folder().as_ref() == Some(&folder.0));
}
