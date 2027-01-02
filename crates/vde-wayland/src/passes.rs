use std::env;

use vde_protocol::client::{
    vde_pass_v1::{self, VdePassV1},
    vde_passes_v1::VdePassesV1,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result, ScreenRegion, ToCast,
    hearing::{Globals, Offers},
};

const REGIONS_SINCE: u32 = 2;

#[derive(Debug)]
pub struct Pass {
    connection: Connection,
    raw: VdePassV1,
    key: String,
}

#[derive(Default)]
struct Making {
    key: Option<String>,
}

impl Pass {
    pub const ENTERED_WITH: &str = "VDE_PASS";

    pub fn for_everything() -> Result<Self> {
        Self::made(VdePassV1::allow_everything)
    }

    pub fn for_a_region(region: &ScreenRegion) -> Result<Self> {
        let ScreenRegion { screen, of, part } = region;

        Self::made_since(REGIONS_SINCE, |pass| {
            pass.allow_region(
                screen.clone(),
                of.width,
                of.height,
                part.origin.x,
                part.origin.y,
                part.size.width,
                part.size.height,
            );
        })
    }

    pub fn for_these(these: &[ToCast]) -> Result<Self> {
        Self::made(|pass| {
            for one in these {
                match one {
                    ToCast::Screen(name) => pass.allow_screen(name.clone()),
                    ToCast::Window(identifier) => pass.allow_window(identifier.clone()),
                }
            }
        })
    }

    pub fn handed_over(&self) -> (&'static str, &str) {
        (Self::ENTERED_WITH, &self.key)
    }

    fn made(allows: impl FnOnce(&VdePassV1)) -> Result<Self> {
        Self::made_since(1, allows)
    }

    fn made_since(version: u32, allows: impl FnOnce(&VdePassV1)) -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;

        Self::over(
            connection,
            (version, env::var(Self::ENTERED_WITH).ok()),
            allows,
        )
    }

    fn over(
        connection: Connection,
        (version, own_key): (u32, Option<String>),
        allows: impl FnOnce(&VdePassV1),
    ) -> Result<Self> {
        let (globals, mut queue) = Globals::offered::<Making>(&connection)
            .map_err(|source| Error::NoRegistry { source })?;

        let passes: VdePassesV1 = globals
            .bind(&queue.handle(), version..=version, ())
            .map_err(|_| Error::NotOffered {
                interface: VdePassesV1::interface().name,
            })?;

        if let Some(key) = own_key {
            passes.enter(key);
        }

        let raw = passes.make(&queue.handle(), ());
        let mut making = Making::default();

        allows(&raw);
        queue
            .catch_up(&mut making)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;

        Ok(Self {
            connection,
            raw,
            key: making.key.unwrap_or_default(),
        })
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.raw.destroy();

        let _ = self.connection.flush();
    }
}

pub(crate) fn enters_with_its_pass<S>(globals: &Globals, handle: &QueueHandle<S>)
where
    S: Dispatch<VdePassesV1, ()> + 'static,
{
    let passes = env::var(Pass::ENTERED_WITH).ok().and_then(|key| {
        Some((
            key,
            globals.bind::<VdePassesV1, S, ()>(handle, 1..=1, ()).ok()?,
        ))
    });

    if let Some((key, passes)) = passes {
        passes.enter(key);
        passes.destroy();
    }
}

impl Dispatch<WlRegistry, Offers> for Making {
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

impl Dispatch<VdePassV1, ()> for Making {
    fn event(
        making: &mut Self,
        _: &VdePassV1,
        event: vde_pass_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_pass_v1::Event::Key { key } = event {
            making.key = Some(key);
        }
    }
}

delegate_noop!(Making: VdePassesV1);

#[cfg(test)]
mod tests;
