use std::{env, fs, process, time::Duration};

use vde_config::{Allowed, Large, OnDesktop, OpensAs, OpensAt, Rule, Ruled};
use vde_core::Rect;
use vde_protocol::client::vde_shell_v1::VdeShellV1;
use vde_wm::Placement;
use wayland_protocols::{
    wp::content_type::v1::client::{
        wp_content_type_manager_v1::WpContentTypeManagerV1, wp_content_type_v1::Type,
    },
    xdg::shell::client::xdg_wm_base::XdgWmBase,
};

use super::{Desk, Pane, Program};
use crate::shell::{Guest, Haste};

const PLAYER: &str = "org.example.Player";

fn rule(ruled: Ruled) -> Rule {
    Rule {
        program: PLAYER.to_owned(),
        ruled,
        ..Rule::default()
    }
}

fn ruled_by(ruled: Ruled) -> Desk {
    let mut desk = Desk::new();

    desk.shell.has_desks(4, false);
    desk.shell.is_ruled_by(&[rule(ruled)]);
    desk
}

impl Program {
    pub fn opened_as(&mut self, desk: &mut Desk, (app_id, title): (&str, &str)) -> Pane {
        let surface = self.surface();
        let shell = self
            .global::<XdgWmBase>()
            .get_xdg_surface(&surface, &self.handle, ());
        let toplevel = shell.get_toplevel(&self.handle, ());

        let pane = Pane {
            surface,
            shell,
            toplevel,
        };

        pane.toplevel.set_app_id(app_id.to_owned());
        pane.toplevel.set_title(title.to_owned());
        pane.surface.commit();
        desk.talk(self);
        self.show(&pane, 400, 300);
        desk.talk(self);
        pane
    }
}

#[test]
fn a_window_opens_as_large_and_where_its_rule_says_and_others_do_not() {
    let mut desk = ruled_by(Ruled {
        opens_at: Some(OpensAt::Place { x: 30, y: 50 }),
        ..Ruled::default()
    });

    let mut program = desk.enter();

    program.opened_as(&mut desk, (PLAYER, ""));

    assert_eq!(desk.areas(), [Rect::new(30, 50, 400, 300)]);

    let mut other = desk.enter();

    other.opened_as(&mut desk, ("org.example.Notes", ""));

    assert_ne!(desk.areas()[1].origin, desk.areas()[0].origin);
}

#[test]
fn a_window_is_told_the_size_of_its_rule_before_its_first_picture() {
    let mut desk = ruled_by(Ruled {
        size: Some(Large {
            width: 640,
            height: 480,
        }),
        ..Ruled::default()
    });

    let mut program = desk.enter();

    program.opened_as(&mut desk, (PLAYER, ""));

    let (width, height, _) = program.heard.configured[0];

    assert_eq!((width, height), (640, 480));
}

#[test]
fn a_window_opens_filling_the_screen_or_in_a_half_as_its_rule_says() {
    for (opens_as, placement) in [
        (OpensAs::FullScreen, Placement::Fullscreen),
        (OpensAs::Maximized, Placement::Maximized),
        (OpensAs::Normal, Placement::Floating),
    ] {
        let mut desk = ruled_by(Ruled {
            opens_as: Some(opens_as),
            ..Ruled::default()
        });

        let mut program = desk.enter();

        program.opened_as(&mut desk, (PLAYER, ""));

        assert_eq!(desk.shell.desktop.focused().unwrap().placement, placement);
    }
}

#[test]
fn a_window_opens_on_the_desktop_of_its_rule_or_on_all_of_them() {
    let desk_of = |desktop: OnDesktop| {
        let mut desk = ruled_by(Ruled {
            desktop: Some(desktop),
            ..Ruled::default()
        });

        let mut program = desk.enter();

        program.opened_as(&mut desk, (PLAYER, ""));

        let window = desk.shell.toplevels.keys().next().copied().unwrap();

        (
            desk.shell.desktop.desk_of(window),
            desk.shell.desktop.is_here(window),
        )
    };

    assert_eq!(desk_of(OnDesktop::One(3)), (Some(2), false));
    assert_eq!(desk_of(OnDesktop::One(99)), (Some(3), false));
    assert_eq!(desk_of(OnDesktop::All), (None, true));
}

#[test]
fn a_window_that_takes_no_keyboard_opens_below_the_one_that_is_used() {
    let mut desk = ruled_by(Ruled {
        takes_the_keyboard: Some(false),
        ..Ruled::default()
    });

    let mut used = desk.enter();

    used.opened(&mut desk, 300, 200);

    let before = desk.shell.desktop.focused().unwrap().id;
    let mut program = desk.enter();

    program.opened_as(&mut desk, (PLAYER, ""));

    assert_eq!(desk.areas().len(), 2);
    assert_eq!(desk.shell.desktop.focused().unwrap().id, before);
}

#[test]
fn a_rule_for_a_title_takes_hold_once_the_window_is_called_so_and_ends_with_it() {
    let mut desk = Desk::new();

    desk.shell.is_ruled_by(&[Rule {
        title: "Picture-in-Picture".to_owned(),
        ..rule(Ruled {
            stays_on_top: Some(true),
            opacity: Some(80),
            ..Ruled::default()
        })
    }]);

    let mut program = desk.enter();

    let pane = program.opened_as(&mut desk, (PLAYER, "News"));
    let stays_on_top = |desk: &Desk| desk.shell.desktop.focused().unwrap().stays_on_top;
    let opacity = |desk: &Desk| desk.shell.placed()[0].opacity;

    assert_eq!((stays_on_top(&desk), opacity(&desk)), (false, 1.0));

    pane.toplevel.set_title("Picture-in-Picture".to_owned());
    desk.talk(&mut program);

    assert_eq!((stays_on_top(&desk), opacity(&desk)), (true, 0.8));

    desk.shell.is_ruled_by(&[]);

    assert_eq!((stays_on_top(&desk), opacity(&desk)), (false, 1.0));
}

#[test]
fn a_window_that_gets_all_keys_does_so_until_the_person_wants_them_back() {
    let mut desk = ruled_by(Ruled {
        gets_all_keys: Some(true),
        ..Ruled::default()
    });

    let mut program = desk.enter();

    program.opened_as(&mut desk, (PLAYER, ""));

    assert!(desk.shell.takes_all_keys());

    desk.shell.hear_the_shortcuts_again();

    assert!(!desk.shell.takes_all_keys());

    let mut other = desk.enter();

    other.opened(&mut desk, 300, 200);

    assert!(!desk.shell.takes_all_keys());
}

#[test]
fn a_window_without_animations_is_there_and_gone_at_once() {
    let mut desk = Desk::moving();

    desk.shell.is_ruled_by(&[rule(Ruled {
        animated: Some(false),
        ..Ruled::default()
    })]);

    let mut program = desk.enter();

    program.opened_as(&mut desk, (PLAYER, ""));
    desk.at(Duration::ZERO);

    assert_eq!(desk.pictures(), desk.areas());

    desk.shell.minimize_the_focused();
    desk.at(Duration::from_millis(1));

    assert_eq!(desk.pictures(), []);
}

#[test]
fn a_window_kept_from_captures_is_so_with_all_that_belongs_to_it() {
    let mut desk = ruled_by(Ruled {
        hidden_from_captures: Some(true),
        ..Ruled::default()
    });

    let mut program = desk.enter();

    let pane = program.opened_as(&mut desk, (PLAYER, ""));

    program.opened_menu(&mut desk, &pane.shell, false);

    let mut other = desk.enter();

    other.opened(&mut desk, 300, 200);

    let hidden: Vec<bool> = desk
        .shell
        .placed()
        .into_iter()
        .map(|placed| desk.shell.is_kept_from_captures(placed.surface))
        .collect();

    assert_eq!(hidden, [true, true, false]);
}

#[test]
fn a_dialog_with_a_rule_of_its_own_is_kept_from_captures_and_its_window_is_not() {
    const ASKER: &str = "org.example.Asker";

    let mut desk = Desk::new();
    let hides_the_asker = Rule {
        program: ASKER.to_owned(),
        ..rule(Ruled {
            hidden_from_captures: Some(true),
            ..Ruled::default()
        })
    };

    desk.shell.is_ruled_by(&[hides_the_asker]);

    let mut program = desk.enter();

    let window = program.opened_as(&mut desk, (PLAYER, ""));
    let dialog = program.opened_as(&mut desk, (ASKER, ""));

    dialog.toplevel.set_parent(Some(&window.toplevel));
    desk.talk(&mut program);

    let hidden: Vec<bool> = desk
        .shell
        .placed()
        .into_iter()
        .map(|placed| desk.shell.is_kept_from_captures(placed.surface))
        .collect();

    assert_eq!(hidden, [false, true]);
}

#[test]
fn a_program_is_a_game_once_the_finder_of_programs_says_so_and_is_asked_about_once() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.opened_as(&mut desk, ("org.example.Kart", ""));

    let mut finder = desk.let_in(Guest::Part);

    let icons = finder.global::<VdeShellV1>().get_icons(&finder.handle, ());

    desk.talk(&mut finder);
    program.opened_as(&mut desk, ("org.example.Kart", ""));
    program.opened_as(&mut desk, ("org.example.Notes", ""));
    desk.talk(&mut finder);

    assert_eq!(
        finder.heard.programs_met,
        ["org.example.Kart", "org.example.Notes"]
    );

    icons.is_a_game("org.example.Kart".to_owned());
    icons.is_a_game("org.example.Never".to_owned());
    desk.talk(&mut finder);
    program.opened_as(&mut desk, ("org.example.Kart", ""));
    program.opened_as(&mut desk, ("org.example.Never", ""));

    let mut games: Vec<(String, bool)> = desk
        .shell
        .toplevels
        .values()
        .map(|toplevel| {
            (
                toplevel.app_id.clone(),
                desk.shell.how_it_fills(toplevel.surface).is_a_game,
            )
        })
        .collect();

    games.sort();

    assert_eq!(
        games,
        [
            ("org.example.Kart", true),
            ("org.example.Kart", true),
            ("org.example.Kart", true),
            ("org.example.Never", false),
            ("org.example.Notes", false),
        ]
        .map(|(app_id, is_a_game)| (app_id.to_owned(), is_a_game))
    );
}

#[test]
fn only_a_game_is_taken_for_one_and_a_rule_has_the_last_word() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let browser = program.opened_as(&mut desk, ("org.mozilla.firefox", ""));
    let filling = |desk: &Desk| {
        let window = desk.shell.desktop.focused().unwrap().id;
        let surface = desk.shell.toplevels[&window].surface;

        desk.shell.how_it_fills(surface)
    };

    assert!(!filling(&desk).is_a_game);

    let content = program
        .global::<WpContentTypeManagerV1>()
        .get_surface_content_type(&browser.surface, &program.handle, ());

    content.set_content_type(Type::Game);
    browser.surface.commit();
    desk.talk(&mut program);

    assert!(filling(&desk).is_a_game);

    content.set_content_type(Type::Video);
    browser.surface.commit();
    desk.talk(&mut program);

    assert!(!filling(&desk).is_a_game);

    program.opened_as(&mut desk, ("steam_app_570", ""));

    assert!(filling(&desk).is_a_game);
    assert_eq!(filling(&desk).haste, Haste::AtTheBeat);

    desk.shell.is_ruled_by(&[Rule {
        program: "steam_app_570".to_owned(),
        ruled: Ruled {
            variable_refresh: Some(Allowed::Never),
            tearing: Some(Allowed::Always),
            ..Ruled::default()
        },
        ..Rule::default()
    }]);

    assert_eq!(filling(&desk).refresh, Some(Allowed::Never));
    assert_eq!(filling(&desk).haste, Haste::AtOnce);
}

#[test]
fn a_window_comes_back_to_where_it_was_closed_after_a_restart_too() {
    let path = env::temp_dir().join(format!("vde-places-{}", process::id()));
    let opens = |path: &std::path::Path| {
        let mut desk = ruled_by(Ruled {
            opens_at: Some(OpensAt::WhereItWas),
            ..Ruled::default()
        });

        desk.shell.keeps_the_places_at(path.to_owned());
        desk
    };

    let mut desk = opens(&path);

    let mut program = desk.enter();

    program.opened_as(&mut desk, (PLAYER, ""));

    let window = desk.shell.desktop.focused().unwrap().id;

    desk.shell
        .desktop
        .lies_at(window, Rect::new(333, 222, 400, 300));
    drop(program);

    let mut other = desk.enter();

    desk.talk(&mut other);
    desk.shell.time_is(Duration::from_secs(1));

    let mut desk = opens(&path);

    let mut program = desk.enter();

    program.opened_as(&mut desk, (PLAYER, ""));

    assert_eq!(desk.areas(), [Rect::new(333, 222, 400, 300)]);

    fs::remove_file(path).unwrap();
}
