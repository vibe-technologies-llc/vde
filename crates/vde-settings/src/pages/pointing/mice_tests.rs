use std::{
    env,
    fs::{self, File},
    path::PathBuf,
    time::Duration,
};

use vde_config::{MOST_MOUSE_STEPS, MouseSettings, Page, Settings};
use vde_core::Key;
use vde_picture::write_a_png;
use vde_theme::Appearance;
use vde_toolkit::{
    Offscreen,
    render::Renderer,
    wayland::{Pointed, PointerButton},
    widgets::Measure,
};
use vde_work::{ListedMouse, MouseErrand, MouseTrouble, ProfileControl};

use super::{
    Asked,
    stage::{
        Gate, Stage, Window, World, mx_master, onboard_mouse, razer_deathadder, single_step_mouse,
        steelseries_rival600, superlight, unsupported_dell,
    },
};
use crate::{SettingsApp, pictures::Drawing};

#[test]
fn one_supported_mouse_shows_its_steps_slider_rate_and_feel_pad() {
    let mouse = superlight("hidraw0");
    let stable_id = mouse.stable_id().unwrap();
    let address = mouse.address.clone();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();

    assert!(text.contains("Logitech G Pro X Superlight"), "{text}");
    assert!(text.contains("84 %"), "{text}");
    assert!(text.contains("Lightspeed receiver"), "{text}");
    assert!(
        text.contains("DPI for Logitech G Pro X Superlight"),
        "{text}"
    );
    assert!(text.contains("Report rate"), "{text}");
    assert!(
        text.contains("Speed comparison for Logitech G Pro X Superlight"),
        "{text}"
    );
    assert!(!text.contains("mm"), "{text}");

    window.says(Asked::SelectStep(address.clone(), 1));
    window.rests();

    let kept = window.settings().mice.get(&stable_id).unwrap();

    assert_eq!(kept.dpi, Some(800));
    assert_eq!(kept.active_step, Some(1));

    window.says(Asked::SetReportRate(address, 500));
    window.rests();

    let kept = window.settings().mice.get(&stable_id).unwrap();

    assert_eq!(kept.report_rate, Some(500));
}

#[test]
fn two_mice_are_shown_independently() {
    let first = superlight("hidraw0");
    let second = mx_master("hidraw1");
    let first_id = first.stable_id().unwrap();
    let second_id = second.stable_id().unwrap();
    let second_address = second.address.clone();

    let stage = Stage::with(World::with(vec![
        ListedMouse::Supported(first),
        ListedMouse::Supported(second),
    ]));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();

    assert!(text.contains("Logitech G Pro X Superlight"), "{text}");
    assert!(text.contains("Logitech MX Master 3S"), "{text}");
    assert!(text.contains("Bluetooth"), "{text}");

    window.says(Asked::SlideDpi(second_address, 2350.0));
    window.rests();

    assert!(!window.settings().mice.contains_key(&first_id));
    assert_eq!(window.settings().mice[&second_id].dpi, Some(2400));
}

#[test]
fn no_mice_shows_nothing_above_pointer_settings() {
    let stage = Stage::with(World::with(Vec::new()));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();

    assert!(text.contains("Pointer speed"), "{text}");
    assert!(!text.contains("Touchpad"), "{text}");
    assert!(!text.contains("Active step"), "{text}");
    assert!(!text.contains("Report rate"), "{text}");
    assert!(!text.contains("cannot be asked for DPI"), "{text}");
}

#[test]
fn an_unsupported_mouse_explains_calmly_and_points_to_pointer_speed() {
    let stage = Stage::with(World::with(vec![ListedMouse::Unsupported(
        unsupported_dell(),
    )]));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();

    assert!(text.contains("Dell MS116 Optical Mouse"), "{text}");
    assert!(
        text.contains("This mouse cannot be asked for DPI. Use pointer speed below instead."),
        "{text}"
    );
    assert!(text.contains("Pointer speed"), "{text}");
}

#[test]
fn an_onboard_mouse_offers_vde_control_and_the_way_back() {
    let mouse = onboard_mouse("hidraw0");
    let address = mouse.address.clone();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();

    assert!(
        text.contains("This mouse holds its own profile in onboard memory."),
        "{text}"
    );
    assert!(text.contains("Let VDE set it"), "{text}");

    window.says(Asked::SetProfileControl(
        address.clone(),
        ProfileControl::Host,
    ));
    window.rests();

    let text = window.reads();

    assert!(!text.contains("Let VDE set it"), "{text}");
    assert!(text.contains("Use mouse memory"), "{text}");

    window.says(Asked::SetProfileControl(address, ProfileControl::Onboard));
    window.rests();

    let text = window.reads();

    assert!(text.contains("Let VDE set it"), "{text}");
}

#[test]
fn each_trouble_is_told_where_it_happened_with_the_real_value_and_writes_no_settings() {
    let cases = [
        (
            MouseTrouble::Asleep,
            "This mouse is asleep. Move or click it, then try again.",
            "Try again",
        ),
        (
            MouseTrouble::Busy,
            "This mouse is busy. Try again.",
            "Try again",
        ),
        (
            MouseTrouble::Gone,
            "This mouse was disconnected while applying the change.",
            "",
        ),
        (
            MouseTrouble::NotAllowed,
            "This computer did not allow changing mouse settings.",
            "",
        ),
        (
            MouseTrouble::NotConfirmed {
                asked: 3200,
                read_back: 800,
            },
            "The mouse kept 800 DPI instead of 3,200 DPI.",
            "",
        ),
    ];

    for (trouble, expected_text, expected_action) in cases {
        let mouse = superlight("hidraw0");
        let stable_id = mouse.stable_id().unwrap();
        let address = mouse.address.clone();
        let mut world = World::with(vec![ListedMouse::Supported(mouse)]);

        world.write_error = Some(trouble);

        let stage = Stage::with(world);
        let mut window = Window::open(stage.door());

        window.loaded();
        window.says(Asked::SlideDpi(address, 3200.0));
        window.rests();

        let text = window.reads();

        assert!(
            text.contains(expected_text),
            "trouble {trouble:?}: expected {expected_text:?} in:\n{text}"
        );

        if !expected_action.is_empty() {
            assert!(text.contains(expected_action), "{text}");
        }

        assert!(
            !window.settings().mice.contains_key(&stable_id),
            "settings must not be written on {trouble:?}"
        );
    }
}

#[test]
fn dragging_the_slider_sends_only_the_last_value_once_the_first_answers() {
    let mouse = superlight("hidraw0");
    let address = mouse.address.clone();
    let stable_id = mouse.stable_id().unwrap();
    let (gate, entered, release) = Gate::pair();
    let mut world = World::with(vec![ListedMouse::Supported(mouse)]);

    world.gate = Some(gate);

    let stage = Stage::with(world);
    let mut window = Window::open(stage.door());

    window.loaded();

    window.says(Asked::SlideDpi(address.clone(), 2000.0));

    let first = entered
        .recv_timeout(Duration::from_secs(2))
        .expect("first errand entered");

    assert_eq!(
        first,
        MouseErrand::SetDpi {
            target: address.clone(),
            dpi: 2000,
        }
    );
    assert!(
        !window.settings().mice.contains_key(&stable_id),
        "settings must not be written before the helper answers"
    );

    for dpi in [2200.0, 2400.0, 2800.0, 3200.0, 4000.0, 4800.0] {
        window.says(Asked::SlideDpi(address.clone(), dpi));
    }

    release.send(()).unwrap();
    window.rests();

    let set_dpi_calls: Vec<u16> = stage
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            MouseErrand::SetDpi { dpi, .. } => Some(dpi),
            _ => None,
        })
        .collect();

    assert_eq!(set_dpi_calls, vec![2000, 4800]);
    assert_eq!(window.settings().mice[&stable_id].dpi, Some(4800));
}

#[test]
fn a_step_that_a_drag_passes_stays_as_it_was() {
    let mouse = superlight("hidraw0");
    let address = mouse.address.clone();
    let stable_id = mouse.stable_id().unwrap();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();

    for dpi in [2400.0, 3200.0, 4000.0] {
        window.says(Asked::SlideDpi(address.clone(), dpi));
        window.rests();
    }

    let kept = window.settings().mice[&stable_id].clone();

    assert_eq!(kept.steps, [400, 800, 3200, 4000, 6400]);
    assert_eq!(kept.active_step, Some(3));
    assert_eq!(kept.dpi, Some(4000));
}

#[test]
fn a_step_dragged_onto_another_becomes_one_with_it() {
    let mouse = superlight("hidraw0");
    let address = mouse.address.clone();
    let stable_id = mouse.stable_id().unwrap();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();
    window.says(Asked::SlideDpi(address.clone(), 3200.0));
    window.rests();

    let kept = window.settings().mice[&stable_id].clone();

    assert_eq!(kept.steps, [400, 800, 3200, 6400]);
    assert_eq!(kept.active_step, Some(2));

    window.says(Asked::SelectStep(address, 0));
    window.rests();

    let kept = window.settings().mice[&stable_id].clone();

    assert_eq!(kept.steps, [400, 800, 3200, 6400]);
    assert_eq!(kept.dpi, Some(400));
}

#[test]
fn unplugging_a_mouse_while_it_is_set_stops_queued_writes_and_keeps_settings_clean() {
    let mouse = superlight("hidraw0");
    let address = mouse.address.clone();
    let stable_id = mouse.stable_id().unwrap();
    let (gate, entered, release) = Gate::pair();
    let mut world = World::with(vec![ListedMouse::Supported(mouse)]);

    world.gate = Some(gate);

    let stage = Stage::with(world);
    let mut window = Window::open(stage.door());

    window.loaded();
    window.says(Asked::SlideDpi(address.clone(), 2400.0));
    entered.recv_timeout(Duration::from_secs(2)).unwrap();
    window.says(Asked::SlideDpi(address, 3200.0));

    stage.world.lock().write_error = Some(MouseTrouble::Gone);
    release.send(()).unwrap();
    window.rests();

    let text = window.reads();

    assert!(
        text.contains("This mouse was disconnected while applying the change."),
        "{text}"
    );
    assert!(!window.settings().mice.contains_key(&stable_id));

    let set_dpi_count = stage
        .calls()
        .into_iter()
        .filter(|call| matches!(call, MouseErrand::SetDpi { .. }))
        .count();

    assert_eq!(set_dpi_count, 1);
}

#[test]
fn steps_can_be_added_up_to_the_limit_and_removed_down_to_one() {
    let mouse = superlight("hidraw0");
    let address = mouse.address.clone();
    let stable_id = mouse.stable_id().unwrap();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();

    for _ in 0..10 {
        window.says(Asked::AddStep(address.clone()));
        window.rests();
    }

    let kept = window.settings().mice.get(&stable_id).unwrap();

    assert_eq!(kept.steps.len(), MOST_MOUSE_STEPS);

    let calls_at_max = stage.calls().len();

    window.says(Asked::AddStep(address.clone()));
    window.rests();

    assert_eq!(stage.calls().len(), calls_at_max);

    for _ in 0..10 {
        window.says(Asked::RemoveStep(address.clone()));
        window.rests();
    }

    let kept = window.settings().mice.get(&stable_id).unwrap();

    assert_eq!(kept.steps.len(), 1);

    let calls_at_min = stage.calls().len();

    window.says(Asked::RemoveStep(address));
    window.rests();

    assert_eq!(stage.calls().len(), calls_at_min);
}

#[test]
fn hotplug_refreshes_the_list_when_the_page_is_in_sight() {
    let stage = Stage::with(World::with(Vec::new()));
    let mut window = Window::open(stage.door());

    window.loaded();

    assert!(!window.reads().contains("Logitech G Pro X Superlight"));

    stage
        .world
        .lock()
        .listed
        .push(ListedMouse::Supported(superlight("hidraw0")));
    stage.plug_event();
    window.rests();

    assert!(window.reads().contains("Logitech G Pro X Superlight"));
}

#[test]
fn everything_on_the_page_is_reached_by_keys_with_names_and_roles() {
    let stage = Stage::with(World::with(vec![
        ListedMouse::Supported(superlight("hidraw0")),
        ListedMouse::Supported(onboard_mouse("hidraw1")),
        ListedMouse::Unsupported(unsupported_dell()),
    ]));
    let mut window = Window::open(stage.door());

    window.loaded();
    window.is_walked_through();
}

#[test]
fn search_catalogue_finds_dpi_and_report_rate_on_the_pointing_page() {
    let app = SettingsApp {
        settings: Settings::default(),
        ..SettingsApp::default()
    };
    let listed = app.all_single_settings();

    assert!(
        listed
            .iter()
            .any(|item| item.page == Page::Pointing.id() && item.name == "Mouse DPI")
    );
    assert!(
        listed
            .iter()
            .any(|item| item.page == Page::Pointing.id() && item.name == "Mouse report rate")
    );

    for sought in ["dpi", "report rate"] {
        let app = SettingsApp {
            sought: sought.to_owned(),
            ..SettingsApp::default()
        };

        assert!(app.finds(Page::Pointing), "{sought}");
    }
}

#[test]
fn keyboard_operates_the_step_tiles_and_add_step_button() {
    let mouse = superlight("hidraw0");
    let stable_id = mouse.stable_id().unwrap();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();
    window.goes_by_keys_to("Add DPI step");
    window.types(Key::Enter);
    window.rests();

    assert_eq!(window.settings().mice[&stable_id].steps.len(), 6);
}

#[test]
fn a_razer_mouse_with_lasting_memory_writes_once_when_a_drag_is_let_go() {
    let mouse = razer_deathadder("hidraw0");
    let stable_id = mouse.stable_id().unwrap();
    let address = mouse.address.clone();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();

    assert!(text.contains("Razer DeathAdder V3 Pro (Wired)"), "{text}");
    assert!(text.contains("80 % (charging)"), "{text}");
    assert!(text.contains("USB"), "{text}");
    assert!(!text.contains("Let VDE set it"), "{text}");

    let slider_rect = window
        .shown
        .lies_where("dpi slider hidraw0")
        .expect("razer dpi slider rect");
    let y = slider_rect.y + slider_rect.height / 2.0;

    let at_share = |window: &Window, share: f32| {
        let x = slider_rect.x + slider_rect.width * share;
        let (sx, sy) = window.shown.on_the_surface((x, y));

        Pointed::Moved { x: sx, y: sy }
    };

    let start = at_share(&window, 0.10);
    let mid_a = at_share(&window, 0.25);
    let mid_b = at_share(&window, 0.40);
    let end = at_share(&window, 0.55);

    window.shown.points(start);
    window.shown.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 1,
    });
    window.shown.points(mid_a);
    window.shown.points(mid_b);
    window.shown.points(end);
    window.rests();

    let during_drag: Vec<u16> = stage
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            MouseErrand::SetDpi { dpi, .. } => Some(dpi),
            _ => None,
        })
        .collect();

    assert!(
        during_drag.is_empty(),
        "lasting memory must not be written while dragging: {during_drag:?}"
    );

    window.shown.points(Pointed::Released {
        button: PointerButton::Left,
    });
    window.rests();

    let after_release: Vec<u16> = stage
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            MouseErrand::SetDpi { dpi, .. } => Some(dpi),
            _ => None,
        })
        .collect();

    assert_eq!(after_release.len(), 1, "{after_release:?}");

    let chosen_dpi = after_release[0];

    assert_ne!(chosen_dpi, 1600);
    assert_eq!(window.settings().mice[&stable_id].dpi, Some(chosen_dpi));

    window.says(Asked::SlideDpi(address.clone(), f64::from(chosen_dpi)));
    window.rests();

    let after_same: Vec<u16> = stage
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            MouseErrand::SetDpi { dpi, .. } => Some(dpi),
            _ => None,
        })
        .collect();

    assert_eq!(after_same, vec![chosen_dpi]);

    let calls_before_extra_step = stage.calls().len();

    window.says(Asked::AddStep(address));
    window.rests();

    assert_eq!(stage.calls().len(), calls_before_extra_step);
}

#[test]
fn a_steelseries_mouse_shows_unknown_until_picked_or_kept_and_marks_unconfirmed_as_set() {
    let mouse = steelseries_rival600("hidraw0");
    let stable_id = mouse.stable_id().unwrap();
    let address = mouse.address.clone();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse.clone())]));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();
    let drawn = window.drawn_text();

    assert!(text.contains("SteelSeries Rival 600"), "{text}");
    assert!(text.contains("—"), "{text}");
    assert!(
        text.contains("Speed comparison for SteelSeries Rival 600: unknown DPI"),
        "{text}"
    );
    assert!(drawn.contains("Pick a DPI to compare speed"), "{drawn}");
    assert!(!drawn.contains("0 DPI"), "{drawn}");
    assert!(!drawn.contains("0 Hz"), "{drawn}");

    let calls_before_remove = stage.calls().len();

    window.says(Asked::RemoveStep(address.clone()));
    window.rests();

    assert_eq!(stage.calls().len(), calls_before_remove);

    let calls_before_add = stage.calls().len();

    window.says(Asked::AddStep(address.clone()));
    window.rests();

    assert_eq!(stage.calls().len(), calls_before_add);

    window.says(Asked::SelectStep(address.clone(), 1));
    window.rests();

    let drawn = window.drawn_text();

    assert!(drawn.contains("1,600 DPI (set)"), "{drawn}");
    assert_eq!(window.settings().mice[&stable_id].dpi, Some(1600));

    window.says(Asked::SetReportRate(address, 500));
    window.rests();

    let drawn = window.drawn_text();

    assert!(drawn.contains("500 Hz (set)"), "{drawn}");
    assert_eq!(window.settings().mice[&stable_id].report_rate, Some(500));

    let mut kept_settings = Settings::default();

    kept_settings.mice.insert(
        stable_id,
        MouseSettings {
            dpi: Some(2400),
            steps: vec![800, 2400],
            active_step: Some(1),
            report_rate: Some(500),
        },
    );

    let kept_stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut kept_window = Window::sized(
        kept_stage.door(),
        &kept_settings,
        Measure::like(1.0, 8.0, 17.0),
        (1060, 1200),
    );

    kept_window.loaded();

    let kept_text = kept_window.reads();
    let kept_drawn = kept_window.drawn_text();

    assert!(kept_drawn.contains("2,400 DPI"), "{kept_drawn}");
    assert!(kept_drawn.contains("500 Hz"), "{kept_drawn}");
    assert!(!kept_text.contains("unknown DPI"), "{kept_text}");
    assert!(!kept_drawn.contains("—"), "{kept_drawn}");
}

#[test]
fn a_mouse_with_one_dpi_step_hides_steps_and_never_sends_set_steps() {
    let mouse = single_step_mouse("hidraw0");
    let stable_id = mouse.stable_id().unwrap();
    let address = mouse.address.clone();
    let stage = Stage::with(World::with(vec![ListedMouse::Supported(mouse)]));
    let mut window = Window::open(stage.door());

    window.loaded();

    let text = window.reads();

    assert!(text.contains("Razer DeathAdder Essential"), "{text}");
    assert!(!text.contains("Add DPI step"), "{text}");
    assert!(!text.contains("Remove DPI step"), "{text}");
    assert!(!text.contains("Active step"), "{text}");

    let calls_before = stage.calls().len();

    window.says(Asked::AddStep(address.clone()));
    window.says(Asked::RemoveStep(address.clone()));
    window.says(Asked::SelectStep(address.clone(), 0));
    window.rests();

    assert_eq!(stage.calls().len(), calls_before);

    window.says(Asked::SlideDpi(address, 1600.0));
    window.rests();

    assert!(
        !stage
            .calls()
            .iter()
            .any(|call| matches!(call, MouseErrand::SetSteps { .. }))
    );
    assert!(
        stage
            .calls()
            .iter()
            .any(|call| matches!(call, MouseErrand::SetDpi { dpi: 1600, .. }))
    );

    let kept = &window.settings().mice[&stable_id];

    assert_eq!(kept.dpi, Some(1600));
    assert!(kept.steps.is_empty());
    assert_eq!(kept.active_step, None);
}

#[test]
fn busy_trouble_shows_try_again_and_retries_cleanly() {
    let mouse = razer_deathadder("hidraw0");
    let stable_id = mouse.stable_id().unwrap();
    let address = mouse.address.clone();
    let mut world = World::with(vec![ListedMouse::Supported(mouse)]);

    world.write_error = Some(MouseTrouble::Busy);

    let stage = Stage::with(world);
    let mut window = Window::open(stage.door());

    window.loaded();
    window.says(Asked::SlideDpi(address.clone(), 2400.0));
    window.rests();

    let text = window.reads();

    assert!(text.contains("This mouse is busy. Try again."), "{text}");
    assert!(text.contains("Try again"), "{text}");
    assert!(!window.settings().mice.contains_key(&stable_id));

    stage.world.lock().write_error = None;
    window.says(Asked::Retry(address));
    window.rests();

    let text = window.reads();

    assert!(!text.contains("This mouse is busy."), "{text}");
    assert_eq!(window.settings().mice[&stable_id].dpi, Some(2400));
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_mouse_dpi_states_are_drawn_off_screen() {
    let into = env::var_os("VDE_DPI_PICTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../target/h/pictures"
            ))
        });

    fs::create_dir_all(&into).unwrap();

    type After = Box<dyn FnOnce(&mut Window)>;

    let renderer = Renderer::open_to_draw().unwrap();
    let draw = |name: &str,
                appearance: Appearance,
                text_size: f64,
                size: (u32, u32),
                world: World,
                after: Option<After>| {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text_size;

        let stage = Stage::with(world);
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        let mut window = Window::sized(stage.door(), &settings, measure, size);

        window.loaded();

        if let Some(after) = after {
            after(&mut window);
            window.rests();
        }

        window.shown.waits(Duration::from_secs(1));

        let pixels = window.shown.pictured(&renderer).unwrap();
        let path = into.join(format!("{name}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    };

    draw(
        "dark-wide-one",
        Appearance::Dark,
        1.0,
        (1060, 860),
        World::with(vec![ListedMouse::Supported(superlight("hidraw0"))]),
        None,
    );
    draw(
        "light-wide-one",
        Appearance::Light,
        1.0,
        (1060, 860),
        World::with(vec![ListedMouse::Supported(superlight("hidraw0"))]),
        None,
    );
    draw(
        "dark-narrow-one",
        Appearance::Dark,
        1.0,
        (640, 940),
        World::with(vec![ListedMouse::Supported(superlight("hidraw0"))]),
        None,
    );
    draw(
        "dark-large-one",
        Appearance::Dark,
        1.5,
        (1060, 1080),
        World::with(vec![ListedMouse::Supported(superlight("hidraw0"))]),
        None,
    );
    draw(
        "dark-wide-two",
        Appearance::Dark,
        1.0,
        (1060, 1220),
        World::with(vec![
            ListedMouse::Supported(superlight("hidraw0")),
            ListedMouse::Supported(mx_master("hidraw1")),
        ]),
        None,
    );
    draw(
        "dark-wide-none",
        Appearance::Dark,
        1.0,
        (1060, 760),
        World::with(Vec::new()),
        None,
    );
    draw(
        "dark-wide-unsupported",
        Appearance::Dark,
        1.0,
        (1060, 760),
        World::with(vec![ListedMouse::Unsupported(unsupported_dell())]),
        None,
    );
    draw(
        "dark-wide-onboard",
        Appearance::Dark,
        1.0,
        (1060, 920),
        World::with(vec![ListedMouse::Supported(onboard_mouse("hidraw0"))]),
        None,
    );
    draw(
        "dark-wide-steelseries-unknown",
        Appearance::Dark,
        1.0,
        (1060, 860),
        World::with(vec![ListedMouse::Supported(steelseries_rival600(
            "hidraw0",
        ))]),
        None,
    );
    draw(
        "light-wide-steelseries-unknown",
        Appearance::Light,
        1.0,
        (1060, 860),
        World::with(vec![ListedMouse::Supported(steelseries_rival600(
            "hidraw0",
        ))]),
        None,
    );

    {
        let mouse = steelseries_rival600("hidraw0");
        let address = mouse.address.clone();

        draw(
            "dark-wide-steelseries-set",
            Appearance::Dark,
            1.0,
            (1060, 860),
            World::with(vec![ListedMouse::Supported(mouse)]),
            Some(Box::new(move |window| {
                window.says(Asked::SelectStep(address.clone(), 1));
                window.rests();
                window.says(Asked::SetReportRate(address, 500));
            })),
        );
    }

    draw(
        "dark-wide-razer-single-step",
        Appearance::Dark,
        1.0,
        (1060, 860),
        World::with(vec![ListedMouse::Supported(single_step_mouse("hidraw0"))]),
        None,
    );

    for (label, trouble) in [
        ("trouble-asleep", MouseTrouble::Asleep),
        ("trouble-gone", MouseTrouble::Gone),
        ("trouble-refused", MouseTrouble::NotAllowed),
        (
            "trouble-not-confirmed",
            MouseTrouble::NotConfirmed {
                asked: 3200,
                read_back: 800,
            },
        ),
    ] {
        let mouse = superlight("hidraw0");
        let address = mouse.address.clone();
        let mut world = World::with(vec![ListedMouse::Supported(mouse)]);

        world.write_error = Some(trouble);

        draw(
            label,
            Appearance::Dark,
            1.0,
            (1060, 920),
            world,
            Some(Box::new(move |window| {
                window.says(Asked::SlideDpi(address, 3200.0));
            })),
        );
    }
}
