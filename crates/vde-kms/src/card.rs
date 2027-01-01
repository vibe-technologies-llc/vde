use std::{
    cell::RefCell,
    ffi::OsStr,
    fs::{self, OpenOptions},
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use drm::{
    ClientCapability, Device as _, DriverCapability,
    control::{Device as ControlDevice, Event, ModeFlags, PlaneType, connector, crtc, plane},
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{fstat, major, minor},
};
use vde_core::{DeviceNumber, DmaBuf, Size};

use crate::{
    error::{Error, Result},
    layouts::modifiers_of,
    lending::{Headset, Lease, LentRoute},
    node::{NOTHING, Node, Properties},
    output::{Output, PointerPlane, RaisedPlane, Read, Route, clear_for},
    pairing::paired,
    pipeline::Chain,
    stacking::{Height, Rises, Stacked, raised_for_each},
    timeline::Timelines,
};

const FOLDER: &str = "/dev/dri";
const PRIMARY_NODE: &str = "card";
const PLANES_CHANGE_COLOURS: u64 = 7;
const AS_THEY_ARE: [u32; 6] = [
    DmaBuf::XRGB8888,
    DmaBuf::XBGR8888,
    DmaBuf::XRGB2101010,
    DmaBuf::XBGR2101010,
    DmaBuf::XRGB16161616F,
    DmaBuf::XBGR16161616F,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: u16,
    pub height: u16,
    pub is_interlaced: bool,
    pub hertz: u32,
    pub period: Duration,
    pub blank: Duration,
}

impl Mode {
    fn of(mode: &drm::control::Mode) -> Self {
        let (width, height) = mode.size();
        let timing = Timing::of(mode);

        Self {
            width,
            height,
            is_interlaced: mode.flags().contains(ModeFlags::INTERLACE),
            hertz: mode.vrefresh(),
            period: timing.period(),
            blank: timing.blank(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connector {
    pub name: String,
    pub is_connected: bool,
    pub modes: Vec<Mode>,
    pub edid: Option<Vec<u8>>,
    pub millimetres: Size,
    pub has_variable_refresh: bool,
}

pub const A_FLIP_COMES_WITHIN: Option<Duration> = Some(Duration::from_secs(5));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flip {
    pub crtc: crtc::Handle,
    pub at: Duration,
}

#[derive(Default)]
pub(crate) struct Stack {
    pub planes: Vec<plane::Handle>,
    pub stacked: Vec<Stacked>,
}

impl Stack {
    fn height_told_of(&self, wanted: plane::Handle) -> Option<u64> {
        self.planes
            .iter()
            .zip(&self.stacked)
            .find(|(plane, _)| **plane == wanted)
            .and_then(|(_, stacked)| stacked.height)
            .and_then(Height::told)
    }
}

struct Screen {
    info: connector::Info,
    connector: Connector,
    possible: Vec<usize>,
}

pub struct Found {
    pub outputs: Vec<Output>,
    pub dark: Vec<Connector>,
    pub headsets: Vec<Headset>,
}

pub struct Card {
    pub(crate) node: Rc<Node>,
    pub(crate) lent: RefCell<Vec<Lease>>,
}

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.node.as_fd()
    }
}

impl Card {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self::given(path, opened(path)?))
    }

    pub fn given(path: &Path, fd: OwnedFd) -> Self {
        Self {
            node: Rc::new(Node {
                path: path.to_path_buf(),
                fd,
            }),
            lent: RefCell::default(),
        }
    }

    pub fn number(&self) -> Result<DeviceNumber> {
        let told = fstat(&self.node.fd).map_err(|errno| Error::Open {
            path: self.node.path.clone(),
            source: errno.into(),
        })?;

        Ok(DeviceNumber {
            major: major(told.st_rdev),
            minor: minor(told.st_rdev),
        })
    }

    pub fn timelines(&self) -> Result<Option<Timelines>> {
        Timelines::of(self)
    }

    pub fn connectors(&self) -> Result<Vec<Connector>> {
        const PROBES_THE_CABLE: bool = false;

        let failed = self.node.connectors_failed();

        self.node
            .resource_handles()
            .map_err(&failed)?
            .connectors()
            .iter()
            .map(|handle| {
                let info = self.node.get_connector(*handle, PROBES_THE_CABLE)?;
                let told = Properties::of(&self.node, *handle)?;

                self.described(&info, &told)
            })
            .collect::<io::Result<_>>()
            .map_err(failed)
    }

    pub fn outputs(&self, chosen: &dyn Fn(&Connector) -> Option<usize>) -> Result<Found> {
        for wanted in [ClientCapability::UniversalPlanes, ClientCapability::Atomic] {
            self.node
                .set_client_capability(wanted, true)
                .map_err(|source| Error::NotAtomic {
                    path: self.node.path.clone(),
                    source,
                })?;
        }

        let _ = self
            .node
            .set_client_capability(ClientCapability::CursorPlaneHotspot, true);
        let _ = drm_ffi::set_capability(self.node.as_fd(), PLANES_CHANGE_COLOURS, true);

        self.found_outputs(chosen)
            .map_err(self.node.connectors_failed())
    }

    pub fn clear_for(&self, outputs: &[&Output]) -> Result<()> {
        clear_for(&self.node, outputs, &self.lent.borrow())
    }

    pub fn flips(&self) -> Result<Vec<Flip>> {
        if !self.has_something_to_say() {
            return Ok(Vec::new());
        }

        let events = match self.node.receive_events() {
            Ok(events) => events,
            Err(source) if source.kind() == io::ErrorKind::WouldBlock => return Ok(Vec::new()),

            Err(source) => {
                return Err(Error::Flips {
                    path: self.node.path.clone(),
                    source,
                });
            }
        };

        Ok(events
            .filter_map(|event| match event {
                Event::PageFlip(flip) => Some(Flip {
                    crtc: flip.crtc,
                    at: flip.duration,
                }),
                _ => None,
            })
            .collect())
    }

    fn has_something_to_say(&self) -> bool {
        let mut polled = [PollFd::new(&self.node.fd, PollFlags::IN)];

        poll(&mut polled, Some(&Timespec::default())).is_ok_and(|said| said > 0)
    }

    fn found_outputs(&self, chosen: &dyn Fn(&Connector) -> Option<usize>) -> io::Result<Found> {
        let handles = self.node.resource_handles()?;
        let crtcs = handles.crtcs();
        let (screens, headsets) = self.screens_and_headsets(&handles)?;
        let (lit, dark): (Vec<_>, Vec<_>) = screens
            .into_iter()
            .map(|screen| (chosen(&screen.connector), screen))
            .partition(|(mode, _)| mode.is_some());
        let mut dark: Vec<Connector> = dark
            .into_iter()
            .map(|(_, screen)| screen.connector)
            .collect();
        let (modes, screens): (Vec<_>, Vec<_>) = lit.into_iter().unzip();
        let possible: Vec<_> = screens
            .iter()
            .map(|screen| screen.possible.clone())
            .collect();

        let mut planes = self.planes(&handles, PlaneType::Primary)?;
        let mut pointers = self.planes(&handles, PlaneType::Cursor)?;
        let stack = self.stack(&handles)?;
        let raised = raised_for_each(crtcs.len(), &stack.stacked);
        let mut outputs = Vec::new();
        let at_once = self
            .node
            .get_driver_capability(DriverCapability::AtomicASyncPageFlip)
            .is_ok_and(|takes| takes != NOTHING);
        let (dithers, recolours_the_pointer) =
            self.node.get_driver().map_or((false, true), |driver| {
                (
                    dithers_for_the_cable(driver.name()),
                    recolours_the_pointer(driver.name()),
                )
            });

        for ((screen, mode), place) in screens.into_iter().zip(modes).zip(paired(&possible)) {
            let mode = mode.and_then(|at| Some((at, screen.info.modes().get(at)?)));
            let crtc = place.map(|place| crtcs[place]);
            let rises = place.and_then(|place| raised[place]);
            let plane = planes
                .iter()
                .position(|(_, lies_on)| crtc.is_some_and(|crtc| lies_on.contains(&crtc)));

            let (Some((at, mode)), Some(crtc), Some(plane)) = (mode, crtc, plane) else {
                dark.push(screen.connector);
                continue;
            };
            let (plane, _) = planes.remove(plane);
            let pointer = pointers
                .iter()
                .position(|(_, lies_on)| lies_on.contains(&crtc))
                .map(|at| pointers.remove(at).0);

            outputs.push(Output::on(
                &self.node,
                Route {
                    connector: screen.info.handle(),
                    crtc,
                    plane,
                },
                screen.connector,
                (at, mode),
                Read {
                    usually: self.layouts_of(plane, DmaBuf::XRGB8888)?,
                    deeply: self
                        .layouts_of(plane, DmaBuf::XRGB2101010)?
                        .unwrap_or_default(),
                    as_they_are: self.taken_as_they_are_by(plane)?,
                    at_once,
                    dithers,
                    recolours_the_pointer,
                    chains: Chain::all_of(&self.node, plane),
                },
                pointer.map(|plane| self.pointer_on(plane)).transpose()?,
                rises
                    .map(|rises| self.raised_plane(rises, &stack, (plane, pointer)))
                    .transpose()?,
            )?);
        }

        Ok(Found {
            outputs,
            dark,
            headsets,
        })
    }

    fn screens_and_headsets(
        &self,
        handles: &drm::control::ResourceHandles,
    ) -> io::Result<(Vec<Screen>, Vec<Headset>)> {
        const PROBES_THE_CABLE: bool = true;

        let lent = self.lent.borrow();
        let is_lent = |crtc: crtc::Handle| {
            lent.iter()
                .flat_map(|lease| &lease.routes)
                .any(|lent| lent.route.crtc == crtc)
        };
        let mut screens = Vec::new();
        let mut headsets = Vec::new();

        for handle in handles.connectors() {
            let info = self.node.get_connector(*handle, PROBES_THE_CABLE)?;
            let told = Properties::of(&self.node, *handle)?;

            if info.state() != connector::State::Connected {
                continue;
            }

            if told.value("non-desktop") != NOTHING {
                headsets.push(Headset {
                    number: (*handle).into(),
                    connector: self.described(&info, &told)?,
                });
                continue;
            }

            let lit = told.value("CRTC_ID");
            let mut possible = reached_by(&self.node, &info, handles)?;

            possible.retain(|place| !is_lent(handles.crtcs()[*place]));
            possible.sort_by_key(|place| u64::from(u32::from(handles.crtcs()[*place])) != lit);

            screens.push(Screen {
                connector: self.described(&info, &told)?,
                info,
                possible,
            });
        }

        Ok((screens, headsets))
    }

    fn pointer_on(&self, plane: plane::Handle) -> io::Result<PointerPlane> {
        const USUAL: u64 = 64;

        let length = |capability| {
            let told = self
                .node
                .get_driver_capability(capability)
                .ok()
                .filter(|length| *length != NOTHING)
                .unwrap_or(USUAL);

            i32::try_from(told).unwrap_or(i32::MAX)
        };

        Ok(PointerPlane {
            plane,
            told: Properties::of(&self.node, plane)?,
            size: Size {
                width: length(DriverCapability::CursorWidth),
                height: length(DriverCapability::CursorHeight),
            },
            layouts: self.layouts_of(plane, DmaBuf::ARGB8888)?,
        })
    }

    pub(crate) fn stack(&self, handles: &drm::control::ResourceHandles) -> io::Result<Stack> {
        const KINDS: [PlaneType; 3] = [PlaneType::Primary, PlaneType::Overlay, PlaneType::Cursor];

        let mut stack = Stack::default();

        for handle in self.node.plane_handles()? {
            let told = Properties::of(&self.node, handle)?;
            let lies_on = handles.filter_crtcs(self.node.get_plane(handle)?.possible_crtcs());

            let Some(kind) = KINDS
                .into_iter()
                .find(|kind| told.knows("type") && *kind as u64 == told.value("type"))
            else {
                continue;
            };

            stack.planes.push(handle);
            stack.stacked.push(Stacked {
                kind,
                height: told.height(&self.node),
                lies_on: (0..handles.crtcs().len())
                    .filter(|place| lies_on.contains(&handles.crtcs()[*place]))
                    .collect(),
            });
        }

        Ok(stack)
    }

    fn raised_plane(
        &self,
        rises: Rises,
        stack: &Stack,
        (primary, pointer): (plane::Handle, Option<plane::Handle>),
    ) -> io::Result<RaisedPlane> {
        let plane = stack.planes[rises.plane];
        let (takes, takes_modifiers) = self.taken_above_by(plane)?;

        Ok(RaisedPlane {
            plane,
            told: Properties::of(&self.node, plane)?,
            height: stack.height_told_of(plane).map(|_| rises.to),
            height_beneath: stack.height_told_of(primary),
            height_of_the_pointer: pointer.and_then(|pointer| stack.height_told_of(pointer)),
            takes,
            takes_modifiers,
            chains: Chain::all_of(&self.node, plane),
        })
    }

    fn taken_above_by(&self, plane: plane::Handle) -> io::Result<(Vec<(u32, u64)>, bool)> {
        let known = self.node.get_plane(plane)?.formats().to_vec();
        let mut taken = Vec::new();
        let mut takes_modifiers = false;

        for format in AS_THEY_ARE {
            if let Some(layouts) = self.layouts_of(plane, format)? {
                takes_modifiers = true;
                taken.extend(layouts.into_iter().map(|modifier| (format, modifier)));
            }
        }

        if !takes_modifiers && known.contains(&DmaBuf::XRGB8888) {
            taken.push((DmaBuf::XRGB8888, DmaBuf::LINEAR));
        }

        Ok((taken, takes_modifiers))
    }

    fn planes(
        &self,
        handles: &drm::control::ResourceHandles,
        wanted: PlaneType,
    ) -> io::Result<Vec<(plane::Handle, Vec<crtc::Handle>)>> {
        let lent = self.lent.borrow();
        let lent: Vec<plane::Handle> = lent
            .iter()
            .flat_map(|lease| &lease.routes)
            .flat_map(LentRoute::planes)
            .collect();
        let mut found = Vec::new();

        for plane in self.node.plane_handles()? {
            if lent.contains(&plane) {
                continue;
            }

            let kind = Properties::of(&self.node, plane)?.value("type");

            if kind == wanted as u64 {
                let lies_on = self.node.get_plane(plane)?.possible_crtcs();

                found.push((plane, handles.filter_crtcs(lies_on)));
            }
        }

        Ok(found)
    }

    fn taken_as_they_are_by(&self, plane: plane::Handle) -> io::Result<Vec<(u32, u64)>> {
        let mut taken = Vec::new();

        for format in AS_THEY_ARE {
            let layouts = self.layouts_of(plane, format)?.unwrap_or_default();

            taken.extend(layouts.into_iter().map(|modifier| (format, modifier)));
        }

        if taken.is_empty() {
            taken.push((DmaBuf::XRGB8888, DmaBuf::LINEAR));
        }

        Ok(taken)
    }

    fn layouts_of(&self, plane: plane::Handle, format: u32) -> io::Result<Option<Vec<u64>>> {
        let takes_modifiers = self
            .node
            .get_driver_capability(DriverCapability::AddFB2Modifiers)
            .is_ok_and(|takes| takes != NOTHING);
        let told = Properties::of(&self.node, plane)?.value("IN_FORMATS");

        if !takes_modifiers || told == NOTHING {
            return Ok(None);
        }

        let blob = self.node.get_property_blob(told)?;

        Ok(modifiers_of(format, &blob))
    }

    fn described(&self, info: &connector::Info, told: &Properties) -> io::Result<Connector> {
        let edid = match told.value("EDID") {
            NOTHING => None,
            blob => Some(self.node.get_property_blob(blob)?),
        };

        Ok(Connector {
            name: info.to_string(),
            is_connected: info.state() == connector::State::Connected,
            modes: info.modes().iter().map(Mode::of).collect(),
            edid,
            millimetres: info
                .size()
                .map_or_else(Size::default, |(width, height)| Size {
                    width: i32::try_from(width).unwrap_or_default(),
                    height: i32::try_from(height).unwrap_or_default(),
                }),
            has_variable_refresh: told.value("vrr_capable") != NOTHING,
        })
    }
}

pub(crate) fn opened(path: &Path) -> Result<OwnedFd> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map(Into::into)
        .map_err(|source| Error::Open {
            path: path.to_path_buf(),
            source,
        })
}

pub(crate) fn reached_by(
    node: &Node,
    info: &connector::Info,
    handles: &drm::control::ResourceHandles,
) -> io::Result<Vec<usize>> {
    let mut reachable = Vec::new();

    for encoder in info.encoders() {
        let encoder = node.get_encoder(*encoder)?;

        reachable.extend(handles.filter_crtcs(encoder.possible_crtcs()));
    }

    Ok((0..handles.crtcs().len())
        .filter(|place| reachable.contains(&handles.crtcs()[*place]))
        .collect())
}

pub fn cards() -> Result<Vec<PathBuf>> {
    let listing = |source| Error::Listing {
        path: PathBuf::from(FOLDER),
        source,
    };
    let mut found = Vec::new();

    for entry in fs::read_dir(FOLDER).map_err(listing)? {
        let entry = entry.map_err(listing)?;

        if is_primary_node(&entry.file_name().to_string_lossy()) {
            found.push(entry.path());
        }
    }

    found.sort();
    Ok(found)
}

#[derive(Clone, Copy, Debug)]
struct Timing {
    kilohertz: u32,
    across: u16,
    shown: u16,
    total: u16,
    vscan: u16,
    is_doubled: bool,
    is_interlaced: bool,
}

impl Timing {
    fn of(mode: &drm::control::Mode) -> Self {
        Self {
            kilohertz: mode.clock(),
            across: mode.hsync().2,
            shown: mode.size().1,
            total: mode.vsync().2,
            vscan: mode.vscan(),
            is_doubled: mode.flags().contains(ModeFlags::DBLSCAN),
            is_interlaced: mode.flags().contains(ModeFlags::INTERLACE),
        }
    }

    fn period(self) -> Duration {
        const NANOS_OF_A_KILOHERTZ: u64 = 1_000_000;

        let pixels = u64::from(self.across) * u64::from(self.total);
        let scans = u64::from(self.vscan.max(1));
        let doubled = if self.is_doubled { 2 } else { 1 };
        let halved = if self.is_interlaced { 2 } else { 1 };

        (pixels * scans * doubled * NANOS_OF_A_KILOHERTZ)
            .checked_div(u64::from(self.kilohertz) * halved)
            .map_or(Duration::ZERO, Duration::from_nanos)
    }

    fn blank(self) -> Duration {
        let lines = self.total.saturating_sub(self.shown);

        (self.period().as_nanos() * u128::from(lines))
            .checked_div(u128::from(self.total))
            .and_then(|nanos| u64::try_from(nanos).ok())
            .map_or(Duration::ZERO, Duration::from_nanos)
    }
}

fn dithers_for_the_cable(driver: &OsStr) -> bool {
    const THAT_DO: [&str; 2] = ["amdgpu", "nvidia-drm"];

    THAT_DO.into_iter().any(|name| driver == name)
}

fn recolours_the_pointer(driver: &OsStr) -> bool {
    const THAT_DO_NOT: [&str; 3] = ["i915", "xe", "vkms"];

    !THAT_DO_NOT.into_iter().any(|name| driver == name)
}

fn is_primary_node(name: &str) -> bool {
    name.strip_prefix(PRIMARY_NODE).is_some_and(|number| {
        !number.is_empty() && number.chars().all(|digit| digit.is_ascii_digit())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use drm::{
        Device as _,
        buffer::{Buffer, DrmFourcc},
        control::{Device as _, PlaneType, plane},
    };
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use vde_core::{DmaBuf, PlaneLayout, Rect, Size};

    use super::{Card, Timing, dithers_for_the_cable, is_primary_node, recolours_the_pointer};
    use crate::{
        cards,
        node::Properties,
        output::{Laid, Layers, Output, Raised},
        stacking::Rises,
    };

    #[test]
    fn only_a_driver_known_to_dither_for_the_cable_is_trusted_to() {
        for driver in ["amdgpu", "nvidia-drm"] {
            assert!(dithers_for_the_cable(driver.as_ref()), "{driver}");
        }

        for driver in ["i915", "xe", "virtio_gpu", "vkms", ""] {
            assert!(!dithers_for_the_cable(driver.as_ref()), "{driver}");
        }
    }

    #[test]
    fn a_pointer_keeps_its_colours_only_over_cards_known_to_leave_them() {
        for driver in ["i915", "xe", "vkms"] {
            assert!(!recolours_the_pointer(driver.as_ref()), "{driver}");
        }

        for driver in ["amdgpu", "nvidia-drm", ""] {
            assert!(recolours_the_pointer(driver.as_ref()), "{driver}");
        }
    }

    const PLACE: Rect = Rect::new(100, 60, 320, 200);

    fn filled(card: &Card, size: Size, value: u8) -> DmaBuf {
        const READ_AND_WRITE: u32 = 0o2_000_002;

        let whole = (size.width.unsigned_abs(), size.height.unsigned_abs());
        let mut buffer = card
            .node
            .create_dumb_buffer(whole, DrmFourcc::Xrgb8888, 32)
            .unwrap();

        card.node
            .map_dumb_buffer(&mut buffer)
            .unwrap()
            .as_mut()
            .fill(value);

        DmaBuf {
            memory: card
                .node
                .buffer_to_prime_fd(buffer.handle(), READ_AND_WRITE)
                .unwrap(),
            memory_of_colour: None,
            size,
            format: DmaBuf::XRGB8888,
            modifier: DmaBuf::LINEAR,
            planes: vec![PlaneLayout {
                offset: 0,
                stride: buffer.pitch(),
            }],
        }
    }

    pub(crate) fn waits_for_the_flip(card: &Card, output: &Output) {
        let patience = Timespec {
            tv_sec: 5,
            tv_nsec: 0,
        };
        let mut polled = [PollFd::new(card, PollFlags::IN)];

        assert_eq!(poll(&mut polled, Some(&patience)), Ok(1));

        let flips = card.flips().unwrap();

        assert_eq!(flips.len(), 1);
        assert_eq!(flips[0].crtc, output.crtc());
    }

    pub(crate) fn with_a_plane_above() -> (Card, Output) {
        let path = cards().unwrap().pop().unwrap();
        let card = Card::open(&path).unwrap();

        card.node.acquire_master_lock().unwrap();

        let mut output = card.outputs(&|_| Some(0)).unwrap().outputs.remove(0);
        let handles = card.node.resource_handles().unwrap();
        let stack = card.stack(&handles).unwrap();
        let at = |kind| {
            stack
                .stacked
                .iter()
                .position(|plane| plane.kind == kind && plane.lies_on.contains(&0))
                .unwrap()
        };
        let overlay = at(PlaneType::Overlay);

        println!("the planes are {:?}", stack.stacked);

        if stack.stacked[overlay].height.is_none() {
            assert!(output.above.is_none());

            let rises = Rises {
                plane: overlay,
                to: 1,
            };
            let below = (stack.planes[at(PlaneType::Primary)], None);

            output.above = Some(card.raised_plane(rises, &stack, below).unwrap());
        }

        (card, output)
    }

    const FULL_HD: Timing = Timing {
        kilohertz: 148_500,
        across: 2200,
        shown: 1080,
        total: 1125,
        vscan: 0,
        is_doubled: false,
        is_interlaced: false,
    };

    #[test]
    fn the_blank_of_a_mode_is_the_share_of_its_period_that_shows_no_line() {
        assert_eq!(FULL_HD.period(), Duration::from_nanos(16_666_666));
        assert_eq!(FULL_HD.blank(), Duration::from_nanos(666_666));
    }

    #[test]
    fn the_blank_of_an_interlaced_or_repeated_mode_is_that_share_too() {
        let interlaced = Timing {
            kilohertz: 74_250,
            is_interlaced: true,
            ..FULL_HD
        };
        let repeated = Timing {
            is_doubled: true,
            vscan: 2,
            ..FULL_HD
        };

        assert_eq!(interlaced.period(), Duration::from_nanos(16_666_666));
        assert_eq!(interlaced.blank(), Duration::from_nanos(666_666));
        assert_eq!(repeated.blank(), Duration::from_nanos(2_666_666));
    }

    #[test]
    fn a_mode_that_makes_no_sense_has_no_blank() {
        let broken = [
            Timing {
                kilohertz: 0,
                ..FULL_HD
            },
            Timing {
                total: 0,
                ..FULL_HD
            },
            Timing {
                shown: 1200,
                ..FULL_HD
            },
        ];

        for timing in broken {
            assert_eq!(timing.blank(), Duration::ZERO, "{timing:?}");
        }
    }

    #[test]
    #[ignore = "needs a card with overlay planes that nobody uses, such as vkms"]
    fn a_picture_goes_above_the_rest_changes_alone_and_comes_down_again() {
        let (card, mut output) = with_a_plane_above();

        let above = output.above.as_ref().unwrap().plane;
        let lies_on = |plane: plane::Handle| {
            let told = Properties::of(&card.node, plane).unwrap();

            ["CRTC_ID", "FB_ID", "CRTC_X", "CRTC_W"].map(|name| told.value(name))
        };
        let crtc = u64::from(u32::from(output.crtc()));

        let scene = output.picture(&filled(&card, output.size(), 0x20)).unwrap();
        let [first, second] =
            [0x80, 0xc0].map(|value| output.picture_to_raise(&filled(&card, PLACE.size, value)));

        let (first, second) = (first.unwrap(), second.unwrap());
        let laid = |picture| Laid {
            picture,
            pipeline: None,
            ready: None,
            changed: &[],
        };
        let raised = |picture| Raised::At {
            laid: laid(picture),
            area: PLACE,
        };

        let [_, first_number, second_number] =
            [&scene, &first, &second].map(|picture| u64::from(u32::from(picture.handle)));

        assert!(!output.would_raise(laid(&first), PLACE));

        output
            .show(Layers {
                whole: Some(laid(&scene)),
                ..Layers::default()
            })
            .unwrap();
        waits_for_the_flip(&card, &output);

        assert_eq!(lies_on(above)[..2], [0, 0]);
        assert!(output.would_raise(laid(&first), PLACE));
        assert_eq!(lies_on(above)[..2], [0, 0]);

        output
            .show(Layers {
                whole: Some(laid(&scene)),
                raised: raised(&first),
                ..Layers::default()
            })
            .unwrap();
        waits_for_the_flip(&card, &output);

        assert_eq!(lies_on(above), [crtc, first_number, 100, 320]);

        output
            .show(Layers {
                raised: raised(&second),
                ..Layers::default()
            })
            .unwrap();
        waits_for_the_flip(&card, &output);

        assert_eq!(lies_on(above), [crtc, second_number, 100, 320]);

        let scaled = Rect::new(0, 0, 640, 400);
        let takes_scaled = output.would_raise(laid(&first), scaled);
        let is_shown_scaled = output.show(Layers {
            raised: Raised::At {
                laid: laid(&first),
                area: scaled,
            },
            ..Layers::default()
        });

        println!("a scaled picture is taken: {takes_scaled}");

        assert_eq!(is_shown_scaled.is_ok(), takes_scaled);

        if takes_scaled {
            waits_for_the_flip(&card, &output);
        } else {
            assert_eq!(lies_on(above), [crtc, second_number, 100, 320]);
        }

        card.clear_for(&[&output]).unwrap();

        assert_eq!(lies_on(above)[0], crtc);

        output
            .show(Layers {
                whole: Some(laid(&scene)),
                raised: Raised::Nowhere,
                ..Layers::default()
            })
            .unwrap();
        waits_for_the_flip(&card, &output);

        assert_eq!(lies_on(above)[..2], [0, 0]);

        let primary = output.route.plane;
        let seen_across = || Properties::of(&card.node, primary).unwrap().value("SRC_W") >> 16;
        let whole = u64::try_from(output.size().width).unwrap();
        let half = Size {
            width: output.size().width / 2,
            height: output.size().height / 2,
        };
        let smaller = output.picture(&filled(&card, half, 0x40)).unwrap();
        let takes_smaller = output.would_fill(laid(&smaller));
        let is_shown_smaller = output.show(Layers {
            whole: Some(laid(&smaller)),
            ..Layers::default()
        });

        println!("a picture scaled to the whole screen is taken: {takes_smaller}");

        assert_eq!(is_shown_smaller.is_ok(), takes_smaller);

        if takes_smaller {
            waits_for_the_flip(&card, &output);

            assert_eq!(seen_across(), u64::try_from(half.width).unwrap());
            assert!(output.has_only_the_picture_to_change(laid(&smaller)));
            assert!(!output.has_only_the_picture_to_change(laid(&scene)));
        } else {
            assert_eq!(seen_across(), whole);
        }

        output
            .show(Layers {
                raised: raised(&first),
                ..Layers::default()
            })
            .unwrap();
        waits_for_the_flip(&card, &output);
        output.darken().unwrap();

        assert_eq!(lies_on(above)[..2], [0, 0]);

        output
            .show(Layers {
                whole: Some(laid(&scene)),
                ..Layers::default()
            })
            .unwrap();
        waits_for_the_flip(&card, &output);

        assert_eq!(lies_on(above)[..2], [0, 0]);
    }

    #[test]
    fn only_a_primary_node_shows_pictures() {
        assert!(is_primary_node("card0"));
        assert!(is_primary_node("card12"));

        assert!(!is_primary_node("renderD128"));
        assert!(!is_primary_node("card"));
        assert!(!is_primary_node("by-path"));
    }
}
