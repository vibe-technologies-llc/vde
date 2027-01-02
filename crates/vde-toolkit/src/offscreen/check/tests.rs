use std::rc::Rc;

use vde_aloud::{Acts, Bounds, Node, Role, State};
use vde_config::Settings;
use vde_core::{Key, KeyEvent, Modifiers, Picture, Pixels, Rgb, Size};
use vde_widgets::{Icon, Ink, Measure, Rect};

use super::{
    Exception, ExceptionKind, FindingKind, TargetBox, TextSize, ThemeChecked, note_tree,
    target_meets_size,
};
use crate::{
    app::{App, Heeded, Input, Voiced},
    desk::Desk,
    element::{Area, Dialog, Drawn, Element, Tone, Wide},
    offscreen::Offscreen,
};

fn window_of<A: App>(app: A) -> Offscreen<A> {
    let mut window = Offscreen::of(app, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

    window.is_sized(640, 480);
    window
}

struct NamelessApp {
    named: bool,
}

impl App for NamelessApp {
    type Message = ();

    fn title(&self) -> String {
        "Nameless".to_owned()
    }

    fn view(&self) -> Element<()> {
        let icon = Element::icon(Icon::Search, Some(()));

        if self.named {
            icon.told("Search")
        } else {
            icon
        }
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn nameless_control_is_found_and_named_one_is_not() {
    let mut faulty = window_of(NamelessApp { named: false });

    let checked = faulty.check();

    assert!(
        checked
            .findings
            .iter()
            .any(|finding| matches!(finding.kind, FindingKind::Nameless { .. })),
        "expected Nameless finding, got: {checked}"
    );

    let mut clean = window_of(NamelessApp { named: true });

    clean.check().assert_clean();
}

#[test]
fn roleless_interactive_node_is_found_and_button_role_is_not() {
    let mut group_button = Node::of(1, Role::Group).named("Do it").lying_at(Bounds {
        x: 10,
        y: 10,
        width: 80,
        height: 30,
    });

    group_button.acts = Acts {
        press: true,
        ..Acts::default()
    };
    group_button.states = group_button.states.with(State::Enabled);

    let mut seen = std::collections::BTreeMap::new();
    let mut reached = std::collections::HashSet::new();

    note_tree(
        &group_button,
        super::Within::default(),
        &mut seen,
        &mut reached,
    );

    assert!(seen[&1].is_roleless);

    let mut proper_button = Node::of(2, Role::Button).named("Do it").lying_at(Bounds {
        x: 10,
        y: 10,
        width: 80,
        height: 30,
    });

    proper_button.acts = Acts {
        press: true,
        ..Acts::default()
    };
    proper_button.states = proper_button.states.with(State::Enabled);

    let mut clean_seen = std::collections::BTreeMap::new();
    let mut clean_reached = std::collections::HashSet::new();

    note_tree(
        &proper_button,
        super::Within::default(),
        &mut clean_seen,
        &mut clean_reached,
    );

    assert!(!clean_seen[&2].is_roleless);
}

struct UnreachedApp {
    reachable: bool,
}

impl App for UnreachedApp {
    type Message = ();

    fn title(&self) -> String {
        "Unreached".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::button("Reachable", ())
    }

    fn voiced(&self, _window: Rect, _measure: &Measure) -> Vec<Voiced<()>> {
        if self.reachable {
            return Vec::new();
        }

        vec![Voiced::Item {
            rect: Rect::new(20.0, 80.0, 120.0, 32.0),
            name: "Ghost row".to_owned(),
            about: String::new(),
            place: (0, 1),
            is_chosen: false,
            means: (),
        }]
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn unreached_control_is_found_and_reachable_one_is_not() {
    let mut faulty = window_of(UnreachedApp { reachable: false });

    let checked = faulty.check();

    assert!(
        checked.findings.iter().any(|finding| matches!(
            finding.kind,
            FindingKind::Unreached { .. }
        ) && finding.words == "Ghost row"),
        "expected Unreached finding for Ghost row, got: {checked}"
    );

    let mut clean = window_of(UnreachedApp { reachable: true });

    clean.check().assert_clean();
}

struct FocusRingApp {
    draws_ring: bool,
}

impl App for FocusRingApp {
    type Message = ();

    fn title(&self) -> String {
        "Focus".to_owned()
    }

    fn view(&self) -> Element<()> {
        if self.draws_ring {
            Element::column(vec![
                Element::button("First", ()),
                Element::button("Second", ()),
            ])
        } else {
            let silent_area = Element::from(Area {
                least: 36.0,
                means: Some(()),
                ..Area::of("silent", Element::text("Silent target"))
            })
            .told("Silent target");

            Element::column(vec![Element::button("First", ()), silent_area])
        }
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn focus_not_seen_check_passes_when_rings_are_drawn() {
    let mut clean = window_of(FocusRingApp { draws_ring: true });

    clean.check().assert_clean();
}

#[test]
fn focus_not_seen_is_caught_when_shapes_do_not_change_on_focus() {
    let node = Node::of(1, Role::Button)
        .named("Invisible")
        .lying_at(Bounds {
            x: 10,
            y: 10,
            width: 80,
            height: 30,
        });
    let wear = vde_theme::Wear::of(vde_theme::Theme::of(vde_theme::Appearance::Dark));
    let shapes = vec![vde_widgets::Shape::Fill {
        rect: Rect::new(10.0, 10.0, 80.0, 30.0),
        tint: vde_widgets::Tint::solid(wear.raised),
        radius: 6.0,
    }];

    assert!(!super::focus_is_visible(
        &node, &shapes, &shapes, &wear, 1.0
    ));

    let mut with_ring = shapes.clone();

    with_ring.push(vde_widgets::Shape::Moving(vde_widgets::Moving::Ring {
        who: vde_widgets::Glider::Of(vde_widgets::named("ring")),
        rect: Rect::new(7.0, 7.0, 86.0, 36.0),
        tint: vde_widgets::Tint::solid(wear.accent_ink),
        radius: 9.0,
        width: 2.0,
    }));

    assert!(super::focus_is_visible(
        &node, &with_ring, &shapes, &wear, 1.0
    ));
}

struct TrapApp {
    traps_tab: bool,
}

impl App for TrapApp {
    type Message = ();

    fn title(&self) -> String {
        "Trap".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::column(vec![
            Element::button("First", ()),
            Element::button("Second", ()),
            Element::button("Third", ()),
        ])
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        _: &mut Desk<()>,
    ) -> Heeded {
        if self.traps_tab
            && let Input::Key(event) = input
            && event.key == Key::Tab
        {
            return Heeded::AsBefore;
        }

        Heeded::Not
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn focus_in_circles_is_found_when_tab_is_trapped_and_not_when_free() {
    let mut faulty = window_of(TrapApp { traps_tab: false });

    faulty.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    faulty.app_mut().traps_tab = true;

    let checked = faulty.check();

    assert!(
        checked
            .findings
            .iter()
            .any(|finding| matches!(finding.kind, FindingKind::FocusInCircles { .. })),
        "expected FocusInCircles finding, got: {checked}"
    );

    let mut clean = window_of(TrapApp { traps_tab: false });

    clean.check().assert_clean();
}

struct DialogFocusApp {
    open: bool,
    remove_opener_on_close: bool,
    opener_present: bool,
}

#[derive(Clone, Debug)]
enum DialogMsg {
    Open,
    Close,
    Keep,
}

impl App for DialogFocusApp {
    type Message = DialogMsg;

    fn title(&self) -> String {
        "DialogFocus".to_owned()
    }

    fn view(&self) -> Element<DialogMsg> {
        let mut items = vec![Element::button("Stay here", DialogMsg::Keep)];

        if self.opener_present {
            items.push(Element::button("Open dialog", DialogMsg::Open));
        }

        Element::column(items)
    }

    fn dialog(&self) -> Option<Dialog<DialogMsg>> {
        self.open.then(|| Dialog {
            title: "Confirm".to_owned(),
            icon: Icon::Info,
            view: Element::button("Done", DialogMsg::Close),
            wide: 300.0,
            tall: 0.0,
            closed: DialogMsg::Close,
        })
    }

    fn update(&mut self, message: DialogMsg, _: &mut Desk<DialogMsg>) {
        match message {
            DialogMsg::Open => self.open = true,

            DialogMsg::Close => {
                self.open = false;

                if self.remove_opener_on_close {
                    self.opener_present = false;
                }
            }

            DialogMsg::Keep => {}
        }
    }
}

#[test]
fn focus_lost_after_dialog_is_found_when_opener_vanishes_and_restored_when_it_stays() {
    let mut faulty = window_of(DialogFocusApp {
        open: false,
        remove_opener_on_close: true,
        opener_present: true,
    });

    faulty.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    faulty.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    faulty.says(DialogMsg::Open);
    faulty.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    let checked = faulty.check();

    assert!(
        checked
            .findings
            .iter()
            .any(|finding| matches!(finding.kind, FindingKind::FocusLostAfterDialog { .. })),
        "expected FocusLostAfterDialog finding, got: {checked}"
    );

    let mut clean = window_of(DialogFocusApp {
        open: false,
        remove_opener_on_close: false,
        opener_present: true,
    });

    clean.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    clean.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    clean.says(DialogMsg::Open);
    clean.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    clean.check().assert_clean();

    assert_eq!(clean.name_of_the_focused().as_deref(), Some("Open dialog"));
}

struct ContrastApp {
    low_contrast: bool,
    over_picture: bool,
}

impl App for ContrastApp {
    type Message = ();

    fn title(&self) -> String {
        "Contrast".to_owned()
    }

    fn view(&self) -> Element<()> {
        let low = self.low_contrast;
        let over_picture = self.over_picture;

        Element::column(vec![
            Element::button("Action", ()),
            Element::Drawn(Drawn {
                wide: Some(240.0),
                tall: 40.0,
                draw: Rc::new(move |rect, on| {
                    let bg = on.wear.raised;

                    on.fill(rect, bg, 6.0);

                    if over_picture {
                        let size = Size {
                            width: 240,
                            height: 40,
                        };
                        let picture = Picture::from(Pixels {
                            size,
                            bytes: vec![120; 240 * 40 * 4],
                        });

                        on.picture(rect, &picture);
                    }

                    let fg = if low {
                        Rgb::new(
                            bg.red.saturating_add(12),
                            bg.green.saturating_add(12),
                            bg.blue.saturating_add(12),
                        )
                    } else {
                        on.wear.text
                    };

                    on.write(rect.x + 8.0, rect.y + 8.0, "Sample words", Ink::of(fg, bg));
                }),
            }),
        ])
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn low_contrast_is_found_in_all_themes_and_good_contrast_passes() {
    let mut faulty = window_of(ContrastApp {
        low_contrast: true,
        over_picture: false,
    });

    let checked = faulty.check();

    for theme in ThemeChecked::ALL {
        assert!(
            checked.findings.iter().any(|finding| {
                matches!(finding.kind, FindingKind::LowContrast { .. })
                    && finding.theme == theme
                    && finding.words == "Sample words"
            }),
            "expected LowContrast in {theme}, got: {checked}"
        );
    }

    let mut clean = window_of(ContrastApp {
        low_contrast: false,
        over_picture: false,
    });

    clean.check().assert_clean();

    let mut pictured = window_of(ContrastApp {
        low_contrast: true,
        over_picture: true,
    });

    let checked_pictured = pictured.check();

    checked_pictured.assert_clean();

    assert!(checked_pictured.unknown_behind >= 4);
}

#[test]
fn small_target_follows_wcag_2_5_8_size_spacing_and_inline_exceptions() {
    let tight_a = TargetBox {
        id: 1,
        rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        is_inline_link: false,
        is_container_of: None,
    };
    let tight_b = TargetBox {
        id: 2,
        rect: Rect::new(18.0, 0.0, 16.0, 16.0),
        is_inline_link: false,
        is_container_of: None,
    };

    assert!(!target_meets_size(&tight_a, &[tight_a, tight_b], &[]));

    let spaced_b = TargetBox {
        id: 2,
        rect: Rect::new(26.0, 0.0, 16.0, 16.0),
        is_inline_link: false,
        is_container_of: None,
    };

    assert!(target_meets_size(&tight_a, &[tight_a, spaced_b], &[]));

    let inline_link = TargetBox {
        id: 3,
        rect: Rect::new(0.0, 0.0, 16.0, 14.0),
        is_inline_link: true,
        is_container_of: None,
    };

    assert!(target_meets_size(
        &inline_link,
        &[inline_link, tight_b],
        &[]
    ));

    let full_size = TargetBox {
        id: 4,
        rect: Rect::new(0.0, 0.0, 24.0, 24.0),
        is_inline_link: false,
        is_container_of: None,
    };

    assert!(target_meets_size(&full_size, &[full_size, tight_b], &[]));
}

struct CutOffApp {
    with_hint: bool,
    intentional_ellipsis: bool,
}

impl App for CutOffApp {
    type Message = ();

    fn title(&self) -> String {
        "CutOff".to_owned()
    }

    fn view(&self) -> Element<()> {
        if self.intentional_ellipsis {
            return Element::button("Save as…", ());
        }

        let with_hint = self.with_hint;
        let drawn = Element::Drawn(Drawn {
            wide: Some(180.0),
            tall: 32.0,
            draw: Rc::new(move |rect, on| {
                let ink = Ink::of(on.wear.text, on.wear.ground);

                on.left(rect, "Preferences panel", ink);

                if with_hint {
                    on.tell_if_cut(rect, "Preferences panel", ink);
                }
            }),
        });
        let area = Element::from(Area {
            wide: Wide::Fixed(180.0),
            least: 32.0,
            means: Some(()),
            ..Area::of("narrow", drawn)
        });

        Element::row(vec![area.called("Preferences panel"), Element::Spread])
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn cut_off_at_twice_text_is_found_unless_hinted_or_intentional() {
    let mut faulty = window_of(CutOffApp {
        with_hint: false,
        intentional_ellipsis: false,
    });

    let checked = faulty.check();

    assert!(
        checked.findings.iter().any(|finding| {
            matches!(finding.kind, FindingKind::CutOffAtTwiceText { .. })
                && finding.text == TextSize::Twice
        }),
        "expected CutOffAtTwiceText finding, got: {checked}"
    );

    let mut hinted = window_of(CutOffApp {
        with_hint: true,
        intentional_ellipsis: false,
    });

    hinted.check().assert_clean();

    let mut intentional = window_of(CutOffApp {
        with_hint: false,
        intentional_ellipsis: true,
    });

    intentional.check().assert_clean();
}

struct ColorAloneApp {
    with_sign: bool,
}

impl App for ColorAloneApp {
    type Message = ();

    fn title(&self) -> String {
        "ColorAlone".to_owned()
    }

    fn view(&self) -> Element<()> {
        let with_sign = self.with_sign;

        Element::column(vec![
            Element::button("Check", ()),
            Element::Drawn(Drawn {
                wide: Some(200.0),
                tall: 40.0,
                draw: Rc::new(move |rect, on| {
                    let dot = Rect::new(rect.x + 10.0, rect.y + 14.0, 12.0, 12.0);

                    on.fill(dot, on.wear.danger, 6.0);

                    if with_sign {
                        on.write(
                            rect.x + 28.0,
                            rect.y + 10.0,
                            "Offline",
                            Ink::of(on.wear.text, on.wear.ground),
                        );
                    }
                }),
            }),
        ])
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn told_by_color_alone_is_found_without_label_and_passes_with_one() {
    let mut faulty = window_of(ColorAloneApp { with_sign: false });

    let checked = faulty.check();

    assert!(
        checked.findings.iter().any(|finding| {
            matches!(
                finding.kind,
                FindingKind::ToldByColorAlone { tone: Tone::Danger }
            )
        }),
        "expected ToldByColorAlone finding, got: {checked}"
    );

    let mut clean = window_of(ColorAloneApp { with_sign: true });

    clean.check().assert_clean();
}

#[test]
fn named_exception_exempts_only_matching_finding() {
    let mut faulty = window_of(ColorAloneApp { with_sign: false });
    let exceptions = [Exception {
        kind: ExceptionKind::ToldByColorAlone,
        words: "Danger indicator",
        reason: "test exception for bare indicator",
    }];

    faulty.check_with(&exceptions).assert_clean();

    let wrong_kind = [Exception {
        kind: ExceptionKind::Nameless,
        words: "Danger indicator",
        reason: "wrong kind",
    }];

    assert!(!faulty.check_with(&wrong_kind).is_clean());
}

#[derive(Clone, Debug, PartialEq)]
enum SwallowMessage {
    PressedArea,
    MenuAction,
    Dragged,
    Switched,
}

#[derive(Default)]
struct CutOffClickApp {
    pressed: usize,
    dragged: usize,
    switched: usize,
}

impl App for CutOffClickApp {
    type Message = SwallowMessage;

    fn title(&self) -> String {
        "CutOffClick".to_owned()
    }

    fn view(&self) -> Element<SwallowMessage> {
        let menu: crate::element::Menus<SwallowMessage> = Rc::new(|| {
            vec![vec![vde_widgets::Entry {
                icon: Icon::Info,
                text: "Inspect".to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
                means: SwallowMessage::MenuAction,
            }]]
        });
        let long = "A remarkably long item name that cannot possibly fit inside a narrow row";

        let area_row: Element<SwallowMessage> = Area {
            wide: Wide::Fixed(140.0),
            means: Some(SwallowMessage::PressedArea),
            menu: Some(menu),
            ..Area::of("narrow-area", Element::text(long))
        }
        .into();

        let dragged_row: Element<SwallowMessage> = Area {
            wide: Wide::Fixed(140.0),
            means: Some(SwallowMessage::PressedArea),
            ..Area::of("drag-row-1", Element::text(long))
        }
        .into();
        let dragged_row = dragged_row.shuffled("drag-row-1", |_| SwallowMessage::Dragged);

        let dragged_row_two: Element<SwallowMessage> = Area {
            wide: Wide::Fixed(140.0),
            means: Some(SwallowMessage::PressedArea),
            ..Area::of("drag-row-2", Element::text(long))
        }
        .into();
        let dragged_row_two = dragged_row_two.shuffled("drag-row-2", |_| SwallowMessage::Dragged);

        let setting_row = Element::at_most(
            180.0,
            Element::setting(
                long,
                "",
                crate::element::Setting::Switch {
                    is_on: self.switched % 2 == 1,
                    turned: SwallowMessage::Switched,
                },
                None,
            ),
        );

        Element::around(
            24.0,
            24.0,
            Element::column(vec![
                area_row,
                Element::column(vec![dragged_row, dragged_row_two]),
                setting_row,
            ]),
        )
    }

    fn update(&mut self, message: SwallowMessage, _desk: &mut Desk<SwallowMessage>) {
        match message {
            SwallowMessage::PressedArea => self.pressed += 1,
            SwallowMessage::MenuAction => {}
            SwallowMessage::Dragged => self.dragged += 1,
            SwallowMessage::Switched => self.switched += 1,
        }
    }
}

#[test]
fn cut_off_text_hints_do_not_swallow_clicks_menus_drags_or_controls() {
    use vde_wayland::{Pointed, PointerButton};

    let mut window = window_of(CutOffClickApp::default());

    let shapes = window.shapes();

    let text_centers: Vec<(f64, f64)> = shapes
        .iter()
        .filter_map(|shape| match shape {
            vde_widgets::Shape::Text { x, y, text, .. } if text.contains('…') => {
                Some((f64::from(*x) + 12.0, f64::from(*y) + 6.0))
            }

            _ => None,
        })
        .collect();

    assert!(
        text_centers.len() >= 2,
        "expected at least 2 truncated text labels, got {text_centers:?}"
    );

    let margins = window.face.extent.margins();
    let factor = f64::from(window.face.extent.factor());

    let to_surface = |(x, y): (f64, f64)| {
        (
            x / factor + f64::from(margins.left),
            y / factor + f64::from(margins.top),
        )
    };

    let area_at = text_centers[0];
    let area_surface = to_surface(area_at);

    assert!(
        window
            .face
            .page
            .hint_at(area_at.0 as f32, area_at.1 as f32)
            .is_some_and(|hint| hint.words.contains("remarkably long")),
        "hover hint must still be recorded for cut-off text"
    );

    window.points(Pointed::Moved {
        x: area_surface.0,
        y: area_surface.1,
    });
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 1,
    });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });

    assert_eq!(
        window.app().pressed,
        1,
        "left click on cut-off text inside Area must reach Area::means"
    );

    window.points(Pointed::Pressed {
        button: PointerButton::Right,
        at: 2,
    });
    window.points(Pointed::Released {
        button: PointerButton::Right,
    });

    assert!(
        window
            .face
            .menu_texts()
            .iter()
            .any(|text| text == "Inspect"),
        "right click on cut-off text inside Area must open its menu"
    );

    window.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    let drag_surface = to_surface(text_centers[1]);

    window.points(Pointed::Moved {
        x: drag_surface.0,
        y: drag_surface.1,
    });
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 3,
    });
    window.points(Pointed::Moved {
        x: drag_surface.0,
        y: drag_surface.1 + 30.0,
    });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });

    assert!(
        window.app().dragged > 0,
        "dragging from cut-off text inside a shuffled row must start the drag"
    );

    let switch_surface = to_surface(
        window
            .face
            .page
            .targets
            .iter()
            .find(|target| {
                matches!(
                    target.deed,
                    crate::page::Deed::Say(SwallowMessage::Switched)
                )
            })
            .map(|target| {
                (
                    f64::from(target.rect.x) + 12.0,
                    f64::from(target.rect.y + target.rect.height / 2.0),
                )
            })
            .expect("switch setting target"),
    );

    window.points(Pointed::Moved {
        x: switch_surface.0,
        y: switch_surface.1,
    });
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 4,
    });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });

    assert_eq!(
        window.app().switched,
        1,
        "clicking on a setting with cut-off text must toggle its control"
    );
}

struct RepeatedHintApp {
    with_redundant_hint: bool,
}

impl App for RepeatedHintApp {
    type Message = ();

    fn title(&self) -> String {
        "RepeatedHint".to_owned()
    }

    fn view(&self) -> Element<()> {
        let icon_tool = Element::icon(Icon::Search, Some(())).told("Search");
        let cut = Area {
            wide: Wide::Fixed(100.0),
            means: Some(()),
            ..Area::of(
                "cut-row",
                Element::text("A remarkably long label that does not fit in one hundred pixels"),
            )
        };
        let mut uncut = Element::button("Apply", ());

        if self.with_redundant_hint {
            uncut = uncut.told("Apply");
        }

        Element::around(
            24.0,
            24.0,
            Element::column(vec![icon_tool, cut.into(), uncut]),
        )
    }

    fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
}

#[test]
fn repeated_hint_is_found_when_uncut_and_passes_when_cut_or_icon_only() {
    let mut bad = window_of(RepeatedHintApp {
        with_redundant_hint: true,
    });

    let checked = bad.check();

    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.kind == FindingKind::RepeatsWhatIsSeen
                && finding.words == "Apply"),
        "expected RepeatsWhatIsSeen for uncut button repeating its label, got:\n{checked}"
    );
    assert!(
        !checked
            .findings
            .iter()
            .any(|finding| finding.kind == FindingKind::RepeatsWhatIsSeen
                && finding.words == "Search"),
        "icon-only tool must not be flagged as repeating what is seen:\n{checked}"
    );

    let mut clean = window_of(RepeatedHintApp {
        with_redundant_hint: false,
    });

    clean.check().assert_clean();
}
