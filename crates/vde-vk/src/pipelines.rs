use std::{ffi::CStr, io::Cursor, rc::Rc, sync::Arc, thread};

use ash::vk;
use vde_core::{Seen, Turn};

use crate::{
    device::{Depth, Device, Opened},
    error::{Op, Result},
    memory::LIGHT,
    painter::Pane,
    text::Worn,
};

pub(crate) const SEEN_BY_BOTH: vk::ShaderStageFlags = vk::ShaderStageFlags::from_raw(
    vk::ShaderStageFlags::VERTEX.as_raw() | vk::ShaderStageFlags::FRAGMENT.as_raw(),
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alpha {
    #[default]
    Electrical,
    Optical,
    Straight,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stored {
    pub alpha: Alpha,
    pub black: f32,
    pub stretch: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Yuv {
    pub rows: [[f32; 3]; 3],
    pub lifted: [f32; 3],
    pub colour_moved: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Paint {
    #[default]
    Flat,
    Edge {
        width: f32,
    },
    LitEdge {
        width: f32,
        brighter: f32,
        from: f32,
        reach: f32,
    },
    Satin {
        top: [f32; 3],
        from: f32,
        reach: f32,
    },
    Deep {
        top: [f32; 3],
        rim: [f32; 2],
        within: f32,
        below: f32,
        scale: f32,
    },
    Shade {
        reach: f32,
        corner: f32,
        is_of_the_window: bool,
    },
    Light {
        middle: f32,
        reach: f32,
        shown: f32,
        step: f32,
    },
    Wedge {
        inner: f32,
        outer: f32,
        start: f32,
        sweep: f32,
        edge: f32,
        dash: f32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    pub area: [f32; 4],
    pub colour: [f32; 4],
    pub corner: f32,
    pub paint: Paint,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cut {
    pub window: [f32; 4],
    pub corner: f32,
    pub is_see_through: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub window: [f32; 4],
    pub corner: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C, align(16))]
pub(crate) struct Laid {
    area: [f32; 4],
    colour: [f32; 4],
    across_and_down: [[f32; 2]; 2],
    origin: [f32; 2],
    corner: f32,
    round: f32,
}

impl Paint {
    pub const fn around_what_is_deep(scale: f32) -> f32 {
        const SHADOW_REACHES: f32 = 3.0;

        (SHADOW_REACHES * scale).ceil() + 1.0
    }
}

impl Stored {
    pub const AS_USUAL: Self = Self {
        alpha: Alpha::Electrical,
        black: 0.0,
        stretch: 1.0,
    };
}

const fn signed(share: f32) -> f32 {
    (share.clamp(-1.0, 1.0) * 127.0).round() + 127.0
}

const fn packed([first, second, third]: [f32; 3]) -> f32 {
    first + second * 256.0 + third * 65_536.0
}

impl Laid {
    pub const NOTHING: Self = Self {
        area: [0.0; 4],
        colour: [0.0; 4],
        across_and_down: [[0.0; 2]; 2],
        origin: [0.0; 2],
        corner: 0.0,
        round: 0.0,
    };

    pub const fn area(&self) -> [f32; 4] {
        self.area
    }

    #[inline]
    pub const fn written_at(&self, [across, down]: [i32; 2], worn: Worn) -> Self {
        let [x, y, width, height] = self.area;
        let (colour, behind) = match worn {
            Worn::AsWritten { opacity } => {
                let [red, green, blue, alpha] = self.colour;

                ([red, green, blue, alpha * opacity], self.corner)
            }

            Worn::Anew { colour, behind } => (colour, behind),
        };

        Self {
            area: [x + across as f32, y + down as f32, width, height],
            colour,
            corner: behind,
            ..*self
        }
    }

    #[inline]
    pub const fn within(self, round: usize) -> Self {
        Self {
            round: round as f32,
            ..self
        }
    }

    pub const fn round(round: &Round) -> Self {
        Self {
            area: round.window,
            colour: [0.0, 0.0, 0.0, round.opacity],
            across_and_down: [[0.0; 2]; 2],
            origin: [0.0; 2],
            corner: round.corner,
            round: 0.0,
        }
    }

    pub const fn quad(quad: &Quad) -> Self {
        let (kind, extra, corner, made) = match quad.paint {
            Paint::Flat => (0.0, 0.0, quad.corner, [[0.0; 2]; 2]),
            Paint::Edge { width } => (1.0, 0.0, quad.corner, [[width, 0.0], [0.0; 2]]),
            Paint::LitEdge {
                width,
                brighter,
                from,
                reach,
            } => (1.0, 0.0, quad.corner, [[width, brighter], [from, reach]]),
            Paint::Satin {
                top: [red, green, blue],
                from,
                reach,
            } => (5.0, from, quad.corner, [[red, green], [blue, reach]]),
            Paint::Deep {
                top: [red, green, blue],
                rim: [rim_above, rim_below],
                within,
                below,
                scale,
            } => (
                6.0,
                packed([
                    signed(below),
                    (scale * 32.0).round().clamp(1.0, 255.0),
                    Paint::around_what_is_deep(scale).clamp(0.0, 255.0),
                ]),
                quad.corner,
                [
                    [red, green],
                    [
                        blue,
                        packed([signed(rim_above), signed(rim_below), signed(within)]),
                    ],
                ],
            ),
            Paint::Shade {
                reach,
                corner,
                is_of_the_window,
            } => (
                2.0,
                0.0,
                quad.corner,
                [
                    [reach, corner],
                    [if is_of_the_window { 1.0 } else { 0.0 }, 0.0],
                ],
            ),
            Paint::Light {
                middle,
                reach,
                shown,
                step,
            } => (3.0, 0.0, quad.corner, [[middle, reach], [shown, step]]),
            Paint::Wedge {
                inner,
                outer,
                start,
                sweep,
                edge,
                dash,
            } => (4.0, edge, dash, [[inner, outer], [start, sweep]]),
        };

        Self {
            area: quad.area,
            colour: quad.colour,
            across_and_down: made,
            origin: [kind, extra],
            corner,
            round: 0.0,
        }
    }

    pub const fn colours(colours: &Colours) -> Self {
        let [[a, b, c], [d, e, f], [g, h, i]] = colours.rows;
        let (signal, parameter) = match colours.signal {
            Signal::Srgb => (0.0, 0.0),
            Signal::Gamma(gamma) => (1.0, gamma),
            Signal::Pq => (2.0, 0.0),
            Signal::Linear => (3.0, 0.0),
            Signal::Hlg => (4.0, 0.0),
            Signal::Parametric(_) => (5.0, 0.0),
            Signal::Table(_) => (6.0, 0.0),
        };
        let [from, to] = match colours.rolls_off {
            Some(ends) => ends,
            None => [0.0; 2],
        };

        Self {
            area: [a, b, c, signal],
            colour: [d, e, f, parameter],
            across_and_down: [[g, h], [i, from]],
            origin: [to, 0.0],
            corner: 0.0,
            round: 0.0,
        }
    }

    pub const fn parametric(curve: &Parametric) -> Self {
        Self {
            area: [curve.gamma, curve.scale, curve.offset, curve.slope],
            colour: [curve.from, curve.above, curve.below, 0.0],
            across_and_down: [[0.0; 2]; 2],
            origin: [0.0; 2],
            corner: 0.0,
            round: 0.0,
        }
    }

    pub fn packed(points: impl Iterator<Item = u16>) -> Vec<Self> {
        let points: Vec<f32> = points
            .map(|point| f32::from(point) / f32::from(u16::MAX))
            .collect();

        points
            .chunks(16)
            .map(|chunk| {
                let mut words = [0.0; 16];

                words[..chunk.len()].copy_from_slice(chunk);
                Self::words(words)
            })
            .collect()
    }

    pub const fn of_a_rim(rimmed: Rimmed) -> Self {
        let Rimmed {
            area,
            corner,
            line,
            colour: [red, green, blue],
        } = rimmed;

        Self {
            area,
            colour: [red, green, blue, line],
            across_and_down: [[0.0; 2]; 2],
            origin: [0.0; 2],
            corner,
            round: 0.0,
        }
    }

    const fn words(words: [f32; 16]) -> Self {
        Self {
            area: [words[0], words[1], words[2], words[3]],
            colour: [words[4], words[5], words[6], words[7]],
            across_and_down: [[words[8], words[9]], [words[10], words[11]]],
            origin: [words[12], words[13]],
            corner: words[14],
            round: words[15],
        }
    }

    pub const fn blurred(
        area: [f32; 4],
        along: [f32; 2],
        (spread, reach): (f32, f32),
        [from, to]: [[f32; 2]; 2],
    ) -> Self {
        Self {
            area,
            colour: [along[0], along[1], spread, reach],
            across_and_down: [to, [0.0; 2]],
            origin: from,
            corner: 0.0,
            round: 0.0,
        }
    }

    pub const fn pane(pane: &Pane, seen: Seen, [right, bottom]: [f32; 2]) -> Self {
        Self {
            area: pane.area,
            colour: [pane.grain, right, bottom, pane.opacity],
            across_and_down: [seen.across, seen.down],
            origin: seen.origin,
            corner: 0.0,
            round: 0.0,
        }
    }

    pub const fn told_of_a_pane(pane: &Pane) -> Self {
        let [x, y, width, height] = pane.around;

        Self {
            area: pane.area,
            colour: [pane.grain, pane.spread, 0.0, pane.opacity],
            across_and_down: [[x, y], [width, height]],
            origin: [0.0; 2],
            corner: 0.0,
            round: 0.0,
        }
    }

    pub const fn yuv(yuv: &Yuv) -> Self {
        let [[a, b, c], [d, e, f], [g, h, i]] = yuv.rows;
        let [luma, blue, red] = yuv.lifted;

        Self {
            area: [a, b, c, luma],
            colour: [d, e, f, blue],
            across_and_down: [[g, h], [i, red]],
            origin: yuv.colour_moved,
            corner: 0.0,
            round: 0.0,
        }
    }

    pub const fn picture_in_yuv(
        area: [f32; 4],
        seen: Seen,
        opacity: f32,
        written: usize,
        colours: usize,
    ) -> Self {
        Self {
            colour: [written as f32, 0.0, 0.0, opacity],
            ..Self::picture(area, seen, opacity, Stored::AS_USUAL, colours)
        }
    }

    #[inline]
    pub const fn letter(area: [f32; 4], seen: Seen, colour: [f32; 4], behind: f32) -> Self {
        Self {
            colour,
            corner: behind,
            ..Self::picture(area, seen, 1.0, Stored::AS_USUAL, 0)
        }
    }

    pub const fn picture(
        area: [f32; 4],
        seen: Seen,
        opacity: f32,
        stored: Stored,
        colours: usize,
    ) -> Self {
        let alpha = match stored.alpha {
            Alpha::Electrical => 0.0,
            Alpha::Optical => 1.0,
            Alpha::Straight => 2.0,
        };

        Self {
            area,
            colour: [alpha, stored.black, stored.stretch, opacity],
            across_and_down: [seen.across, seen.down],
            origin: seen.origin,
            corner: colours as f32,
            round: 0.0,
        }
    }
}

pub const ENCODING_POINTS: usize = 256;

const NOT_WITHIN_A_PART: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    Srgb,
    Gamma(f32),
    Pq { white_nits: f32 },
    Linear,
    Table(Arc<[[u16; ENCODING_POINTS]; 3]>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rimmed {
    pub area: [f32; 4],
    pub corner: f32,
    pub line: f32,
    pub colour: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub enlarges: f32,
    pub from: [f32; 2],
    pub within: Option<Rimmed>,
    pub turns_light_to_dark: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightKept {
    InTheWorkingSpace,
    InThePlainCorners,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Correction {
    pub light: LightKept,
    pub rows: [[f32; 3]; 3],
    pub curve: Curve,
    pub glass: Option<Glass>,
}

pub const TABLE_POINTS: usize = 33;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parametric {
    pub gamma: f32,
    pub scale: f32,
    pub offset: f32,
    pub slope: f32,
    pub from: f32,
    pub above: f32,
    pub below: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    Srgb,
    Gamma(f32),
    Linear,
    Pq,
    Hlg,
    Parametric([Parametric; 3]),
    Table([[u16; TABLE_POINTS]; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub rows: [[f32; 3]; 3],
    pub signal: Signal,
    pub rolls_off: Option<[f32; 2]>,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Look {
    rows: [[f32; 4]; 3],
    size: [f32; 2],
    curve: u32,
    parameter: f32,
    window: [f32; 4],
    window_corner: f32,
    is_see_through: u32,
    turn: u32,
    enlarged: f32,
    enlarged_from: [f32; 2],
    keeps_plain_light: u32,
    glass_at: u32,
    turns_dark: u32,
}

impl Look {
    pub const fn new(
        extent: vk::Extent2D,
        correction: &Correction,
        cut: &Cut,
        turn: Turn,
        (table_at, glass_at): (usize, usize),
    ) -> Self {
        let [[a, b, c], [d, e, f], [g, h, i]] = correction.rows;
        let (curve, parameter) = match &correction.curve {
            Curve::Srgb => (0, 0.0),
            Curve::Gamma(gamma) => (1, *gamma),
            Curve::Pq { white_nits } => (2, *white_nits),
            Curve::Linear => (3, 0.0),
            Curve::Table(_) => (4, table_at as f32),
        };

        let (enlarged, enlarged_from, glass_at, turns_dark) = match correction.glass {
            Some(Glass {
                enlarges,
                from,
                within,
                turns_light_to_dark,
            }) => (
                enlarges,
                from,
                if within.is_some() {
                    glass_at as u32
                } else {
                    NOT_WITHIN_A_PART
                },
                turns_light_to_dark as u32,
            ),
            None => (1.0, [0.0, 0.0], NOT_WITHIN_A_PART, 0),
        };

        Self {
            rows: [[a, b, c, 0.0], [d, e, f, 0.0], [g, h, i, 0.0]],
            size: [extent.width as f32, extent.height as f32],
            curve,
            parameter,
            window: cut.window,
            window_corner: cut.corner,
            is_see_through: cut.is_see_through as u32,
            turn: match turn {
                Turn::Upright => 0,
                Turn::Quarter => 1,
                Turn::Half => 2,
                Turn::ThreeQuarters => 3,
            },
            enlarged,
            enlarged_from,
            keeps_plain_light: matches!(correction.light, LightKept::InThePlainCorners) as u32,
            glass_at,
            turns_dark,
        }
    }

    pub const fn bytes(&self) -> &[u8; size_of::<Self>()] {
        unsafe { &*std::ptr::from_ref(self).cast() }
    }
}

pub struct Pipelines {
    pub(crate) opened: Rc<Opened>,
    pub(crate) set_layout: vk::DescriptorSetLayout,
    pub(crate) picture_layout: vk::DescriptorSetLayout,
    pub(crate) sampler: vk::Sampler,
    pub(crate) layout: vk::PipelineLayout,
    pub(crate) quads: vk::Pipeline,
    pub(crate) picture: vk::Pipeline,
    pub(crate) told_picture: vk::Pipeline,
    pub(crate) panes: vk::Pipeline,
    pub(crate) yuv: vk::Pipeline,
    pub(crate) letters: vk::Pipeline,
    pub(crate) blurs: vk::Pipeline,
    pub(crate) screen: vk::Pipeline,
    pub(crate) deep_screen: vk::Pipeline,
    pub(crate) half_screen: vk::Pipeline,
}

impl Pipelines {
    pub fn new(device: &Device) -> Result<Rc<Self>> {
        let mut pipelines = Self {
            opened: Rc::clone(&device.opened),
            set_layout: vk::DescriptorSetLayout::null(),
            picture_layout: vk::DescriptorSetLayout::null(),
            sampler: vk::Sampler::null(),
            layout: vk::PipelineLayout::null(),
            quads: vk::Pipeline::null(),
            picture: vk::Pipeline::null(),
            told_picture: vk::Pipeline::null(),
            panes: vk::Pipeline::null(),
            yuv: vk::Pipeline::null(),
            letters: vk::Pipeline::null(),
            blurs: vk::Pipeline::null(),
            screen: vk::Pipeline::null(),
            deep_screen: vk::Pipeline::null(),
            half_screen: vk::Pipeline::null(),
        };

        pipelines
            .build()
            .map_err(Op::CreatingThePipelines.failed())?;

        Ok(Rc::new(pipelines))
    }

    fn build(&mut self) -> ash::prelude::VkResult<()> {
        const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen.spv"));

        let seen_by = |stages, binding, kind| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(kind)
                .descriptor_count(1)
                .stage_flags(stages)
        };
        let binding = |at, kind| seen_by(SEEN_BY_BOTH, at, kind);
        let bindings = [
            binding(0, vk::DescriptorType::STORAGE_BUFFER),
            binding(1, vk::DescriptorType::SAMPLED_IMAGE),
        ];
        let set = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let raw = &self.opened.raw;

        self.set_layout = unsafe { raw.create_descriptor_set_layout(&set, None) }?;

        let pictures = [0, 1].map(|at| {
            seen_by(
                SEEN_BY_BOTH | vk::ShaderStageFlags::COMPUTE,
                at,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            )
        });
        let picture = vk::DescriptorSetLayoutCreateInfo::default().bindings(&pictures);

        self.picture_layout = unsafe { raw.create_descriptor_set_layout(&picture, None) }?;

        let sampler = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);

        self.sampler = unsafe { raw.create_sampler(&sampler, None) }?;

        let sets = [self.set_layout, self.picture_layout];
        let constants = [vk::PushConstantRange {
            stage_flags: SEEN_BY_BOTH,
            offset: 0,
            size: size_of::<Look>() as u32,
        }];

        let laid_out = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&sets)
            .push_constant_ranges(&constants);

        self.layout = unsafe { raw.create_pipeline_layout(&laid_out, None) }?;

        let code = ash::util::read_spv(&mut Cursor::new(SPIRV))
            .map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
        let module = unsafe {
            raw.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)
        }?;

        let laid_over = vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let replaced = vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA);

        let placed_by = |corner, pixel, blended| {
            built((raw, self.layout), module, [corner, pixel], LIGHT, blended)
        };
        let of_quads = |pixel, blended| placed_by(c"quad_corner", pixel, blended);
        let of_a_screen = |depth: Depth, pixel| {
            built(
                (raw, self.layout),
                module,
                [c"screen_corner", pixel],
                depth.format(),
                replaced,
            )
        };

        let [
            picture,
            told_picture,
            yuv,
            quads,
            letters,
            blurs,
            panes,
            screen,
            deep_screen,
            half_screen,
        ] = thread::scope(|scope| {
            let of_pictures = [c"picture_pixel", c"told_picture_pixel", c"yuv_pixel"]
                .map(|pixel| scope.spawn(move || of_quads(pixel, laid_over)));

            let others = [
                placed_by(c"shape_corner", c"quad_pixel", laid_over),
                of_quads(c"letter_pixel", laid_over),
                of_quads(c"blurred_pixel", replaced),
                of_quads(c"pane_pixel", laid_over),
            ];
            let screens = [
                of_a_screen(Depth::Eight, c"screen_pixel"),
                of_a_screen(Depth::Ten, c"deep_screen_pixel"),
                of_a_screen(Depth::Half, c"half_screen_pixel"),
            ];

            let [picture, told_picture, yuv] =
                of_pictures.map(|built| built.join().unwrap_or(Err(vk::Result::ERROR_UNKNOWN)));
            let [quads, letters, blurs, panes] = others;
            let [screen, deep_screen, half_screen] = screens;

            [
                picture,
                told_picture,
                yuv,
                quads,
                letters,
                blurs,
                panes,
                screen,
                deep_screen,
                half_screen,
            ]
        });

        unsafe { raw.destroy_shader_module(module, None) };

        self.quads = quads.unwrap_or_default();
        self.picture = picture.unwrap_or_default();
        self.told_picture = told_picture.unwrap_or_default();
        self.yuv = yuv.unwrap_or_default();
        self.letters = letters.unwrap_or_default();
        self.blurs = blurs.unwrap_or_default();
        self.panes = panes.unwrap_or_default();
        self.screen = screen.unwrap_or_default();
        self.deep_screen = deep_screen.unwrap_or_default();
        self.half_screen = half_screen.unwrap_or_default();

        quads
            .and(picture)
            .and(told_picture)
            .and(yuv)
            .and(letters)
            .and(blurs)
            .and(panes)
            .and(screen)
            .and(deep_screen)
            .and(half_screen)
            .map(drop)
    }
}

impl Drop for Pipelines {
    fn drop(&mut self) {
        let raw = &self.opened.raw;

        unsafe {
            raw.destroy_pipeline(self.quads, None);
            raw.destroy_pipeline(self.picture, None);
            raw.destroy_pipeline(self.told_picture, None);
            raw.destroy_pipeline(self.yuv, None);
            raw.destroy_pipeline(self.letters, None);
            raw.destroy_pipeline(self.blurs, None);
            raw.destroy_pipeline(self.panes, None);
            raw.destroy_pipeline(self.screen, None);
            raw.destroy_pipeline(self.deep_screen, None);
            raw.destroy_pipeline(self.half_screen, None);
            raw.destroy_pipeline_layout(self.layout, None);
            raw.destroy_sampler(self.sampler, None);
            raw.destroy_descriptor_set_layout(self.picture_layout, None);
            raw.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

fn built(
    (raw, layout): (&ash::Device, vk::PipelineLayout),
    module: vk::ShaderModule,
    [vertex, fragment]: [&CStr; 2],
    format: vk::Format,
    blended: vk::PipelineColorBlendAttachmentState,
) -> ash::prelude::VkResult<vk::Pipeline> {
    let stage = |stage, name| {
        vk::PipelineShaderStageCreateInfo::default()
            .stage(stage)
            .module(module)
            .name(name)
    };
    let stages = [
        stage(vk::ShaderStageFlags::VERTEX, vertex),
        stage(vk::ShaderStageFlags::FRAGMENT, fragment),
    ];
    let vertices = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .line_width(1.0);
    let samples = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let blended = [blended];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blended);
    let dynamic = vk::PipelineDynamicStateCreateInfo::default()
        .dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
    let formats = [format];
    let mut rendering =
        vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);

    let asked = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertices)
        .input_assembly_state(&assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&samples)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering);

    unsafe { raw.create_graphics_pipelines(vk::PipelineCache::null(), &[asked], None) }
        .map(|built| built[0])
        .map_err(|(_, error)| error)
}
