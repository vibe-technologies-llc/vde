use std::{
    iter,
    rc::Rc,
    slice,
    time::{Duration, Instant},
};

use ash::vk;
use vde_core::{DmaBuf, Seen, Size};

use super::{Gauge, Gauging, MeasuredCurve, Written};
use crate::{
    Adapter, Alpha, Correction, Curve, Cut, Depth, Device, Extension, Half, Instance, LightKept,
    Onto, Painter, Pipelines, Priority, Stored, Stroke, Texture,
};

const WARMING: Duration = Duration::from_millis(500);
const PASSES: usize = 500;
const STEPS_NOISE_FILLS: usize = 16;
const NO_HEALTHY_CARD_TAKES: Duration = Duration::from_millis(50);

const SIZES: [Size; 3] = [
    Size {
        width: 1920,
        height: 1080,
    },
    Size {
        width: 2560,
        height: 1440,
    },
    Size {
        width: 3840,
        height: 2160,
    },
];
const AS_STORED: Stored = Stored {
    alpha: Alpha::Electrical,
    black: 0.0,
    stretch: 1.0,
};
const AS_IT_IS: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(super) struct Clock {
    pool: vk::QueryPool,
}

impl Clock {
    pub fn starts(&self, raw: &ash::Device, commands: vk::CommandBuffer) {
        unsafe { raw.cmd_reset_query_pool(commands, self.pool, 0, 2) };
        self.writes(raw, commands, 0);
    }

    pub fn stops(&self, raw: &ash::Device, commands: vk::CommandBuffer) {
        self.writes(raw, commands, 1);
    }

    fn writes(&self, raw: &ash::Device, commands: vk::CommandBuffer, at: u32) {
        unsafe {
            raw.cmd_write_timestamp2(
                commands,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                self.pool,
                at,
            );
        }
    }
}

struct Timed {
    gauging: Gauging,
    mask: u64,
    period: f32,
}

impl Timed {
    fn new(gauge: &Rc<Gauge>) -> Option<Self> {
        let opened = &gauge.pipelines.opened;
        let (mask, period) = opened.timestamps()?;
        let asked = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(2);

        let pool = unsafe { opened.raw.create_query_pool(&asked, None) }.unwrap();
        let mut gauging = Gauging::new(gauge).unwrap();

        gauging.clock = Some(Clock { pool });

        Some(Self {
            gauging,
            mask,
            period,
        })
    }

    fn pass(&mut self, texture: &Rc<Texture>, written: &Written, curve: MeasuredCurve) -> Duration {
        self.gauging
            .measure(texture, Seen::WHOLE, written, curve, AS_IT_IS)
            .unwrap();
        wait_for(&self.gauging.gauge.pipelines);

        let counts = self.gauging.counted().unwrap().unwrap();
        let mut ticks = [0_u64; 2];

        unsafe {
            self.gauging.opened().raw.get_query_pool_results(
                self.gauging.clock.as_ref().unwrap().pool,
                0,
                &mut ticks,
                vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT,
            )
        }
        .unwrap();

        assert_eq!(counts.iter().sum::<u32>(), 512 * 288);
        assert!(counts.iter().filter(|count| **count > 0).count() > STEPS_NOISE_FILLS);

        let [began, ended] = ticks;

        let passed = ended.wrapping_sub(began) & self.mask;

        Duration::from_secs_f64(passed as f64 * f64::from(self.period) / 1e9)
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        if let Some(clock) = self.gauging.clock.take() {
            unsafe {
                self.gauging
                    .opened()
                    .raw
                    .destroy_query_pool(clock.pool, None);
            }
        }
    }
}

fn wait_for(pipelines: &Pipelines) {
    let opened = &pipelines.opened;

    unsafe { opened.raw.queue_wait_idle(opened.queue) }.unwrap();
}

fn opened(instance: &Instance, adapter: &Adapter) -> Option<Device> {
    if adapter.can_draw_the_desktop() {
        Some(instance.device(adapter, Priority::Ordinary).unwrap())
    } else if adapter.can_draw() && adapter.missing == [Extension::DrmNode] {
        Some(instance.device_without_a_node(adapter).unwrap())
    } else {
        None
    }
}

fn noise(depth: Depth) -> impl FnMut() -> u8 {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut high = false;
    let below_two_in_half_floats = matches!(depth, Depth::Half);

    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        high = !high;

        let byte = (state >> 32) as u8;

        if below_two_in_half_floats && !high {
            byte & 0x3f
        } else {
            byte
        }
    }
}

fn as_a_game_gives(
    device: &Device,
    pipelines: &Rc<Pipelines>,
    size: Size,
    depth: Depth,
) -> Option<(Rc<Texture>, u64)> {
    let mut modifiers = device.modifiers_to_part(size, depth).unwrap();

    if modifiers.iter().any(|modifier| *modifier != DmaBuf::LINEAR) {
        modifiers.retain(|modifier| *modifier != DmaBuf::LINEAR);
    }

    if modifiers.is_empty() {
        return None;
    }

    let source = Rc::new(Texture::in_depth(pipelines, size, depth, false).unwrap());
    let stride = size.width.unsigned_abs() * depth.bytes_of_a_pixel() as u32;

    source
        .fill(stride, |bytes| {
            for (byte, noise) in bytes.iter_mut().zip(iter::repeat_with(noise(depth))) {
                *byte = noise;
            }

            Ok(())
        })
        .unwrap();

    let onto = Onto {
        depth,
        ..Onto::plain(size)
    };
    let mut painter = Painter::new(pipelines, onto, &modifiers).unwrap();
    let whole = Stroke::Picture {
        area: [0.0, 0.0, size.width as f32, size.height as f32],
        seen: Seen::WHOLE,
        opacity: 1.0,
        stored: AS_STORED,
        colours: None,
        texture: &source,
        content: None,
    };
    let correction = Correction {
        light: LightKept::InTheWorkingSpace,
        rows: AS_IT_IS,
        curve: Curve::Gamma(1.0),
        glass: None,
    };
    let cut = Cut {
        window: [0.0; 4],
        corner: 0.0,
        is_see_through: false,
    };

    painter
        .paint(slice::from_ref(&whole), &correction, &cut, Half::First)
        .unwrap();
    wait_for(pipelines);

    let drawn = painter.exported(Half::First).unwrap();
    let texture = Texture::over(pipelines, &drawn).unwrap();

    Some((Rc::new(texture), drawn.modifier))
}

#[test]
#[ignore = "times the measuring of light on every card there is"]
fn what_measuring_the_light_of_a_picture_costs() {
    let instance = Instance::open().unwrap();

    for adapter in instance.adapters().unwrap() {
        let name = &adapter.name;

        let Some(device) = opened(&instance, &adapter) else {
            println!("{name}: not timed, it cannot take a program's picture");
            continue;
        };

        let pipelines = Pipelines::new(&device).unwrap();

        let Ok(gauge) = Gauge::new(&pipelines) else {
            println!("{name}: not timed, it measures nothing");
            continue;
        };
        let Some(mut timed) = Timed::new(&gauge) else {
            println!("{name}: not timed, its queue tells no time");
            continue;
        };

        println!(
            "{name}, {}: noise in a program's dma-buf, {PASSES} passes back to back after {WARMING:?} of \
             warming, each from the first command of its buffer to the last",
            adapter.driver
        );

        for (depth, curve, told) in [
            (Depth::Ten, MeasuredCurve::Pq, "ten bits as PQ"),
            (
                Depth::Half,
                MeasuredCurve::Linear,
                "half floats as linear light",
            ),
        ] {
            for size in SIZES {
                let Size { width, height } = size;

                let Some((texture, modifier)) = as_a_game_gives(&device, &pipelines, size, depth)
                else {
                    println!("  {width}x{height} {told}: not timed, no layout for it");
                    continue;
                };

                let written = Written::Rgb(AS_STORED);
                let began = Instant::now();

                while began.elapsed() < WARMING {
                    timed.pass(&texture, &written, curve);
                }

                let mut spent: Vec<_> = (0..PASSES)
                    .map(|_| timed.pass(&texture, &written, curve))
                    .collect();

                spent.sort();

                let (median, worst) = (spent[PASSES / 2], spent[PASSES - 1]);
                let laid = if modifier == DmaBuf::LINEAR {
                    "linear".to_owned()
                } else {
                    format!("tiled {modifier:#x}")
                };

                println!("  {width}x{height} {told}, {laid}: median {median:?}, worst {worst:?}");

                assert!(median < NO_HEALTHY_CARD_TAKES, "{name}: {median:?}");
            }
        }
    }
}
