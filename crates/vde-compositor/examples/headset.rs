use std::{
    env,
    error::Error,
    io::{self, Write},
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    thread,
    time::{Duration, Instant},
};

use drm::{
    buffer::DrmFourcc,
    control::{Device as Steered, Event, PageFlipFlags, connector, crtc, framebuffer},
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::{self, WlRegistry},
};
use wayland_protocols::wp::drm_lease::v1::client::{
    wp_drm_lease_connector_v1::{self, WpDrmLeaseConnectorV1},
    wp_drm_lease_device_v1::{self, WpDrmLeaseDeviceV1},
    wp_drm_lease_request_v1::WpDrmLeaseRequestV1,
    wp_drm_lease_v1::{self, WpDrmLeaseV1},
};

const BETWEEN_TRIES: Duration = Duration::from_millis(50);
const FLIPS_THAT_ARE_TOLD: usize = 30;
const BYTES_OF_AN_EDID: usize = 128;

type Done<T = ()> = Result<T, Box<dyn Error>>;

struct Leased(OwnedFd);

impl AsFd for Leased {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl drm::Device for Leased {}
impl Steered for Leased {}

#[derive(Default)]
struct Heard {
    headsets: Vec<WpDrmLeaseConnectorV1>,
    lent: Option<OwnedFd>,
    is_finished: bool,
}

struct Shown {
    connector: connector::Handle,
    crtc: crtc::Handle,
    mode: drm::control::Mode,
    pictures: [framebuffer::Handle; 2],
}

impl Dispatch<WlRegistry, GlobalListContents> for Heard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpDrmLeaseDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WpDrmLeaseDeviceV1,
        event: wp_drm_lease_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_drm_lease_device_v1::Event::Connector { id } = event {
            heard.headsets.push(id);
        }
    }

    event_created_child!(Self, WpDrmLeaseDeviceV1, [
        wp_drm_lease_device_v1::EVT_CONNECTOR_OPCODE => (WpDrmLeaseConnectorV1, ()),
    ]);
}

impl Dispatch<WpDrmLeaseConnectorV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &WpDrmLeaseConnectorV1,
        event: wp_drm_lease_connector_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_drm_lease_connector_v1::Event::Description { description } => {
                println!("offered {description}");
            }

            wp_drm_lease_connector_v1::Event::Withdrawn => {
                println!("withdrawn");
                heard.headsets.retain(|headset| headset != raw);
            }

            _ => {}
        }
    }
}

impl Dispatch<WpDrmLeaseV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WpDrmLeaseV1,
        event: wp_drm_lease_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_drm_lease_v1::Event::LeaseFd { leased_fd } => heard.lent = Some(leased_fd),
            wp_drm_lease_v1::Event::Finished => heard.is_finished = true,
            _ => {}
        }
    }
}

delegate_noop!(Heard: WpDrmLeaseRequestV1);

fn main() -> Done {
    let way = env::args().nth(1);

    if way.as_deref() == Some("edid") {
        io::stdout().write_all(&edid_of_a_headset())?;
        return Ok(());
    }

    let gives_it_back = way.as_deref() == Some("briefly");
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Heard>(&connection)?;
    let handle = queue.handle();

    let device: WpDrmLeaseDeviceV1 = globals.bind(&handle, 1..=1, ())?;
    let mut heard = Heard::default();

    hears_until(&mut queue, &mut heard, |heard| !heard.headsets.is_empty())?;

    let request = device.create_lease_request(&handle, ());

    request.request_connector(&heard.headsets[0]);

    let lease = request.submit(&handle, ());

    hears_until(&mut queue, &mut heard, |heard| {
        heard.lent.is_some() || heard.is_finished
    })?;

    let Some(file) = heard.lent.take() else {
        println!("refused");
        return Ok(());
    };

    println!("lent");
    shows(
        &Leased(file),
        &mut queue,
        &mut heard,
        gives_it_back.then_some(FLIPS_THAT_ARE_TOLD),
    )?;

    if heard.is_finished {
        println!("finished");
        return Ok(());
    }

    lease.destroy();
    hears_until(&mut queue, &mut heard, |heard| !heard.headsets.is_empty())?;
    println!("given back");
    Ok(())
}

fn hears_until(
    queue: &mut EventQueue<Heard>,
    heard: &mut Heard,
    is_enough: impl Fn(&Heard) -> bool,
) -> Done {
    while !is_enough(heard) {
        queue.blocking_dispatch(heard)?;
    }

    Ok(())
}

fn shows(
    card: &Leased,
    queue: &mut EventQueue<Heard>,
    heard: &mut Heard,
    at_most: Option<usize>,
) -> Done {
    let shown = prepared(card)?;
    let mut is_lit = false;
    let mut flips = 0;

    while at_most.is_none_or(|most| flips < most) {
        queue.roundtrip(heard)?;

        if heard.is_finished {
            return Ok(());
        }

        if !is_lit {
            is_lit = card
                .set_crtc(
                    shown.crtc,
                    Some(shown.pictures[0]),
                    (0, 0),
                    &[shown.connector],
                    Some(shown.mode),
                )
                .is_ok();

            if !is_lit {
                thread::sleep(BETWEEN_TRIES);
                continue;
            }

            println!("lit");
        }

        let next = shown.pictures[(flips + 1) % shown.pictures.len()];

        is_lit = card
            .page_flip(shown.crtc, next, PageFlipFlags::EVENT, None)
            .is_ok()
            && is_flipped(card)?;

        if is_lit {
            flips += 1;

            if flips % FLIPS_THAT_ARE_TOLD == 0 {
                println!("shown {flips}");
            }
        }
    }

    Ok(())
}

fn is_flipped(card: &Leased) -> Done<bool> {
    const PATIENCE: Duration = Duration::from_secs(1);

    let until = Instant::now() + PATIENCE;

    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let mut polled = [PollFd::new(card, PollFlags::IN)];

        if poll(&mut polled, Some(&Timespec::try_from(left)?))? == 0 {
            break;
        }

        if card
            .receive_events()?
            .any(|event| matches!(event, Event::PageFlip(_)))
        {
            return Ok(true);
        }
    }

    Ok(false)
}

fn prepared(card: &Leased) -> Done<Shown> {
    const LOOKS_AT_THE_CABLE: bool = false;
    const DEPTH: u32 = 24;
    const BITS: u32 = 32;
    const COLOURS: [u8; 2] = [0x30, 0xc0];

    let resources = card.resource_handles()?;
    let [connector] = resources.connectors() else {
        return Err("more or fewer than one connector was lent".into());
    };
    let [crtc] = resources.crtcs() else {
        return Err("more or fewer than one CRTC was lent".into());
    };
    let mode = *card
        .get_connector(*connector, LOOKS_AT_THE_CABLE)?
        .modes()
        .first()
        .ok_or("the headset has no mode")?;

    let (width, height) = mode.size();

    let drawn = |colour: u8| -> Done<framebuffer::Handle> {
        let mut memory =
            card.create_dumb_buffer((width.into(), height.into()), DrmFourcc::Xrgb8888, BITS)?;

        card.map_dumb_buffer(&mut memory)?.fill(colour);
        Ok(card.add_framebuffer(&memory, DEPTH, BITS)?)
    };

    println!("of {width}x{height}");
    Ok(Shown {
        connector: *connector,
        crtc: *crtc,
        mode,
        pictures: [drawn(COLOURS[0])?, drawn(COLOURS[1])?],
    })
}

fn edid_of_a_headset() -> [u8; BYTES_OF_AN_EDID] {
    const HEADER: [u8; 8] = [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];
    const VALVE: [u8; 2] = [0x59, 0x96];
    const INDEX: [u8; 2] = [0xa8, 0x91];
    const MADE_IN_2020: [u8; 2] = [1, 30];
    const VERSION_1_4: [u8; 2] = [1, 4];
    const DIGITAL_OF_12_BY_6_CENTIMETRES: [u8; 5] = [0xa5, 12, 6, 0x78, 2];
    const NO_STANDARD_MODE: [u8; 16] = [1; 16];
    const MODE_OF_1280_BY_720_AT_60: [u8; 18] = [
        0x01, 0x1d, 0x00, 0x72, 0x51, 0xd0, 0x1e, 0x20, 0x6e, 0x28, 0x55, 0, 0, 0, 0, 0, 0, 0x1e,
    ];
    const NAME: [u8; 18] = *b"\0\0\0\xfc\0VR headset\n  ";
    const NOTHING: [u8; 18] = [0, 0, 0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    let mut edid = [0; BYTES_OF_AN_EDID];
    let parts: [(usize, &[u8]); 11] = [
        (0, &HEADER),
        (8, &VALVE),
        (10, &INDEX),
        (16, &MADE_IN_2020),
        (18, &VERSION_1_4),
        (20, &DIGITAL_OF_12_BY_6_CENTIMETRES),
        (38, &NO_STANDARD_MODE),
        (54, &MODE_OF_1280_BY_720_AT_60),
        (72, &NAME),
        (90, &NOTHING),
        (108, &NOTHING),
    ];

    for (at, part) in parts {
        edid[at..][..part.len()].copy_from_slice(part);
    }

    let sum = edid.iter().copied().fold(0, u8::wrapping_add);

    edid[BYTES_OF_AN_EDID - 1] = sum.wrapping_neg();
    edid
}
