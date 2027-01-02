use std::{ffi::OsString, fs, os::unix::fs::symlink, path::PathBuf, process};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    App, Desk,
    widgets::{Entry, Shape, Side, TabId},
};

use super::*;
use crate::{again::Refusal, app::There, paned, view, words};

const WAITS: &str = "stty -echo; echo up; read word";

struct Folder(PathBuf);

impl Folder {
    fn with(name: &str, programs: &[(&str, &str)]) -> Self {
        let folder = std::env::temp_dir().join(format!("vde-terminal-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        for (program, stands_for) in programs {
            symlink(stands_for, folder.join(program)).unwrap();
        }

        Self(folder)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn started_as(command: &[&str]) -> Window {
    let start = Start {
        folder: Some("/".into()),
        command: command.iter().map(Into::into).collect(),
        ..Start::default()
    };

    Offscreen::of(
        Terminals::starting(start),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    )
}

fn title(window: &Window) -> String {
    window.app().tabs.focused().title().to_owned()
}

fn wait_for_title(window: &mut Window, wanted: &str) {
    wait_for(window, |window| title(window) == wanted);
}

fn arguments(window: &Window) -> Vec<String> {
    window
        .app()
        .focused()
        .and_then(Pane::shell)
        .and_then(|shell| shell.leading_elsewhere())
        .and_then(|process| process.arguments())
        .unwrap_or_default()
        .into_iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

fn is_drawn(window: &Window, wanted: &str) -> bool {
    window
        .shapes()
        .iter()
        .any(|shape| matches!(shape, Shape::Text { text, .. } if text == wanted))
}

fn offered(window: &Window) -> Vec<String> {
    let app = window.app();
    let pane = app.focused().unwrap();

    let in_the_pane = paned::menu_of(app, pane)();
    let more = app.title_buttons().remove(0).menu.unwrap()();
    let commands = app
        .commands()
        .into_iter()
        .filter(|command| matches!(command.means, Message::There(_)))
        .map(|command| command.name);

    in_the_pane
        .into_iter()
        .chain(more)
        .flatten()
        .filter(|entry| matches!(entry.means, Message::There(_)))
        .map(|entry| entry.text)
        .chain(commands)
        .collect()
}

#[test]
fn a_tab_says_which_computer_it_is_on_until_ssh_ends() {
    let folder = Folder::with("told", &[("ssh", "/bin/sh")]);
    let ssh = folder.file("ssh");
    let script = format!(
        "set -m; {ssh} -c \"stty -echo; printf '\\033]2;vim notes\\007up'; read word\" me@box; \
         printf '\\033]2;here\\007'; read word"
    );
    let mut window = started_as(&["/bin/sh", "-c", &script]);

    wait_for_title(&mut window, "box · vim notes");

    assert_eq!(window.app().title(), "box · vim notes");
    assert_eq!(window.app().tabs.focused().name().what, "box · vim notes");

    window.hears_what_is_posted();

    assert!(
        is_drawn(&window, "box · vim notes"),
        "{:?}",
        window.shapes()
    );

    says(&mut window, GridSaid::Written("\r".to_owned()));
    wait_for_title(&mut window, "here");

    assert_eq!(offered(&window), Vec::<String>::new());
}

#[test]
fn a_title_that_says_no_more_than_the_program_gives_way_to_the_computer() {
    let folder = Folder::with("alone", &[("ssh", "/bin/sh")]);
    let mut window = started_as(&[&folder.file("ssh"), "-c", WAITS, "box"]);

    wait_for_title(&mut window, "box");

    assert_eq!(window.app().tabs.focused().name().what, "box");
}

#[test]
fn a_new_tab_a_split_and_a_new_window_start_ssh_to_the_same_computer() {
    let folder = Folder::with("again", &[("ssh", "/bin/bash")]);
    let ssh = folder.file("ssh");
    let mut window = started_as(&[&ssh, "-vt", "-c", WAITS, "me@box", "-C"]);

    window.app_mut().path = OsString::from(folder.0.clone());
    wait_for_title(&mut window, "box");

    let wanted = [&ssh, "-c", WAITS, "-C", "--", "me@box"];

    assert_eq!(
        window.app().start_there().unwrap().command,
        wanted.map(OsString::from)
    );
    assert_eq!(
        offered(&window),
        [
            "New tab on box",
            "New window on box",
            "Split right on box",
            "Split down on box",
        ]
        .repeat(3)
    );

    let first = window.app().tabs.focused().id;

    window.says(Message::There(There::Tab));

    assert_ne!(window.app().tabs.focused().id, first);
    assert_eq!(window.app().tabs.open().len(), 2);

    wait_for(&mut window, |window| arguments(window) == wanted);
    wait_for_title(&mut window, "box");

    assert!(
        window
            .app()
            .focused()
            .unwrap()
            .shell()
            .unwrap()
            .is_a_command
    );

    let pane = window.app().tabs.focused().focused();

    window.says(Message::There(There::Split(Side::Right)));

    assert_ne!(window.app().tabs.focused().focused(), pane);
    assert_eq!(window.app().tabs.focused().panes().len(), 2);

    wait_for(&mut window, |window| arguments(window) == wanted);
}

#[test]
fn a_command_that_cannot_be_made_again_opens_here() {
    let folder = Folder::with("refused", &[("ssh", "/bin/sh")]);
    let other = Folder::with("another", &[("ssh", "/bin/true")]);
    let nothing = Folder::with("nothing", &[]);
    let ssh = folder.file("ssh");
    let mut window = started_as(&[&ssh, "-c", WAITS, "box"]);

    wait_for_title(&mut window, "box");

    window.app_mut().path = OsString::from(nothing.0.clone());

    assert_eq!(window.app().start_there(), Err(Refusal::SshMissing));

    window.app_mut().path = OsString::from(other.0.clone());

    assert_eq!(window.app().start_there(), Err(Refusal::AnotherSsh));

    let mut desk = Desk::default();

    window.app_mut().goes_there(There::Tab, &mut desk);

    let opened = window.app().focused().unwrap();

    assert_eq!(window.app().tabs.open().len(), 2);
    assert!(
        opened
            .awaits()
            .is_some_and(|start| start.command.is_empty())
            || opened.shell().is_some_and(|shell| !shell.is_a_command)
    );

    let mut unknown = started_as(&[&ssh, "-s", "-c", WAITS, "box"]);

    unknown.app_mut().path = OsString::from(folder.0.clone());
    wait_for_title(&mut unknown, "box");

    assert_eq!(
        unknown.app().start_there(),
        Err(Refusal::OptionUnknown {
            option: "-s".to_owned()
        })
    );
}

#[test]
fn a_container_is_named_and_not_gone_to_again() {
    let folder = Folder::with("contained", &[("docker", "/bin/sh")]);
    let mut window = started_as(&[&folder.file("docker"), "-c", WAITS, "exec", "web"]);

    wait_for_title(&mut window, "web");

    assert_eq!(offered(&window), Vec::<String>::new());
    assert_eq!(view::entries_there("web").len(), 4);
}

#[test]
fn a_tab_moved_to_another_window_still_says_where_it_is() {
    let folder = Folder::with("moved", &[("ssh", "/bin/sh")]);
    let mut first = started_as(&[&folder.file("ssh"), "-c", WAITS, "box"]);
    let mut second = window("echo other; read word");

    wait_for_title(&mut first, "box");
    wait_for_text(&mut second, 0, "other");

    let tab = first.app().tabs.focused().id;
    let mut desk = Desk::default();

    let parcel = first.app_mut().tab_leaves(tab, &mut desk).unwrap();

    second.app_mut().tab_arrives(parcel, 1, &mut desk);
    drop(first);

    assert_eq!(title(&second), "box");
    assert_eq!(
        second
            .app()
            .reached_by_ssh(second.app().tabs.focused().focused())
            .as_deref(),
        Some("box")
    );
}

fn ends_as_told(folder: &Folder) -> String {
    let (how, runs) = (folder.file("how"), folder.file("runs"));

    format!(
        "if [ -f {how} ]; then echo ran >> {runs}; echo 'Permission denied' >&2; . {how}; \
         else stty -echo; echo up; read word; fi"
    )
}

fn connected(folder: &Folder) -> Window {
    let mut window = started_as(&[&folder.file("ssh"), "-c", &ends_as_told(folder), "box"]);

    window.app_mut().path = OsString::from(folder.0.clone());
    wait_for_title(&mut window, "box");
    window
}

fn runs(folder: &Folder) -> usize {
    fs::read_to_string(folder.file("runs")).map_or(0, |runs| runs.lines().count())
}

fn is_lost(window: &Window) -> bool {
    window.app().focused().and_then(Pane::lost) == Some("box")
}

fn says_the_error(window: &Window) -> bool {
    written(window).iter().any(|row| row == "Permission denied")
}

fn wait_until_lost(window: &mut Window) {
    wait_for(window, |window| is_lost(window) && says_the_error(window));
}

fn strikes(window: &mut Window, key: Key, held: Modifiers) {
    says(window, GridSaid::Key(KeyEvent::pressed(key, held)));
}

#[test]
fn a_connection_that_fails_stays_to_be_read_until_enter_or_it_is_closed() {
    for (name, how) in [("failed", "exit 255"), ("signalled", "kill -9 $$")] {
        let folder = Folder::with(name, &[("ssh", "/bin/sh")]);
        let mut window = connected(&folder);

        fs::write(folder.file("how"), how).unwrap();
        window.says(Message::There(There::Tab));
        wait_until_lost(&mut window);
        window.hears_what_is_posted();

        assert_eq!(window.app().tabs.open().len(), 2, "{how}");
        assert_eq!(title(&window), "box");
        assert!(
            is_drawn(&window, &words::connection_ended("box")),
            "{:?}",
            window.shapes()
        );
        assert_eq!(offered(&window), Vec::<String>::new());

        window.says(Message::SelectAll);

        let selected = window.app().focused().unwrap().selected().unwrap();

        assert!(selected.contains("Permission denied"), "{selected:?}");

        says(&mut window, GridSaid::Written("x\r".to_owned()));
        says(&mut window, GridSaid::Pasted("x\n".to_owned()));
        strikes(&mut window, Key::Letter('x'), Modifiers::NONE);
        strikes(&mut window, Key::Enter, Modifiers::SHIFT);

        assert!(is_lost(&window) && says_the_error(&window));
        assert_eq!(runs(&folder), 1);

        strikes(&mut window, Key::Enter, Modifiers::NONE);

        wait_for(&mut window, |window| runs(&folder) == 2 && is_lost(window));
        wait_until_lost(&mut window);

        assert_eq!(window.app().tabs.open().len(), 2);

        window.says(Message::CloseTheTab);

        assert_eq!(window.app().tabs.open().len(), 1);

        window.says(Message::There(There::Tab));
        wait_until_lost(&mut window);
        strikes(&mut window, Key::Letter('d'), Modifiers::CONTROL);

        assert_eq!(window.app().tabs.open().len(), 1);
    }
}

#[test]
fn a_far_shell_that_ends_by_itself_closes_its_tab() {
    for (name, how) in [("exited", "exit 0"), ("exited-badly", "exit 1")] {
        let folder = Folder::with(name, &[("ssh", "/bin/sh")]);
        let mut window = connected(&folder);

        fs::write(folder.file("how"), how).unwrap();
        window.says(Message::There(There::Tab));

        assert_eq!(window.app().tabs.open().len(), 2);

        wait_for(&mut window, |window| window.app().tabs.open().len() == 1);

        assert_eq!(runs(&folder), 1, "{how}");
    }
}

#[test]
fn a_command_that_was_asked_for_closes_its_tab_however_it_ends() {
    let folder = Folder::with("asked", &[("ssh", "/bin/sh")]);
    let mut window = window("read word");

    window.app_mut().opens_a_tab(Start {
        command: [&folder.file("ssh"), "-c", "exit 255", "box"]
            .map(Into::into)
            .to_vec(),
        ..Start::default()
    });
    window.says(Message::UsualZoom);

    assert_eq!(window.app().tabs.open().len(), 2);

    wait_for(&mut window, |window| window.app().tabs.open().len() == 1);
}

#[test]
fn a_split_and_a_new_window_stay_too_and_so_does_a_pane_moved_elsewhere() {
    let folder = Folder::with("kept-standing", &[("ssh", "/bin/sh")]);
    let mut first = connected(&folder);

    fs::write(folder.file("how"), "exit 255").unwrap();

    let said = first.app().start_there().unwrap().said();

    first.says(Message::There(There::Split(Side::Right)));
    wait_until_lost(&mut first);

    assert_eq!(first.app().tabs.focused().panes().len(), 2);

    first.says(Message::CloseTheTab);

    assert_eq!(first.app().tabs.focused().panes().len(), 1);

    let mut opened = Offscreen::of(
        Terminals::starting(Start::heard(&said)),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    wait_until_lost(&mut opened);

    let mut second = window("echo other; read word");

    wait_for_text(&mut second, 0, "other");

    let tab = opened.app().tabs.focused().id;
    let mut desk = Desk::default();

    let parcel = opened.app_mut().tab_leaves(tab, &mut desk).unwrap();

    second.app_mut().tab_arrives(parcel, 1, &mut desk);
    drop(opened);
    second.says(Message::UsualZoom);
    second.hears_what_is_posted();

    assert_eq!(second.app().tabs.open().len(), 2);
    assert!(is_lost(&second) && says_the_error(&second));
    assert_eq!(title(&second), "box");
    assert!(is_drawn(&second, &words::connection_ended("box")));

    let before = runs(&folder);

    strikes(&mut second, Key::Enter, Modifiers::NONE);
    wait_for(&mut second, |window| {
        runs(&folder) == before + 1 && is_lost(window)
    });
}

#[test]
fn a_path_that_is_relative_is_said_from_the_folder_ssh_was_started_in() {
    let folder = Folder::with("relative", &[("ssh", "/usr/bin/python3")]);
    let sub = folder.0.join("sub");
    let key = "print('up', flush=True); input()\n";

    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("key"), key).unwrap();
    fs::write(folder.0.join("key"), key).unwrap();

    let ssh = folder.file("ssh");
    let started_in = |key: &str| {
        let start = Start {
            folder: Some(sub.clone()),
            command: [&ssh, "-i", key, "box"].map(Into::into).to_vec(),
            ..Start::default()
        };
        let mut window = Offscreen::of(
            Terminals::starting(start),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        window.app_mut().path = OsString::from(folder.0.clone());
        wait_for_title(&mut window, "box");
        wait_for_text(&mut window, 0, "up");
        window
    };
    let mut relative = started_in("key");
    let absolute = started_in(&folder.file("key"));
    let start = relative.app().start_there().unwrap();

    assert_eq!(start.folder.as_deref(), Some(sub.as_path()));
    assert_eq!(
        start.command,
        [&ssh, "-i", "key", "--", "box"].map(OsString::from)
    );

    for there in [There::Tab, There::Split(Side::Right)] {
        relative.says(Message::There(there));
        wait_for_title(&mut relative, "box");
        wait_for_text(&mut relative, 0, "up");

        assert_eq!(
            relative.app().start_there().unwrap().folder.as_deref(),
            Some(sub.as_path())
        );
    }

    fs::remove_dir_all(&sub).unwrap();

    assert_eq!(relative.app().start_there(), Err(Refusal::FolderGone));
    assert_eq!(absolute.app().start_there().unwrap().folder, None);
}

fn reaching(ssh: &str, destination: &str) -> Start {
    Start {
        folder: Some("/".into()),
        command: [ssh, "-c", WAITS, destination].map(Into::into).to_vec(),
        ..Start::default()
    }
}

fn opens(window: &mut Window, ssh: &str, destination: &str, name: &str) -> TabId {
    window.app_mut().opens_a_tab(reaching(ssh, destination));
    window.says(Message::UsualZoom);
    wait_for_title(window, name);
    window.app().tabs.focused().id
}

fn on_box_and_den(folder: &Folder) -> (Window, TabId, TabId) {
    let ssh = folder.file("ssh");
    let mut window = started_as(&[&ssh, "-c", WAITS, "box"]);

    window.app_mut().path = OsString::from(folder.0.clone());
    wait_for_title(&mut window, "box");

    let behind = window.app().tabs.focused().id;
    let front = opens(&mut window, &ssh, "den", "den");

    (window, behind, front)
}

fn texts(menu: &[Vec<Entry<Message>>]) -> Vec<Vec<&str>> {
    menu.iter()
        .map(|group| group.iter().map(|entry| entry.text.as_str()).collect())
        .collect()
}

fn meant(menu: &[Vec<Entry<Message>>], text: &str) -> Message {
    menu.iter()
        .flatten()
        .find(|entry| entry.text == text)
        .unwrap_or_else(|| panic!("no {text:?} in {:?}", texts(menu)))
        .means
        .clone()
}

fn is_here(window: &Window) -> bool {
    let pane = window.app().focused().unwrap();

    pane.awaits().is_some_and(|start| start.command.is_empty())
        || pane.shell().is_some_and(|shell| !shell.is_a_command)
}

#[test]
fn the_menu_of_a_tab_goes_to_the_computer_of_that_tab_and_not_of_the_one_in_front() {
    let folder = Folder::with("of-a-tab", &[("ssh", "/bin/sh")]);
    let (mut window, behind, front) = on_box_and_den(&folder);

    let menu = window.app().menu_of_tab(behind);

    assert_eq!(texts(&menu), [["New tab on box", "New window on box"]]);
    assert_eq!(
        texts(&window.app().menu_of_tab(front)),
        [["New tab on den", "New window on den"]]
    );
    assert!(matches!(
        meant(&menu, "New window on box"),
        Message::ThereOf(computer, There::Window) if computer.name == "box"
    ));

    window.says(meant(&menu, "New tab on box"));

    let wanted = [&folder.file("ssh"), "-c", WAITS, "--", "box"];

    assert_eq!(window.app().tabs.open().len(), 3);

    wait_for(&mut window, |window| arguments(window) == wanted);
    wait_for_title(&mut window, "box");
}

#[test]
fn a_tab_that_is_on_this_computer_has_nothing_added_to_its_menu() {
    let window = window("read word");
    let tab = window.app().tabs.focused().id;

    assert!(window.app().menu_of_tab(tab).is_empty());
    assert_eq!(
        texts(&window.app().menu_of_new_tab()),
        [vec!["New tab"], vec![]]
    );
}

#[test]
fn the_menu_of_a_new_tab_names_each_computer_of_the_window_once_and_not_too_many() {
    let folder = Folder::with("every-one", &[("ssh", "/bin/sh")]);
    let ssh = folder.file("ssh");
    let (mut window, _, _) = on_box_and_den(&folder);

    opens(&mut window, &ssh, "root@box", "box");

    let mut desk = Desk::default();

    window
        .app_mut()
        .splits_with(Side::Right, Some(reaching(&ssh, "attic")), &mut desk);
    window.says(Message::UsualZoom);
    wait_for_title(&mut window, "attic");

    let menu = window.app().menu_of_new_tab();

    assert_eq!(
        texts(&menu),
        [
            vec!["New tab"],
            vec!["New tab on box", "New tab on den", "New tab on attic"]
        ]
    );
    assert!(matches!(meant(&menu, "New tab"), Message::NewTab));
    assert_eq!(menu[0][0].chords, ["Ctrl+Shift+T"]);

    for name in ["four", "five", "six"] {
        opens(&mut window, &ssh, name, name);
    }

    assert_eq!(window.app().menu_of_new_tab()[1].len(), 5);

    let menu = window.app().menu_of_new_tab();

    window.says(meant(&menu, "New tab on den"));

    let wanted = [&ssh, "-c", WAITS, "--", "den"];

    wait_for(&mut window, |window| arguments(window) == wanted);
}

#[test]
fn a_name_of_a_stranger_is_cleaned_in_the_menus_of_tabs_as_in_that_of_the_pane() {
    let folder = Folder::with("stranger", &[("ssh", "/bin/sh")]);
    let mut window = started_as(&[&folder.file("ssh"), "-c", WAITS, "me@b\u{202e}o\u{7}x"]);

    wait_for_title(&mut window, "box");

    let tab = window.app().tabs.focused().id;

    assert_eq!(
        texts(&window.app().menu_of_tab(tab)),
        [["New tab on box", "New window on box"]]
    );
    assert_eq!(
        texts(&window.app().menu_of_new_tab()),
        [["New tab"], ["New tab on box"]]
    );
}

#[test]
fn an_entry_chosen_for_a_tab_that_was_closed_connects_to_nothing() {
    let folder = Folder::with("closed-meanwhile", &[("ssh", "/bin/sh")]);
    let (mut window, behind, _) = on_box_and_den(&folder);

    let of_the_tab = meant(&window.app().menu_of_tab(behind), "New tab on box");
    let of_the_new_tab = meant(&window.app().menu_of_new_tab(), "New tab on box");
    let mut desk = Desk::default();

    window.app_mut().closes(behind, &mut desk);
    window.says(Message::CloseForSure(behind));

    assert_eq!(window.app().tabs.open().len(), 1);

    for (open, chosen) in [(2, of_the_tab), (3, of_the_new_tab)] {
        window.says(chosen);

        assert_eq!(window.app().tabs.open().len(), open);
        assert!(is_here(&window));
    }
}

#[test]
fn an_entry_chosen_for_a_tab_that_came_back_here_or_went_elsewhere_keeps_to_the_computer_it_named()
{
    let folder = Folder::with("gone-on", &[("ssh", "/bin/sh")]);
    let ssh = folder.file("ssh");
    let script =
        format!("set -m; {ssh} -c '{WAITS}' box; {ssh} -c '{WAITS}' den; echo back; read word");
    let mut window = started_as(&["/bin/sh", "-c", &script]);

    window.app_mut().path = OsString::from(folder.0.clone());
    wait_for_title(&mut window, "box");

    let tab = window.app().tabs.focused().id;
    let first = window.app().tabs.focused().focused();
    let chosen = meant(&window.app().menu_of_tab(tab), "New tab on box");

    says(&mut window, GridSaid::Written("\r".to_owned()));
    wait_for_title(&mut window, "den");

    window.says(chosen.clone());

    assert_eq!(window.app().tabs.open().len(), 2);
    assert!(is_here(&window));

    window.says(Message::Grid(first, GridSaid::Written("\r".to_owned())));
    wait_for(&mut window, |window| {
        window.app().reached_by_ssh(first).is_none()
    });
    window.says(chosen);

    assert_eq!(window.app().tabs.open().len(), 3);
    assert!(is_here(&window));
}
