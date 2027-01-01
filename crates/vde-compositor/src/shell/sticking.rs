use vde_input::Stuck;
use vde_protocol::server::vde_stuck_keys_v1::{self, VdeStuckKeysV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::Shell;

#[derive(Debug, Default)]
pub struct Sticking {
    now: Stuck,
    listeners: Vec<VdeStuckKeysV1>,
}

impl Shell {
    pub fn tell_what_sticks(&mut self, now: Stuck) {
        if self.sticking.now == now {
            return;
        }

        self.sticking.now = now;

        for listener in &self.sticking.listeners {
            say(listener, now);
        }
    }

    pub(super) fn let_hear_what_sticks(&mut self, listener: VdeStuckKeysV1) {
        if self.sticking.now != Stuck::default() {
            say(&listener, self.sticking.now);
        }

        self.sticking.listeners.push(listener);
    }
}

impl Dispatch<VdeStuckKeysV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeStuckKeysV1,
        _: vde_stuck_keys_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, listener: &VdeStuckKeysV1, (): &()) {
        shell.sticking.listeners.retain(|known| known != listener);
    }
}

fn say(listener: &VdeStuckKeysV1, now: Stuck) {
    listener.stuck(now.once.bits().into(), now.until_struck_again.bits().into());
}
