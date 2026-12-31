use std::time::Instant;

use rustix::fs::{MemfdFlags, memfd_create};
use vde_color::Primaries;
use vde_core::{DmaBuf, PlaneLayout, Size};
use wayland_protocols::wp::{
    color_management::v1::server::{
        wp_color_management_surface_feedback_v1::{self, WpColorManagementSurfaceFeedbackV1},
        wp_color_management_surface_v1::{self, WpColorManagementSurfaceV1},
        wp_color_manager_v1::{
            self, Feature, Primaries as Named, RenderIntent, TransferFunction, WpColorManagerV1,
        },
        wp_image_description_creator_params_v1::{self, WpImageDescriptionCreatorParamsV1},
        wp_image_description_info_v1::{self, WpImageDescriptionInfoV1},
        wp_image_description_v1::{self, WpImageDescriptionV1},
    },
    linux_dmabuf::zv1::server::{
        zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_feedback_v1::{self, ZwpLinuxDmabufFeedbackV1},
        zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
    },
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, WEnum,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_surface,
    },
};

use super::{Desk, Server};
use crate::{Brightness, Buffer, Event, Opening, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Said {
    Attached,
    Described,
    Undescribed,
    Committed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offers {
    ByName,
    WithATarget,
    ByNumbers,
    WithoutParametric,
}

#[derive(Debug, PartialEq, Eq)]
enum Asked {
    CurveByName,
    CurveByPower(u32),
    CornersByName,
    CornersByNumbers([i32; 8]),
    MasteredUpTo(u32),
    Brightest(u32),
}

#[derive(Debug, Default)]
pub(super) struct Painting {
    offers: Option<Offers>,
    prefers: Option<Primaries>,
    nits: Option<(u32, u32)>,
    said: Vec<Said>,
    asked: Vec<Asked>,
    feedbacks: Vec<WpColorManagementSurfaceFeedbackV1>,
    unanswered: Vec<(WpImageDescriptionInfoV1, Primaries)>,
    number: u32,
}

impl Painting {
    pub(super) fn hears(&mut self, request: &wl_surface::Request) {
        match request {
            wl_surface::Request::Attach { .. } => self.said.push(Said::Attached),
            wl_surface::Request::Commit => self.said.push(Said::Committed),
            _ => {}
        }
    }

    pub(super) fn answers(&mut self) {
        let millionths = |value: f64| (value * 1e6).round() as i32;

        for (information, corners) in self.unanswered.drain(..) {
            let [(r_x, r_y), (g_x, g_y), (b_x, b_y), (w_x, w_y)] =
                [corners.red, corners.green, corners.blue, corners.white]
                    .map(|corner| (millionths(corner.x), millionths(corner.y)));

            information.primaries(r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y);
            information.target_primaries(r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y);

            if let Some((most, white)) = self.nits {
                information.luminances(50, 10_000, white);
                information.target_luminance(50, most);
            }

            information.done();
        }
    }

    fn is_ready(&mut self, described: &WpImageDescriptionV1) {
        self.number += 1;
        described.ready2(0, self.number);
    }

    fn prefers_anew(&mut self, corners: Primaries) {
        self.prefers = Some(corners);
        self.number += 1;

        for feedback in &self.feedbacks {
            feedback.preferred_changed2(0, self.number);
        }
    }
}

impl GlobalDispatch<WpColorManagerV1, ()> for Server {
    fn bind(
        server: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WpColorManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        let manager = data.init(new, ());
        let Some(offers) = server.painting.offers else {
            return;
        };

        manager.supported_intent(RenderIntent::Perceptual);
        manager.supported_tf_named(TransferFunction::Gamma22);

        match offers {
            Offers::ByName | Offers::WithATarget | Offers::WithoutParametric => {
                if offers != Offers::WithoutParametric {
                    manager.supported_feature(Feature::Parametric);
                }

                if offers == Offers::WithATarget {
                    manager.supported_feature(Feature::SetMasteringDisplayPrimaries);
                    manager.supported_feature(Feature::ExtendedTargetVolume);
                }

                manager.supported_tf_named(TransferFunction::ExtLinear);
                manager.supported_primaries_named(Named::Bt2020);
            }

            Offers::ByNumbers => {
                manager.supported_feature(Feature::Parametric);
                manager.supported_feature(Feature::SetTfPower);
                manager.supported_feature(Feature::SetPrimaries);
            }
        }

        manager.done();
    }
}

impl Dispatch<WpColorManagerV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WpColorManagerV1,
        request: wp_color_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wp_color_manager_v1::Request::GetSurface { id, .. } => {
                data.init(id, ());
            }

            wp_color_manager_v1::Request::GetSurfaceFeedback { id, .. } => {
                server.painting.feedbacks.push(data.init(id, ()));
            }

            wp_color_manager_v1::Request::CreateParametricCreator { obj } => {
                data.init(obj, ());
            }

            _ => {}
        }
    }
}

impl Dispatch<WpColorManagementSurfaceV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WpColorManagementSurfaceV1,
        request: wp_color_management_surface_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            wp_color_management_surface_v1::Request::SetImageDescription { .. } => {
                server.painting.said.push(Said::Described);
            }

            wp_color_management_surface_v1::Request::UnsetImageDescription => {
                server.painting.said.push(Said::Undescribed);
            }

            _ => {}
        }
    }
}

impl Dispatch<WpColorManagementSurfaceFeedbackV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WpColorManagementSurfaceFeedbackV1,
        request: wp_color_management_surface_feedback_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wp_color_management_surface_feedback_v1::Request::GetPreferredParametric {
            image_description,
        } = request
        {
            let described = data.init(image_description, server.painting.prefers);

            server.painting.is_ready(&described);
        }
    }
}

impl Dispatch<WpImageDescriptionCreatorParamsV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WpImageDescriptionCreatorParamsV1,
        request: wp_image_description_creator_params_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        use wp_image_description_creator_params_v1::Request;

        match request {
            Request::SetTfNamed {
                tf: WEnum::Value(TransferFunction::ExtLinear),
            } => server.painting.asked.push(Asked::CurveByName),

            Request::SetTfPower { eexp } => server.painting.asked.push(Asked::CurveByPower(eexp)),

            Request::SetPrimariesNamed {
                primaries: WEnum::Value(Named::Bt2020),
            } => server.painting.asked.push(Asked::CornersByName),

            Request::SetPrimaries {
                r_x,
                r_y,
                g_x,
                g_y,
                b_x,
                b_y,
                w_x,
                w_y,
            } => server.painting.asked.push(Asked::CornersByNumbers([
                r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y,
            ])),

            Request::SetMasteringLuminance { max_lum, .. } => {
                server.painting.asked.push(Asked::MasteredUpTo(max_lum));
            }

            Request::SetMaxCll { max_cll } => {
                server.painting.asked.push(Asked::Brightest(max_cll));
            }

            Request::Create { image_description } => {
                let described = data.init(image_description, None);

                server.painting.is_ready(&described);
            }

            _ => {}
        }
    }
}

impl Dispatch<WpImageDescriptionV1, Option<Primaries>> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &WpImageDescriptionV1,
        request: wp_image_description_v1::Request,
        corners: &Option<Primaries>,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let wp_image_description_v1::Request::GetInformation { information } = request else {
            return;
        };
        let information = data.init(information, ());

        if let Some(corners) = corners {
            server.painting.unanswered.push((information, *corners));
        }
    }
}

impl Dispatch<WpImageDescriptionInfoV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpImageDescriptionInfoV1,
        _: wp_image_description_info_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<ZwpLinuxDmabufV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpLinuxDmabufV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpLinuxDmabufV1,
        request: zwp_linux_dmabuf_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwp_linux_dmabuf_v1::Request::CreateParams { params_id } => {
                data.init(params_id, ());
            }

            zwp_linux_dmabuf_v1::Request::GetDefaultFeedback { id } => {
                data.init(id, ());
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpLinuxDmabufFeedbackV1,
        _: zwp_linux_dmabuf_feedback_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpLinuxBufferParamsV1,
        request: zwp_linux_buffer_params_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_linux_buffer_params_v1::Request::CreateImmed { buffer_id, .. } = request {
            data.init(buffer_id, ());
        }
    }
}

impl Dispatch<WlBuffer, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

fn opened(offers: Offers, prefers: Primaries) -> (Desk, Window, Vec<Event>) {
    let (desk, wire) = Desk::new();

    desk.on(move |server| {
        server.painting.offers = Some(offers);
        server.painting.prefers = Some(prefers);
    });

    let mut window = Window::open(&wire, Opening::default()).unwrap();

    let heard = heard(&mut window);

    desk.on(|server| server.painting.said.clear());
    (desk, window, heard)
}

fn heard(window: &mut Window) -> Vec<Event> {
    const ROUND_TRIPS: usize = 4;

    (0..ROUND_TRIPS)
        .flat_map(|_| {
            window.queue.catch_up(&mut window.state).unwrap();
            window.wait(Some(Instant::now())).unwrap()
        })
        .collect()
}

fn buffer(window: &mut Window) -> Buffer {
    let drawn = DmaBuf {
        memory: memfd_create("a buffer", MemfdFlags::CLOEXEC).unwrap(),
        memory_of_colour: None,
        size: Size {
            width: 4,
            height: 4,
        },
        format: DmaBuf::ARGB8888,
        modifier: 0,
        planes: vec![PlaneLayout {
            offset: 0,
            stride: 16,
        }],
    };

    window.buffer(&drawn).unwrap()
}

fn said(desk: &Desk, window: &mut Window) -> Vec<Said> {
    window.queue.catch_up(&mut window.state).unwrap();

    desk.on(|server| std::mem::take(&mut server.painting.said))
}

#[test]
fn a_picture_and_what_describes_it_go_there_and_back_in_one_commit_each() {
    use Said::{Attached, Committed, Described, Undescribed};

    let (desk, mut window, heard) = opened(Offers::ByName, Primaries::DISPLAY_P3);

    assert!(window.shows_more_than_srgb());
    assert!(heard.contains(&Event::Recoloured));

    let plain = buffer(&mut window);
    let linear = buffer(&mut window).in_linear_light(Brightness::UP_TO_WHITE);
    let canvas = window.canvas();

    canvas.show(&plain);

    assert_eq!(said(&desk, &mut window), [Attached, Committed]);

    canvas.show(&linear);
    canvas.show_changed(&linear, &[]);

    assert_eq!(
        said(&desk, &mut window),
        [Described, Attached, Committed, Attached, Committed]
    );

    canvas.show_changed(&plain, &[]);
    canvas.show(&plain);

    assert_eq!(
        said(&desk, &mut window),
        [Undescribed, Attached, Committed, Attached, Committed]
    );
    assert_eq!(
        desk.on(|server| std::mem::take(&mut server.painting.asked)),
        [Asked::CurveByName, Asked::CornersByName]
    );
}

#[test]
fn a_move_to_a_screen_of_srgb_and_back_is_told_each_time_it_changes_something() {
    let (desk, mut window, _) = opened(Offers::ByName, Primaries::DISPLAY_P3);

    desk.on(|server| server.painting.prefers_anew(Primaries::BT709));

    let moved_away = heard(&mut window);

    assert!(!window.shows_more_than_srgb());
    assert_eq!(moved_away, [Event::Recoloured]);

    desk.on(|server| server.painting.prefers_anew(Primaries::BT709));

    assert_eq!(heard(&mut window), []);

    desk.on(|server| server.painting.prefers_anew(Primaries::BT2020));

    assert_eq!(heard(&mut window), [Event::Recoloured]);
    assert!(window.shows_more_than_srgb());
}

#[test]
fn a_screen_brighter_than_white_is_told_how_bright_a_window_gets_and_only_where_it_can_be() {
    use Said::{Attached, Committed, Described};

    let hdr = |offers| {
        let (desk, mut window, _) = opened(offers, Primaries::DISPLAY_P3);

        desk.on(|server| {
            server.painting.asked.clear();
            server.painting.nits = Some((600, 200));
            server.painting.prefers_anew(Primaries::DISPLAY_P3);
        });

        let told = heard(&mut window);

        (desk, window, told)
    };

    let (desk, mut window, told) = hdr(Offers::WithATarget);
    let light = window.light_shown();

    assert_eq!(told, [Event::Recoloured]);
    assert!((light.times_white() - 3.0).abs() < 1e-9);
    assert_eq!(
        desk.on(|server| std::mem::take(&mut server.painting.asked)),
        [
            Asked::CurveByName,
            Asked::CornersByName,
            Asked::MasteredUpTo(240),
            Asked::Brightest(240),
        ]
    );

    let bright = buffer(&mut window).in_linear_light(light);
    let former = buffer(&mut window).in_linear_light(Brightness::UP_TO_WHITE);

    window.canvas().show(&bright);
    window.canvas().show(&bright);
    window.canvas().show(&former);

    assert_eq!(
        said(&desk, &mut window),
        [
            Described, Attached, Committed, Attached, Committed, Described, Attached, Committed,
        ]
    );

    desk.on(|server| {
        server.painting.nits = Some((80, 80));
        server.painting.prefers_anew(Primaries::DISPLAY_P3);
    });

    assert_eq!(heard(&mut window), [Event::Recoloured]);
    assert_eq!(window.light_shown(), Brightness::UP_TO_WHITE);

    let (_, window, told) = hdr(Offers::ByName);

    assert_eq!(told, []);
    assert_eq!(window.light_shown(), Brightness::UP_TO_WHITE);
}

#[test]
fn a_curve_of_power_one_and_corners_in_numbers_will_do_where_neither_has_a_name() {
    let (desk, window, _) = opened(Offers::ByNumbers, Primaries::DISPLAY_P3);

    let asked = desk.on(|server| std::mem::take(&mut server.painting.asked));

    assert!(window.shows_more_than_srgb());
    assert_eq!(
        asked,
        [
            Asked::CurveByPower(10_000),
            Asked::CornersByNumbers([
                708_000, 292_000, 170_000, 797_000, 131_000, 46_000, 312_700, 329_000,
            ]),
        ]
    );
}

#[test]
fn without_parametric_descriptions_a_surface_is_never_described() {
    let (desk, mut window, heard) = opened(Offers::WithoutParametric, Primaries::DISPLAY_P3);
    let linear = buffer(&mut window).in_linear_light(Brightness::UP_TO_WHITE);

    window.canvas().show(&linear);

    assert!(!window.shows_more_than_srgb());
    assert!(!heard.contains(&Event::Recoloured));
    assert_eq!(said(&desk, &mut window), [Said::Attached, Said::Committed]);
}
