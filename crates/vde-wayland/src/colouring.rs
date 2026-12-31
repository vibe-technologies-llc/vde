use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use vde_color::{Chromaticity, Primaries};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop, protocol::wl_surface::WlSurface,
};
use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_surface_feedback_v1::{self, WpColorManagementSurfaceFeedbackV1},
    wp_color_management_surface_v1::WpColorManagementSurfaceV1,
    wp_color_manager_v1::{self, Feature, Primaries as Named, RenderIntent, WpColorManagerV1},
    wp_image_description_creator_params_v1::WpImageDescriptionCreatorParamsV1,
    wp_image_description_info_v1::{self, WpImageDescriptionInfoV1},
    wp_image_description_v1::{self, WpImageDescriptionV1},
};

use crate::{buffer::Brightness, event::Event, hearing::Globals, state::State};

pub const LINEAR_LIGHT: Primaries = Primaries::BT2020;

const MILLIONTHS: f64 = 1e6;
const POWER_OF_ONE: u32 = 10_000;

#[derive(Clone, Copy, Debug)]
enum Curve {
    Named,
    PowerOfOne,
}

#[derive(Clone, Copy, Debug)]
enum Corners {
    Named,
    Numbers,
}

#[derive(Clone, Copy, Debug, Default)]
struct Offered {
    is_parametric: bool,
    curve: Option<Curve>,
    corners: Option<Corners>,
    has_a_target: bool,
    goes_past_white: bool,
}

#[derive(Debug)]
struct Bright {
    light: Brightness,
    linear: WpImageDescriptionV1,
}

#[derive(Debug)]
pub(crate) struct Painted {
    surface: WpColorManagementSurfaceV1,
    linear: OnceLock<WpImageDescriptionV1>,
    bright: Mutex<Option<Bright>>,
    described: Mutex<Option<Brightness>>,
}

#[derive(Debug)]
pub(crate) struct Colouring {
    manager: WpColorManagerV1,
    feedback: WpColorManagementSurfaceFeedbackV1,
    painted: Arc<Painted>,
    offered: Offered,
    linear: Option<WpImageDescriptionV1>,
    asked: u32,
    prefers_more: bool,
    prefers_light: Brightness,
    bright: Option<Bright>,
}

#[derive(Debug)]
pub(crate) enum Sought {
    Linear,
    Bright(Brightness),
    Preferred { asked: u32 },
}

#[derive(Debug, Default)]
struct Told {
    own: Option<Primaries>,
    target: Option<Primaries>,
    white_nits: Option<u32>,
    most_nits: Option<u32>,
}

#[derive(Debug)]
pub(crate) struct Telling {
    asked: u32,
    told: Mutex<Told>,
}

impl Painted {
    pub(crate) fn describes(&self, light: Option<Brightness>) {
        let bright = self.bright.lock();

        let bright = bright.as_ref().filter(|bright| light == Some(bright.light));
        let linear = bright
            .map(|bright| (bright.light, &bright.linear))
            .or_else(|| Some((Brightness::UP_TO_WHITE, self.linear.get()?)))
            .filter(|_| light.is_some());
        let now = linear.map(|(light, _)| light);

        if std::mem::replace(&mut *self.described.lock(), now) == now {
            return;
        }

        match linear {
            Some((_, linear)) => self
                .surface
                .set_image_description(linear, RenderIntent::Perceptual),

            None => self.surface.unset_image_description(),
        }
    }
}

impl Colouring {
    pub(crate) fn of(
        globals: &Globals,
        surface: &WlSurface,
        queue: &QueueHandle<State>,
    ) -> Option<Self> {
        let manager: WpColorManagerV1 = globals.bind(queue, 1..=3, ()).ok()?;
        let painted = Painted {
            surface: manager.get_surface(surface, queue, ()),
            linear: OnceLock::new(),
            bright: Mutex::default(),
            described: Mutex::default(),
        };

        Some(Self {
            feedback: manager.get_surface_feedback(surface, queue, ()),
            painted: Arc::new(painted),
            offered: Offered::default(),
            linear: None,
            asked: 0,
            prefers_more: false,
            prefers_light: Brightness::UP_TO_WHITE,
            bright: None,
            manager,
        })
    }

    pub(crate) fn painted(&self) -> Arc<Painted> {
        Arc::clone(&self.painted)
    }

    pub(crate) fn takes_linear_light(&self) -> bool {
        self.painted.linear.get().is_some()
    }

    pub(crate) fn shows_more_than_srgb(&self) -> bool {
        self.prefers_more && self.takes_linear_light()
    }

    pub(crate) fn light_shown(&self) -> Brightness {
        self.painted
            .bright
            .lock()
            .as_ref()
            .map_or(Brightness::UP_TO_WHITE, |bright| bright.light)
    }

    pub(crate) fn farewell(&self) {
        if let Some(linear) = self.painted.linear.get().or(self.linear.as_ref()) {
            linear.destroy();
        }

        for bright in [&self.bright, &*self.painted.bright.lock()]
            .into_iter()
            .flatten()
        {
            bright.linear.destroy();
        }

        self.painted.surface.destroy();
        self.feedback.destroy();
        self.manager.destroy();
    }

    fn can_be_linear(&self) -> Option<(Curve, Corners)> {
        let Offered {
            is_parametric,
            curve,
            corners,
            ..
        } = self.offered;

        curve.zip(corners).filter(|_| is_parametric)
    }

    fn makes_the_linear(&mut self, queue: &QueueHandle<State>) {
        self.linear = self.a_linear_one(Brightness::UP_TO_WHITE, Sought::Linear, queue);
        self.asks_what_is_preferred(queue);
    }

    fn a_linear_one(
        &self,
        light: Brightness,
        sought: Sought,
        queue: &QueueHandle<State>,
    ) -> Option<WpImageDescriptionV1> {
        const DARKEST: u32 = 2000;

        let (curve, corners) = self.can_be_linear()?;
        let creator = self.manager.create_parametric_creator(queue, ());

        match curve {
            Curve::Named => creator.set_tf_named(wp_color_manager_v1::TransferFunction::ExtLinear),
            Curve::PowerOfOne => creator.set_tf_power(POWER_OF_ONE),
        }

        match corners {
            Corners::Named => creator.set_primaries_named(Named::Bt2020),

            Corners::Numbers => {
                let [(r_x, r_y), (g_x, g_y), (b_x, b_y), (w_x, w_y)] = [
                    LINEAR_LIGHT.red,
                    LINEAR_LIGHT.green,
                    LINEAR_LIGHT.blue,
                    LINEAR_LIGHT.white,
                ]
                .map(|corner| (millionths(corner.x), millionths(corner.y)));

                creator.set_primaries(r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y);
            }
        }

        if light != Brightness::UP_TO_WHITE {
            creator.set_mastering_luminance(DARKEST, light.most_nits);
            creator.set_max_cll(light.most_nits);
        }

        Some(creator.create(queue, sought))
    }

    fn prefers_the_light(&mut self, light: Brightness, queue: &QueueHandle<State>) {
        let can_be_said = self.offered.has_a_target && self.offered.goes_past_white;

        let light = if can_be_said {
            light
        } else {
            Brightness::UP_TO_WHITE
        };

        if std::mem::replace(&mut self.prefers_light, light) == light {
            return;
        }

        if let Some(former) = self.bright.take() {
            former.linear.destroy();
        }

        if light == Brightness::UP_TO_WHITE {
            if let Some(former) = self.painted.bright.lock().take() {
                former.linear.destroy();
            }

            return;
        }

        self.bright = self
            .a_linear_one(light, Sought::Bright(light), queue)
            .map(|linear| Bright { light, linear });
    }

    fn is_bright_as_asked(&mut self, light: Brightness) {
        let Some(bright) = self.bright.take_if(|bright| bright.light == light) else {
            return;
        };

        if let Some(former) = self.painted.bright.lock().replace(bright) {
            former.linear.destroy();
        }
    }

    fn asks_what_is_preferred(&mut self, queue: &QueueHandle<State>) {
        if self.can_be_linear().is_none() {
            return;
        }

        self.asked += 1;

        let asked = self.asked;

        self.feedback
            .get_preferred_parametric(queue, Sought::Preferred { asked });
    }
}

fn millionths(value: f64) -> i32 {
    (value * MILLIONTHS).round() as i32
}

fn corners_told(told: [i32; 8]) -> Primaries {
    let corner = |at: usize| Chromaticity {
        x: f64::from(told[at]) / MILLIONTHS,
        y: f64::from(told[at + 1]) / MILLIONTHS,
    };

    Primaries {
        red: corner(0),
        green: corner(2),
        blue: corner(4),
        white: corner(6),
    }
}

impl State {
    fn is_recoloured(&mut self, change: impl FnOnce(&mut Colouring)) {
        let Some(colouring) = &mut self.colouring else {
            return;
        };
        let shows =
            |colouring: &Colouring| (colouring.shows_more_than_srgb(), colouring.light_shown());

        let before = shows(colouring);

        change(colouring);

        if shows(colouring) != before {
            self.events.push(Event::Recoloured);
        }
    }
}

impl Dispatch<WpColorManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WpColorManagerV1,
        event: wp_color_manager_v1::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let Some(colouring) = &mut state.colouring else {
            return;
        };
        let offered = &mut colouring.offered;

        match event {
            wp_color_manager_v1::Event::SupportedFeature {
                feature: WEnum::Value(feature),
            } => match feature {
                Feature::Parametric => offered.is_parametric = true,

                Feature::SetTfPower => {
                    offered.curve.get_or_insert(Curve::PowerOfOne);
                }

                Feature::SetPrimaries => {
                    offered.corners.get_or_insert(Corners::Numbers);
                }

                Feature::SetMasteringDisplayPrimaries => offered.has_a_target = true,
                Feature::ExtendedTargetVolume => offered.goes_past_white = true,

                _ => {}
            },

            wp_color_manager_v1::Event::SupportedTfNamed {
                tf: WEnum::Value(wp_color_manager_v1::TransferFunction::ExtLinear),
            } => offered.curve = Some(Curve::Named),

            wp_color_manager_v1::Event::SupportedPrimariesNamed {
                primaries: WEnum::Value(Named::Bt2020),
            } => offered.corners = Some(Corners::Named),

            wp_color_manager_v1::Event::Done => colouring.makes_the_linear(queue),
            _ => {}
        }
    }
}

impl Dispatch<WpColorManagementSurfaceFeedbackV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WpColorManagementSurfaceFeedbackV1,
        event: wp_color_management_surface_feedback_v1::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if matches!(
            event,
            wp_color_management_surface_feedback_v1::Event::PreferredChanged { .. }
                | wp_color_management_surface_feedback_v1::Event::PreferredChanged2 { .. }
        ) && let Some(colouring) = &mut state.colouring
        {
            colouring.asks_what_is_preferred(queue);
        }
    }
}

impl Dispatch<WpImageDescriptionV1, Sought> for State {
    fn event(
        state: &mut Self,
        described: &WpImageDescriptionV1,
        event: wp_image_description_v1::Event,
        sought: &Sought,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let is_ready = matches!(
            event,
            wp_image_description_v1::Event::Ready { .. }
                | wp_image_description_v1::Event::Ready2 { .. }
        );

        match *sought {
            Sought::Linear if is_ready => state.is_recoloured(|colouring| {
                if let Some(linear) = colouring.linear.take() {
                    let _ = colouring.painted.linear.set(linear);
                }
            }),

            Sought::Linear => {
                if let Some(colouring) = &mut state.colouring
                    && colouring.linear.take().is_some()
                {
                    described.destroy();
                }
            }

            Sought::Bright(light) if is_ready => {
                state.is_recoloured(|colouring| colouring.is_bright_as_asked(light));
            }

            Sought::Bright(light) => {
                if let Some(colouring) = &mut state.colouring
                    && let Some(refused) = colouring.bright.take_if(|bright| bright.light == light)
                {
                    refused.linear.destroy();
                }
            }

            Sought::Preferred { asked } if is_ready => {
                let telling = Telling {
                    asked,
                    told: Mutex::default(),
                };

                described.get_information(queue, telling);
                described.destroy();
            }

            Sought::Preferred { .. } => described.destroy(),
        }
    }
}

impl Dispatch<WpImageDescriptionInfoV1, Telling> for State {
    fn event(
        state: &mut Self,
        _: &WpImageDescriptionInfoV1,
        event: wp_image_description_info_v1::Event,
        telling: &Telling,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match event {
            wp_image_description_info_v1::Event::Primaries {
                r_x,
                r_y,
                g_x,
                g_y,
                b_x,
                b_y,
                w_x,
                w_y,
            } => {
                let corners = corners_told([r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y]);

                telling.told.lock().own = Some(corners);
            }

            wp_image_description_info_v1::Event::TargetPrimaries {
                r_x,
                r_y,
                g_x,
                g_y,
                b_x,
                b_y,
                w_x,
                w_y,
            } => {
                let corners = corners_told([r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y]);

                telling.told.lock().target = Some(corners);
            }

            wp_image_description_info_v1::Event::Luminances { reference_lum, .. } => {
                telling.told.lock().white_nits = Some(reference_lum);
            }

            wp_image_description_info_v1::Event::TargetLuminance { max_lum, .. } => {
                telling.told.lock().most_nits = Some(max_lum);
            }

            wp_image_description_info_v1::Event::Done => {
                let Told {
                    own,
                    target,
                    white_nits,
                    most_nits,
                } = std::mem::take(&mut *telling.told.lock());

                let prefers_more = target
                    .or(own)
                    .is_some_and(|corners| corners.reaches_past_srgb());
                let light = most_nits
                    .zip(white_nits)
                    .map_or(Brightness::UP_TO_WHITE, |(most, white)| {
                        Brightness::of_a_screen(most, white)
                    });

                state.is_recoloured(|colouring| {
                    if colouring.asked == telling.asked {
                        colouring.prefers_more = prefers_more;
                        colouring.prefers_the_light(light, queue);
                    }
                });
            }

            _ => {}
        }
    }
}

delegate_noop!(State: WpColorManagementSurfaceV1);
delegate_noop!(State: WpImageDescriptionCreatorParamsV1);
