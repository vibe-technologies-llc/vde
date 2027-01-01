use std::{os::fd::OwnedFd, sync::Arc, thread::JoinHandle};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
    protocol::{
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use crate::{
    Error, Result, Wire,
    hearing::{Globals, Offers},
    transfer::{Bounds, send_within},
};

#[derive(Debug)]
struct Kept {
    kinds: Vec<(String, Arc<[u8]>)>,
    is_replaced: bool,
}

impl Kept {
    fn gives(&self, wanted: &str, into: OwnedFd, bounds: Bounds) -> Option<JoinHandle<()>> {
        let (_, bytes) = self.kinds.iter().find(|(kind, _)| kind == wanted)?;

        Some(send_within(Arc::clone(bytes), into, bounds))
    }
}

impl Wire {
    pub fn can_keep_in_the_clipboard(&self) -> Result<bool> {
        let (globals, _) = Globals::offered::<Kept>(&self.connection)
            .map_err(|source| Error::NoRegistry { source })?;

        Ok(globals.contents().with_list(|offers| {
            offers
                .iter()
                .any(|offer| offer.interface == ExtDataControlManagerV1::interface().name)
        }))
    }

    pub fn keep_in_the_clipboard(&self, kinds: Vec<(String, Vec<u8>)>) -> Result<()> {
        let (globals, mut queue) = Globals::offered::<Kept>(&self.connection)
            .map_err(|source| Error::NoRegistry { source })?;
        let handle = queue.handle();

        let manager: ExtDataControlManagerV1 =
            globals
                .bind(&handle, 1..=1, ())
                .map_err(|_| Error::NotOffered {
                    interface: ExtDataControlManagerV1::interface().name,
                })?;
        let seat: WlSeat = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| Error::NotOffered {
                interface: WlSeat::interface().name,
            })?;
        let source = manager.create_data_source(&handle, ());

        for (kind, _) in &kinds {
            source.offer(kind.clone());
        }

        manager
            .get_data_device(&seat, &handle, ())
            .set_selection(Some(&source));

        let mut kept = Kept {
            kinds: kinds
                .into_iter()
                .map(|(kind, bytes)| (kind, bytes.into()))
                .collect(),
            is_replaced: false,
        };

        while !kept.is_replaced {
            queue
                .hear(&mut kept)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(())
    }
}

impl Dispatch<WlRegistry, Offers> for Kept {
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

impl Dispatch<ExtDataControlSourceV1, ()> for Kept {
    fn event(
        kept: &mut Self,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                kept.gives(&mime_type, fd, Bounds::default());
            }

            ext_data_control_source_v1::Event::Cancelled => kept.is_replaced = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Kept {
    fn event(
        kept: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_device_v1::Event::Finished = event {
            kept.is_replaced = true;
        }
    }

    event_created_child!(Kept, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

delegate_noop!(Kept: ExtDataControlManagerV1);
delegate_noop!(Kept: ignore ExtDataControlOfferV1);
delegate_noop!(Kept: ignore WlSeat);

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, pipe},
        time::{Duration, Instant},
    };

    use super::{Bounds, Kept};

    const PNG: &str = "image/png";
    const MORE_THAN_A_PIPE_HOLDS: usize = 256 << 10;

    fn kept() -> Kept {
        Kept {
            kinds: vec![(PNG.to_owned(), vec![7; MORE_THAN_A_PIPE_HOLDS].into())],
            is_replaced: false,
        }
    }

    #[test]
    fn a_reader_that_takes_nothing_holds_no_thread() {
        let (from, into) = pipe().unwrap();
        let bounds = Bounds {
            longest_silence: Duration::from_millis(100),
            ..Bounds::default()
        };
        let started = Instant::now();

        kept()
            .gives(PNG, into.into(), bounds)
            .unwrap()
            .join()
            .unwrap();
        drop(from);

        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_picture_arrives_whole_and_what_was_not_kept_is_not_given() {
        let (mut from, into) = pipe().unwrap();
        let mut read = Vec::new();

        let writer = kept().gives(PNG, into.into(), Bounds::default()).unwrap();

        from.read_to_end(&mut read).unwrap();
        writer.join().unwrap();

        assert_eq!(read, vec![7; MORE_THAN_A_PIPE_HOLDS]);

        let (_from, into) = pipe().unwrap();

        assert!(
            kept()
                .gives("text/plain", into.into(), Bounds::default())
                .is_none()
        );
    }
}
