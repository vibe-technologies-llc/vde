use vde_protocol::client::{
    vde_lookout_v1::VdeLookoutV1,
    vde_shell_v1::VdeShellV1,
    vde_windows_seen_v1::{self, VdeWindowsSeenV1},
    vde_windows_v1::VdeWindowsV1,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, protocol::wl_registry::WlRegistry};

use crate::{
    Error, Result,
    hearing::{Globals, Offers, Queue},
};

pub(crate) struct Looking<S> {
    pub connection: Connection,
    pub queue: Queue<S>,
    pub lookout: Lookout,
}

pub(crate) enum Lookout {
    OfAPart(VdeShellV1),
    OfAHelper(VdeLookoutV1),
}

impl<S> Looking<S>
where
    S: Dispatch<WlRegistry, Offers>
        + Dispatch<VdeShellV1, ()>
        + Dispatch<VdeLookoutV1, ()>
        + 'static,
{
    pub fn out() -> Result<Self> {
        Self::out_up_to(1)
    }

    pub fn out_for_panels() -> Result<Self> {
        Self::out_up_to(vde_windows_seen_v1::EVT_PANEL_SINCE)
    }

    fn out_up_to(version: u32) -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;
        let (globals, queue) =
            Globals::offered::<S>(&connection).map_err(|source| Error::NoRegistry { source })?;

        let lookout = match globals.bind::<VdeShellV1, S, ()>(&queue.handle(), 1..=version, ()) {
            Ok(shell) => Lookout::OfAPart(shell),

            Err(_) => Lookout::OfAHelper(globals.bind(&queue.handle(), 1..=version, ()).map_err(
                |_| Error::NotOffered {
                    interface: VdeLookoutV1::interface().name,
                },
            )?),
        };

        Ok(Self {
            connection,
            queue,
            lookout,
        })
    }
}

impl Lookout {
    pub fn get_windows<S>(&self, handle: &QueueHandle<S>) -> VdeWindowsV1
    where
        S: Dispatch<VdeWindowsV1, ()> + 'static,
    {
        match self {
            Self::OfAPart(shell) => shell.get_windows(handle, ()),
            Self::OfAHelper(lookout) => lookout.get_windows(handle, ()),
        }
    }

    pub fn get_windows_seen<S>(&self, handle: &QueueHandle<S>) -> VdeWindowsSeenV1
    where
        S: Dispatch<VdeWindowsSeenV1, ()> + 'static,
    {
        match self {
            Self::OfAPart(shell) => shell.get_windows_seen(handle, ()),
            Self::OfAHelper(lookout) => lookout.get_windows_seen(handle, ()),
        }
    }

    pub fn destroy(&self) {
        match self {
            Self::OfAPart(shell) => shell.destroy(),
            Self::OfAHelper(lookout) => lookout.destroy(),
        }
    }
}
