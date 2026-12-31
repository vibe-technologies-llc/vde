use std::sync::Arc;

use vde_core::Rect;
use wayland_client::{
    Connection, Proxy, QueueHandle,
    protocol::{wl_region::WlRegion, wl_surface::WlSurface},
};
use wayland_protocols::{
    ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
    wp::{
        alpha_modifier::v1::client::wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1,
        presentation_time::client::wp_presentation::WpPresentation,
        viewporter::client::wp_viewport::WpViewport,
    },
};

use crate::{buffer::Buffer, colouring::Painted, state::State, station::Frame, window::SCALE_ONE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub serial: Option<u32>,
    pub width: u32,
    pub height: u32,
    pub margins: Margins,
    pub grip: u32,
    pub scale: u32,
    pub is_opaque: bool,
    pub blur_radius: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Margins {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
}

impl Margins {
    pub fn all(length: u32) -> Self {
        Self {
            left: length,
            right: length,
            top: length,
            bottom: length,
        }
    }

    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

#[derive(Clone, Debug)]
pub struct Canvas {
    pub(crate) connection: Connection,
    pub(crate) surface: WlSurface,
    pub(crate) frame: Frame,
    pub(crate) viewport: Option<WpViewport>,
    pub(crate) presentation: Option<WpPresentation>,
    pub(crate) veil: Option<WpAlphaModifierSurfaceV1>,
    pub(crate) background_effect: Option<ExtBackgroundEffectSurfaceV1>,
    pub(crate) painted: Option<Arc<Painted>>,
    pub(crate) compositor: wayland_client::protocol::wl_compositor::WlCompositor,
    pub(crate) queue: QueueHandle<State>,
    pub(crate) acknowledged: Option<u32>,
    pub(crate) behind: Vec<(Rect, u32)>,
    pub(crate) blurred: Vec<(Rect, u32)>,
    pub(crate) taking: Option<Vec<vde_core::Rect>>,
}

impl Canvas {
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }

    pub fn takes_input_at(&mut self, parts: Option<Vec<vde_core::Rect>>) {
        self.taking = parts;
    }

    pub fn blurs_behind(&mut self, panes: Vec<(Rect, u32)>) {
        self.behind = panes;
    }

    pub fn prepare(&mut self, shown: &Shown, wants_the_time: bool) {
        let Margins {
            left,
            right,
            top,
            bottom,
        } = shown.margins;

        let whole = (shown.width + left + right, shown.height + top + bottom);

        self.frame.is_seen_as((
            left as i32,
            top as i32,
            shown.width as i32,
            shown.height as i32,
        ));

        if let Some(serial) = shown.serial
            && self.acknowledged != shown.serial
        {
            self.frame.acknowledge(serial);
            self.acknowledged = shown.serial;
        }

        match &self.viewport {
            Some(viewport) => viewport.set_destination(whole.0 as i32, whole.1 as i32),

            None if self.surface.version() >= 3 => {
                self.surface
                    .set_buffer_scale((shown.scale / SCALE_ONE).max(1) as i32);
            }

            None => {}
        }

        let touched = self.region();
        let grip = |margin: u32| margin.min(shown.grip);

        match &self.taking {
            Some(parts) => {
                for part in parts {
                    touched.add(
                        part.origin.x,
                        part.origin.y,
                        part.size.width,
                        part.size.height,
                    );
                }
            }

            None => touched.add(
                (left - grip(left)) as i32,
                (top - grip(top)) as i32,
                (shown.width + grip(left) + grip(right)) as i32,
                (shown.height + grip(top) + grip(bottom)) as i32,
            ),
        }

        self.surface.set_input_region(Some(&touched));
        touched.destroy();

        if shown.is_opaque {
            let opaque = self.region();

            opaque.add(0, 0, whole.0 as i32, whole.1 as i32);
            self.surface.set_opaque_region(Some(&opaque));
            opaque.destroy();
        } else {
            self.surface.set_opaque_region(None);
        }

        if let Some(effect) = &self.background_effect {
            let of_the_window = shown.blur_radius.map(|radius| {
                let window = Rect::new(
                    left as i32,
                    top as i32,
                    shown.width as i32,
                    shown.height as i32,
                );

                (window, radius)
            });
            let wanted: Vec<(Rect, u32)> =
                self.behind.iter().copied().chain(of_the_window).collect();

            if wanted != self.blurred {
                if wanted.is_empty() {
                    effect.set_blur_region(None);
                } else {
                    let region = self.region();

                    for (pane, radius) in &wanted {
                        let Rect { origin, size } = *pane;

                        for (x, y, width, height) in
                            rounded_rects(origin.x, origin.y, size.width, size.height, *radius)
                        {
                            region.add(x, y, width, height);
                        }
                    }

                    effect.set_blur_region(Some(&region));
                    region.destroy();
                }

                self.blurred = wanted;
            }
        }

        self.ask_when_seen(wants_the_time);
    }

    pub fn show(&self, buffer: &Buffer) {
        const DAMAGED_IN_PIXELS_SINCE: u32 = 4;

        self.attach(buffer);

        if self.surface.version() >= DAMAGED_IN_PIXELS_SINCE {
            self.surface
                .damage_buffer(0, 0, buffer.size.width, buffer.size.height);
        } else {
            self.surface.damage(0, 0, i32::MAX, i32::MAX);
        }

        self.surface.commit();
    }

    pub fn show_changed(&self, buffer: &Buffer, changed: &[Rect]) {
        const DAMAGED_IN_PIXELS_SINCE: u32 = 4;

        if self.surface.version() < DAMAGED_IN_PIXELS_SINCE {
            self.show(buffer);
            return;
        }

        self.attach(buffer);

        if changed.is_empty() {
            self.surface.damage_buffer(0, 0, 0, 0);
        }

        for Rect { origin, size } in changed {
            self.surface
                .damage_buffer(origin.x, origin.y, size.width, size.height);
        }

        self.surface.commit();
    }

    fn attach(&self, buffer: &Buffer) {
        if let Some(painted) = &self.painted {
            painted.describes(buffer.light);
        }

        self.surface.attach(Some(&buffer.raw), 0, 0);
    }

    pub fn show_through(&self, presence: f32) {
        if let Some(veil) = &self.veil {
            veil.set_multiplier((f64::from(presence.clamp(0.0, 1.0)) * f64::from(u32::MAX)) as u32);
        }
    }

    pub fn ask_when_seen(&self, wants_the_time: bool) {
        self.surface.frame(&self.queue, ());

        if wants_the_time && let Some(presentation) = &self.presentation {
            presentation.feedback(&self.surface, &self.queue, ());
        }
    }

    fn region(&self) -> WlRegion {
        self.compositor.create_region(&self.queue, ())
    }
}

fn rounded_rects(
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    radius: u32,
) -> Vec<(i32, i32, i32, i32)> {
    if width <= 0 || height <= 0 {
        return Vec::new();
    }

    let radius = (radius as i32).min(width / 2).min(height / 2);

    if radius <= 0 {
        return vec![(left, top, width, height)];
    }

    let mut rects = Vec::new();
    let r = f64::from(radius);

    for row in 0..radius {
        let dy = r - (f64::from(row) + 0.5);
        let dx = (r * r - dy * dy).max(0.0).sqrt();
        let inset = (r - dx).ceil() as i32;
        let span = width - 2 * inset;

        if span > 0 {
            rects.push((left + inset, top + row, span, 1));
            rects.push((left + inset, top + height - 1 - row, span, 1));
        }
    }

    let middle = height - 2 * radius;

    if middle > 0 {
        rects.push((left, top + radius, width, middle));
    }

    rects
}

#[cfg(test)]
mod tests {
    use super::rounded_rects;

    #[test]
    fn a_square_blur_region_is_one_rectangle_over_the_body() {
        assert_eq!(rounded_rects(24, 24, 800, 500, 0), [(24, 24, 800, 500)]);
    }

    #[test]
    fn a_rounded_blur_region_trims_the_corners_and_stays_within_the_body() {
        let rects = rounded_rects(24, 24, 200, 100, 12);

        assert!(rects.len() > 1);
        assert!(rects.iter().all(|&(x, y, w, h)| {
            x >= 24 && y >= 24 && w > 0 && h > 0 && x + w <= 224 && y + h <= 124
        }));

        let top = rects.iter().find(|&&(_, y, _, _)| y == 24).unwrap();
        let middle = rects.iter().find(|&&(_, y, _, _)| y == 36).unwrap();
        let bottom = rects.iter().find(|&&(_, y, _, h)| y + h == 124).unwrap();

        assert!(top.0 > 24 && top.2 < 200);
        assert_eq!(*middle, (24, 36, 200, 76));
        assert_eq!((bottom.0, bottom.2), (top.0, top.2));
    }

    #[test]
    fn a_blur_region_clamps_a_radius_larger_than_half_the_body() {
        let rects = rounded_rects(0, 0, 10, 10, 20);

        assert!(!rects.is_empty());
        assert!(rects.iter().all(|&(x, y, w, h)| {
            x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= 10 && y + h <= 10
        }));
    }
}
