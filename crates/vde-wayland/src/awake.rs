use vde_protocol::client::{
    vde_awake_v1::VdeAwakeV1,
    vde_shell_v1::{self, VdeShellV1},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Debug)]
pub struct Awake {
    queue: Queue<Nothing>,
    held: VdeAwakeV1,
}

#[derive(Debug)]
struct Nothing;

impl Awake {
    pub fn kept(program: &str) -> Result<Self> {
        let Reached { queue, shell, .. } = Reached::new()?;

        let held = shell.keep_awake(program.to_owned(), &queue.handle(), ());
        let mut awake = Self { queue, held };

        shell.destroy();
        awake.is_still_kept();
        Ok(awake)
    }

    pub fn is_still_kept(&mut self) -> bool {
        self.queue.catch_up(&mut Nothing).is_ok()
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.held.destroy();

        let _ = self.queue.flush();
    }
}

pub fn lock_the_session() -> Result<()> {
    ask_the_shell(VdeShellV1::lock)
}

pub fn rest_the_screens() -> Result<()> {
    ask_the_shell(VdeShellV1::rest)
}

pub fn wake_the_screens() -> Result<()> {
    ask_the_shell(VdeShellV1::wake)
}

pub fn flash_for(program: &str) -> Result<()> {
    ask_the_shell(|shell| {
        if shell.version() >= vde_shell_v1::REQ_FLASH_SINCE {
            shell.flash(program.to_owned());
        }
    })
}

pub fn on_battery(is_on_battery: bool) -> Result<()> {
    ask_the_shell(|shell| {
        if shell.version() >= vde_shell_v1::REQ_ON_BATTERY_SINCE {
            shell.on_battery(u32::from(is_on_battery));
        }
    })
}

fn ask_the_shell(ask: impl FnOnce(&VdeShellV1)) -> Result<()> {
    let Reached {
        mut queue, shell, ..
    } = Reached::<Nothing>::new()?;

    ask(&shell);
    shell.destroy();

    let _ = queue.catch_up(&mut Nothing);
    Ok(())
}

impl Dispatch<WlRegistry, Offers> for Nothing {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Nothing: VdeShellV1);
delegate_noop!(Nothing: VdeAwakeV1);
