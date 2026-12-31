use std::os::fd::AsFd;

use vde_core::{DmaBuf, Size};
use wayland_client::{QueueHandle, protocol::wl_buffer::WlBuffer};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::Flags, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
};

use crate::state::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brightness {
    pub(crate) most_nits: u32,
}

#[derive(Debug)]
pub struct Buffer {
    pub number: u64,
    pub(crate) raw: WlBuffer,
    pub(crate) size: Size,
    pub(crate) light: Option<Brightness>,
}

#[derive(Debug)]
pub(crate) struct Maker {
    pub from: ZwpLinuxDmabufV1,
    pub last: u64,
}

impl Brightness {
    const NITS_OF_WHITE: u32 = 80;

    pub const UP_TO_WHITE: Self = Self {
        most_nits: Self::NITS_OF_WHITE,
    };

    pub fn times_white(self) -> f64 {
        f64::from(self.most_nits) / f64::from(Self::NITS_OF_WHITE)
    }

    pub fn of_a_screen(most_nits: u32, white_nits: u32) -> Self {
        const BRIGHTEST_OF_PQ: u64 = 10_000;

        let most = u64::from(most_nits).min(BRIGHTEST_OF_PQ) * u64::from(Self::NITS_OF_WHITE)
            / u64::from(white_nits.max(1));

        Self {
            most_nits: u32::try_from(most)
                .unwrap_or(u32::MAX)
                .max(Self::NITS_OF_WHITE),
        }
    }
}

impl Buffer {
    #[must_use]
    pub fn in_linear_light(self, light: Brightness) -> Self {
        let mut buffer = self;

        buffer.light = Some(light);
        buffer
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.raw.destroy();
    }
}

impl Maker {
    pub fn made(&mut self, drawn: &DmaBuf, queue: &QueueHandle<State>) -> Buffer {
        self.last += 1;

        let params = self.from.create_params(queue, ());

        for (at, plane) in (0..).zip(&drawn.planes) {
            params.add(
                drawn.memory.as_fd(),
                at,
                plane.offset,
                plane.stride,
                (drawn.modifier >> 32) as u32,
                drawn.modifier as u32,
            );
        }

        let raw = params.create_immed(
            drawn.size.width,
            drawn.size.height,
            drawn.format,
            Flags::empty(),
            queue,
            self.last,
        );

        params.destroy();

        Buffer {
            number: self.last,
            raw,
            size: drawn.size,
            light: None,
        }
    }
}
