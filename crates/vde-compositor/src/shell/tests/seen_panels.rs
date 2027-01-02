use vde_core::Rect;
use vde_protocol::client::{vde_regions_v1::VdeRegionsV1, vde_shell_v1::VdeShellV1};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface};
use wayland_protocols::ext::{
    background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    image_capture_source::v1::client::ext_image_capture_source_v1::ExtImageCaptureSourceV1,
};

use super::{
    Desk, Guest, MENU, Program,
    capture::Taken,
    parts::{PART, bottom_panel, overlay, wallpaper},
    passes::{asking, enters, pass_by},
};
use crate::shell::Subject;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenPanel {
    pub area: Rect,
    pub pieces: Vec<(Rect, i32)>,
    pub is_one: bool,
    pub is_of_a_window: bool,
    pub windows_above: usize,
    pub identifier: String,
}

impl Program {
    fn is_rounded_at(&self, surface: &WlSurface, cards: &[(Rect, i32)]) {
        let effect = self
            .global::<ExtBackgroundEffectManagerV1>()
            .get_background_effect(surface, &self.handle, ());
        let region = self
            .global::<WlCompositor>()
            .create_region(&self.handle, ());

        for (card, corner) in cards {
            let Rect { origin, size } = *card;

            for line in 0..*corner {
                let down = f64::from(*corner) - f64::from(line) - 0.5;
                let across = (f64::from(*corner).powi(2) - down.powi(2)).sqrt();
                let inset = (f64::from(*corner) - across).ceil() as i32;

                for y in [line, size.height - 1 - line] {
                    region.add(origin.x + inset, origin.y + y, size.width - 2 * inset, 1);
                }
            }

            region.add(
                origin.x,
                origin.y + corner,
                size.width,
                size.height - 2 * corner,
            );
        }

        effect.set_blur_region(Some(&region));
        region.destroy();
        surface.commit();
    }

    fn panels_told(&mut self, desk: &mut Desk) -> Vec<SeenPanel> {
        self.heard.seen.clear();
        self.heard.seen_panels.clear();
        self.global::<VdeShellV1>()
            .get_windows_seen(&self.handle, ());
        desk.talk(self);
        self.heard.seen_panels.clone()
    }

    fn source_of_a_panel(&self, panel: &SeenPanel) -> ExtImageCaptureSourceV1 {
        self.global::<VdeRegionsV1>().create_source_of_a_panel(
            panel.identifier.clone(),
            &self.handle,
            (),
        )
    }
}

#[test]
fn what_is_open_is_told_from_the_highest_down_and_in_its_place_among_the_windows() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _wallpaper = shell.shown_part(&mut desk, wallpaper);
    let bar = shell.shown_part(&mut desk, bottom_panel);
    let _behind = program.opened(&mut desk, 200, 100);
    let pane = program.opened(&mut desk, 200, 100);
    let _menu = program.opened_menu(&mut desk, &pane.shell, false);
    let start = shell.shown_part(&mut desk, overlay);

    shell.is_rounded_at(&bar.surface, &[(Rect::new(0, 0, 1000, 32), 0)]);
    shell.is_rounded_at(&start.surface, &[(Rect::new(20, 300, 400, 420), 12)]);
    desk.talk(&mut shell);

    let told = shell.panels_told(&mut desk);
    let card = Rect::new(20, 300, 400, 420);

    assert_eq!(told.len(), 3);
    assert_eq!(told[0].pieces[0].0, card);
    assert_eq!(told[0].pieces[0].1, 12);
    assert!(!told[0].is_one && !told[0].is_of_a_window);
    assert_eq!(told[1].area, Rect::new(0, 768, 1000, 32));
    assert_eq!(told[1].pieces, [(told[1].area, 0)]);
    assert!(told[1].is_one);
    assert_eq!(told[2].area.size, MENU);
    assert!(told[2].is_of_a_window && told[2].pieces.is_empty());
    assert!(told.iter().all(|panel| panel.windows_above == 0));
    assert_eq!(shell.heard.seen.len(), 2);
}

#[test]
fn a_menu_of_the_window_behind_is_told_below_the_window_in_front() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let behind = program.opened(&mut desk, 200, 100);
    let _menu = program.opened_menu(&mut desk, &behind.shell, false);
    let _front = program.opened(&mut desk, 200, 100);

    let told = shell.panels_told(&mut desk);

    assert_eq!(
        told.iter()
            .map(|panel| panel.windows_above)
            .collect::<Vec<_>>(),
        [1]
    );
}

#[test]
fn cards_that_lie_apart_are_told_one_by_one() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);

    let cards = [
        (Rect::new(600, 20, 300, 80), 12),
        (Rect::new(600, 120, 300, 90), 12),
    ];
    let notices = shell.shown_part(&mut desk, super::parts::notices);

    shell.is_rounded_at(&notices.surface, &cards);
    desk.talk(&mut shell);

    let told = shell.panels_told(&mut desk);
    let pieces: Vec<_> = told.iter().map(|panel| panel.pieces.len()).collect();

    assert_eq!(pieces, [1, 1]);
    assert_eq!(told[0].pieces[0].0.size, cards[0].0.size);
    assert_eq!(told[1].pieces[0].0.size, cards[1].0.size);
}

#[test]
fn a_shape_that_is_no_rounded_card_is_left_to_be_read_from_its_picture() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);

    let stacked = [
        (Rect::new(616, 114, 268, 40), 12),
        (Rect::new(600, 120, 300, 90), 12),
    ];
    let notices = shell.shown_part(&mut desk, super::parts::notices);

    shell.is_rounded_at(&notices.surface, &stacked);
    desk.talk(&mut shell);

    let told = shell.panels_told(&mut desk);

    assert_eq!(told.len(), 1);
    assert_eq!(told[0].pieces, []);
}

#[test]
fn who_knows_the_older_protocol_is_told_of_windows_alone() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let _menu = program.opened_menu(&mut desk, &pane.shell, false);

    for version in [1, 2, 3, 4, 5] {
        shell.heard.seen.clear();
        shell
            .older::<VdeShellV1>(version)
            .get_windows_seen(&shell.handle, ());
        desk.talk(&mut shell);

        assert_eq!(shell.heard.seen.len(), 1);
        assert_eq!(shell.heard.seen_panels, []);
    }
}

#[test]
fn a_menu_is_captured_alone_by_who_was_let_in_to_everything_and_by_nobody_else() {
    let (mut desk, mut part) = asking();

    let mut program = desk.enter();
    let mut helper = desk.let_in(Guest::Helper);

    let pane = program.opened(&mut desk, 200, 100);
    let menu = program.opened_menu(&mut desk, &pane.shell, false);
    let told = part.panels_told(&mut desk).remove(0);

    let sees = |desk: &mut Desk, helper: &mut Program| {
        helper.heard.taken.clear();

        let session = helper.session(&helper.source_of_a_panel(&told));

        desk.talk(helper);

        let size = helper.heard.taken.iter().find_map(|taken| match taken {
            Taken::Size(width, height) => Some((*width, *height)),
            _ => None,
        });

        session.destroy();
        desk.talk(helper);
        size
    };

    assert_eq!(sees(&mut desk, &mut helper), None);

    let (_pass, key) = pass_by(&mut desk, &mut part, |pass| pass.allow_everything());

    enters(&mut desk, &mut helper, &key);

    let size = (told.area.size.width as u32, told.area.size.height as u32);

    assert_eq!(sees(&mut desk, &mut helper), Some(size));

    let panel = desk.shell.panel_named(&told.identifier).unwrap();
    let placed = desk.shell.placed_of(Subject::Panel(panel));

    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].area, told.area);

    menu.popup.destroy();
    menu.surface.destroy();
    desk.talk(&mut program);

    assert_eq!(sees(&mut desk, &mut helper), None);
}
