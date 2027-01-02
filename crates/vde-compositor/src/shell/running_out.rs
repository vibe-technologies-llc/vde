use vde_protocol::server::vde_graphics_memory_v1::{self, VdeGraphicsMemoryV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::Shell;

#[derive(Debug, Default)]
pub struct RunningOut {
    is_full: bool,
    listeners: Vec<VdeGraphicsMemoryV1>,
}

impl Shell {
    pub fn tells_whether_graphics_memory_is_full(&mut self, is_full: bool) {
        if self.running_out.is_full == is_full {
            return;
        }

        self.running_out.is_full = is_full;

        for listener in &self.running_out.listeners {
            listener.state(is_full.into());
        }
    }

    pub(super) fn let_hear_of_graphics_memory(&mut self, listener: VdeGraphicsMemoryV1) {
        if self.running_out.is_full {
            listener.state(true.into());
        }

        self.running_out.listeners.push(listener);
    }
}

impl Dispatch<VdeGraphicsMemoryV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeGraphicsMemoryV1,
        _: vde_graphics_memory_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, listener: &VdeGraphicsMemoryV1, (): &()) {
        shell
            .running_out
            .listeners
            .retain(|known| known != listener);
    }
}
