use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io,
    os::{fd::OwnedFd, unix::fs::FileExt},
};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_config::Switcher;
use vde_core::{Picture, Pixels, Size};
use vde_protocol::server::vde_icons_v1::{self, VdeIconsV1};
use vde_wm::WindowId;
use wayland_protocols::xdg::toplevel_icon::v1::server::{
    xdg_toplevel_icon_manager_v1::{self, XdgToplevelIconManagerV1},
    xdg_toplevel_icon_v1::{self, XdgToplevelIconV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_buffer::WlBuffer,
};

use super::{
    Shell,
    buffer::Buffer,
    offering::Audience,
    overview::SIDE_OF_AN_ICON,
    shm,
    surface::SurfaceId,
    tally::{Counted, Counts},
    window::Toplevel,
};

type Wanted = (String, u32);

const LARGEST: i32 = 512;
const LARGEST_READ: i32 = 2048;
const MOST_PICTURES: usize = 32;
pub(super) const SENT_ICON: u32 = 64;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct IconId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconPicture {
    pub picture: Picture,
    pub side: u32,
    pub scale: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowIcon {
    pub name: Option<String>,
    pub pictures: Vec<IconPicture>,
    pub is_a_last_resort: bool,
}

#[derive(Debug)]
struct Staged {
    raw: WlBuffer,
    entry: IconPicture,
    _counted: Option<Counted>,
}

#[derive(Debug)]
struct Building {
    raw: XdgToplevelIconV1,
    name: Option<String>,
    staged: Vec<Staged>,
    is_immutable: bool,
    _counted: Option<Counted>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Icon {
    IsAskedFor,
    Missing,
    Found(Picture),
}

#[derive(Debug, Default)]
pub struct Icons {
    finders: Vec<VdeIconsV1>,
    known: HashMap<Wanted, Icon>,
    met: HashSet<String>,
    games: HashSet<String>,
    building: HashMap<IconId, Building>,
}

impl WindowIcon {
    pub fn for_want_of_another(side: u32, pixels: OwnedFd) -> Option<Self> {
        let length = side as i32;
        let picture = read(
            pixels,
            side,
            Size {
                width: length,
                height: length,
            },
        );

        Some(Self {
            name: None,
            pictures: vec![IconPicture {
                picture: picture.ok()??,
                side,
                scale: 1,
            }],
            is_a_last_resort: true,
        })
    }

    pub fn best_for(&self, side: u32) -> Option<Picture> {
        let larger = self
            .pictures
            .iter()
            .filter(|entry| entry.side >= side)
            .min_by_key(|entry| entry.side);
        let best = larger.or_else(|| self.pictures.iter().max_by_key(|entry| entry.side))?;

        Some(best.picture.clone())
    }

    fn is_empty(&self) -> bool {
        self.name.is_none() && self.pictures.is_empty()
    }
}

impl Building {
    fn snapshot(&self) -> Option<WindowIcon> {
        let icon = WindowIcon {
            name: self.name.clone(),
            pictures: self
                .staged
                .iter()
                .map(|staged| staged.entry.clone())
                .collect(),
            is_a_last_resort: false,
        };

        (!icon.is_empty()).then_some(icon)
    }
}

impl Icons {
    fn ask(&mut self, name: &str, side: u32) {
        let Some(finder) = self.finders.last() else {
            return;
        };

        self.known
            .entry((name.to_owned(), side))
            .or_insert_with(|| {
                finder.wanted(name.to_owned(), side);
                Icon::IsAskedFor
            });
    }

    fn ask_for(&mut self, toplevel: &Toplevel, sides: &[u32]) {
        let named = toplevel.icon.as_ref().and_then(|icon| icon.name.as_deref());

        if let Some(name) = named {
            for side in sides {
                self.ask(name, *side);
            }
        }

        let has_pictures = toplevel
            .icon
            .as_ref()
            .is_some_and(|icon| !icon.pictures.is_empty() && !icon.is_a_last_resort);
        let is_named = named.is_some_and(|name| !self.is_missing(name));

        if !toplevel.app_id.is_empty() && !has_pictures && !is_named {
            for side in sides {
                self.ask(&toplevel.app_id, *side);
            }
        }
    }

    pub(super) fn meet(&mut self, app_id: &str) {
        const MOST: usize = 4096;

        let Some(finder) = self.finders.last() else {
            return;
        };

        if !app_id.is_empty() && self.met.len() < MOST && !self.met.contains(app_id) {
            finder.met(app_id.to_owned());
            self.met.insert(app_id.to_owned());
        }
    }

    pub(super) fn is_a_game(&self, app_id: &str) -> bool {
        self.games.contains(app_id)
    }

    pub fn may_have(&self, name: &str) -> bool {
        !name.is_empty()
            && !self.is_missing(name)
            && self.known.keys().any(|(known, _)| known == name)
    }

    pub fn is_missing(&self, name: &str) -> bool {
        !name.is_empty()
            && self
                .known
                .iter()
                .any(|((known, _), icon)| known == name && *icon == Icon::Missing)
    }

    pub fn of(&self, name: &str, side: u32) -> Option<Picture> {
        match self.known.get(&(name.to_owned(), side))? {
            Icon::Found(picture) => Some(picture.clone()),
            Icon::IsAskedFor | Icon::Missing => None,
        }
    }
}

impl Shell {
    pub(super) fn let_find_icons(&mut self, finder: VdeIconsV1) {
        self.icons.finders.push(finder);
        self.icons.known.retain(|_, icon| *icon != Icon::IsAskedFor);
        self.ask_for_icons();
        self.meet_the_programs();
    }

    fn meet_the_programs(&mut self) {
        self.icons.met.clear();

        for toplevel in self.toplevels.values() {
            self.icons.meet(&toplevel.app_id);
        }
    }

    fn knows_the_game(&mut self, app_id: String) {
        for toplevel in self
            .toplevels
            .values_mut()
            .filter(|toplevel| toplevel.app_id == app_id)
        {
            toplevel.is_named_like_a_game = true;
        }

        self.icons.games.insert(app_id);
        self.is_stale = true;
    }

    pub(super) fn ask_for_icons(&mut self) {
        self.ask_for_icons_on_the_bars();
        self.ask_for_icons_of_the_switcher();

        if self.is_seen_from_above() {
            self.ask_for_icons_from_above();
        }
    }

    fn ask_for_icons_of_the_switcher(&mut self) {
        let sides: &[i32] = match self.switched_by {
            Switcher::Pictures => &[16, 32],
            Switcher::Icons => &[48],
        };
        let sides: Vec<u32> = self
            .screens
            .iter()
            .flat_map(|screen| {
                sides
                    .iter()
                    .map(|side| screen.shown.scale.to_physical(*side).unsigned_abs())
            })
            .collect();

        for toplevel in self.toplevels.values() {
            self.icons.ask_for(toplevel, &sides);
        }
    }

    fn ask_for_icons_from_above(&mut self) {
        for screen in &self.screens {
            let side = screen.shown.scale.to_physical(SIDE_OF_AN_ICON) as u32;

            for toplevel in self.toplevels.values() {
                self.icons.ask_for(toplevel, &[side]);
            }
        }
    }

    fn ask_for_icons_on_the_bars(&mut self) {
        let looks = self.looks_with_an_icon();

        if looks.is_empty() {
            return;
        }

        let sides: Vec<u32> = self
            .screens
            .iter()
            .map(|screen| screen.shown.scale.factor() as f32)
            .flat_map(|scale| {
                looks
                    .iter()
                    .map(move |look| look.side_of_an_icon(scale) as u32)
            })
            .collect();
        let titled = self
            .toplevels
            .values()
            .filter(|toplevel| toplevel.wants_a_bar);

        for toplevel in titled {
            self.icons.ask_for(toplevel, &sides);
        }
    }

    pub(super) fn may_have_an_icon(&self, toplevel: &Toplevel) -> bool {
        if let Some(custom) = &toplevel.icon {
            if let Some(name) = custom.name.as_deref()
                && self.icons.may_have(name)
            {
                return true;
            }

            if !custom.pictures.is_empty() {
                return true;
            }
        }

        self.icons.may_have(&toplevel.app_id)
    }

    pub fn icon_of_frame(&self, frame: SurfaceId, side: u32) -> Option<Picture> {
        let window = self.window_framed_by(frame)?;
        let toplevel = self.toplevels.get(&window)?;

        self.icon_of_toplevel(toplevel, side)
    }

    fn icon_of_toplevel(&self, toplevel: &Toplevel, side: u32) -> Option<Picture> {
        if let Some(custom) = &toplevel.icon {
            if custom.is_a_last_resort
                && !toplevel.app_id.is_empty()
                && !self.icons.is_missing(&toplevel.app_id)
            {
                return self.icons.of(&toplevel.app_id, side);
            }

            if let Some(name) = custom.name.as_deref() {
                if let Some(picture) = self.icons.of(name, side) {
                    return Some(picture);
                }

                if let Some(picture) = custom.best_for(side) {
                    return Some(picture);
                }

                if !self.icons.is_missing(name) {
                    return None;
                }
            } else if let Some(picture) = custom.best_for(side) {
                return Some(picture);
            }
        }

        self.icons.of(&toplevel.app_id, side)
    }

    pub(super) fn icon_buffer_destroyed(&mut self, raw: &WlBuffer) {
        for building in self.icons.building.values() {
            if building.staged.iter().any(|staged| staged.raw == *raw) {
                building.raw.post_error(
                    xdg_toplevel_icon_v1::Error::NoBuffer,
                    "the buffer of an icon went away before the icon did",
                );
            }
        }
    }

    fn knows_the_icon(&mut self, wanted: Wanted, icon: Icon) {
        let is_missing = icon == Icon::Missing;

        if self.icons.known.insert(wanted, icon.clone()) != Some(icon) {
            self.is_stale = true;

            if is_missing {
                self.ask_for_icons();
            }
        }
    }
}

impl GlobalDispatch<XdgToplevelIconManagerV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<XdgToplevelIconManagerV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        const SIZES: [i32; 5] = [16, 24, 32, 48, 64];

        let manager = data.init(new, ());

        for size in SIZES {
            manager.icon_size(size);
        }

        manager.done();
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<XdgToplevelIconManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &XdgToplevelIconManagerV1,
        request: xdg_toplevel_icon_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_toplevel_icon_manager_v1::Request::CreateIcon { id } => {
                let icon_id = IconId(shell.next_number());
                let raw = data.init(id, icon_id);
                let counted = shell.count(&raw, Counts::Icons);

                shell.icons.building.insert(
                    icon_id,
                    Building {
                        raw,
                        name: None,
                        staged: Vec::new(),
                        is_immutable: false,
                        _counted: counted,
                    },
                );
            }

            xdg_toplevel_icon_manager_v1::Request::SetIcon { toplevel, icon } => {
                let snapshot = icon.and_then(|icon| {
                    let id = icon.data::<IconId>()?;
                    let building = shell.icons.building.get_mut(id)?;

                    building.is_immutable = true;
                    building.snapshot()
                });

                if let Some(&window) = toplevel.data::<WindowId>()
                    && let Some(surface) = shell
                        .toplevels
                        .get(&window)
                        .and_then(|toplevel| shell.surfaces.get_mut(&toplevel.surface))
                {
                    surface.pending.icon = Some(snapshot);
                }
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgToplevelIconV1, IconId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgToplevelIconV1,
        request: xdg_toplevel_icon_v1::Request,
        id: &IconId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_toplevel_icon_v1::Request::SetName { icon_name } => {
                let Some(building) = shell.icons.building.get_mut(id) else {
                    return;
                };

                if building.is_immutable {
                    raw.post_error(
                        xdg_toplevel_icon_v1::Error::Immutable,
                        "the icon was given to a window already",
                    );
                    return;
                }

                building.name = Some(icon_name).filter(|name| is_a_name(name));
            }

            xdg_toplevel_icon_v1::Request::AddBuffer { buffer, scale } => {
                let Some(building) = shell.icons.building.get(id) else {
                    return;
                };

                if building.is_immutable {
                    raw.post_error(
                        xdg_toplevel_icon_v1::Error::Immutable,
                        "the icon was given to a window already",
                    );
                    return;
                }

                let Some(Some(Buffer::Written(shm))) = buffer.data::<Option<Buffer>>() else {
                    raw.post_error(
                        xdg_toplevel_icon_v1::Error::InvalidBuffer,
                        "an icon must lie in shared memory",
                    );
                    return;
                };

                if !shm.is_for_windows() {
                    raw.post_error(
                        xdg_toplevel_icon_v1::Error::InvalidBuffer,
                        "an icon must be in 8-bit sRGB",
                    );
                    return;
                }

                if scale < 1 || shm.size.width != shm.size.height {
                    raw.post_error(
                        xdg_toplevel_icon_v1::Error::InvalidBuffer,
                        "an icon must be square and have a positive scale",
                    );
                    return;
                }

                if shm.size.width > LARGEST_READ {
                    return;
                }

                let Ok(picture) = read_buffer(shm) else {
                    raw.post_error(
                        xdg_toplevel_icon_v1::Error::InvalidBuffer,
                        "the icon pixels could not be read",
                    );
                    return;
                };

                let side = picture.size.width as u32;
                let counted =
                    shell.count_as(raw, Counts::KibibytesOfIcons, kibibytes_of(picture.size));

                let staged = Staged {
                    raw: buffer,
                    entry: IconPicture {
                        picture,
                        side,
                        scale,
                    },
                    _counted: counted,
                };
                let Some(building) = shell.icons.building.get_mut(id) else {
                    return;
                };

                if let Some(existing) = building
                    .staged
                    .iter_mut()
                    .find(|known| known.entry.side == side && known.entry.scale == scale)
                {
                    *existing = staged;
                } else if building.staged.len() < MOST_PICTURES {
                    building.staged.push(staged);
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, _: &XdgToplevelIconV1, id: &IconId) {
        shell.icons.building.remove(id);
    }
}

impl Dispatch<VdeIconsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeIconsV1,
        request: vde_icons_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_icons_v1::Request::Show {
                app_id,
                side,
                width,
                height,
                pixels,
            } => {
                let icon = match read(pixels, side, Size { width, height }) {
                    Ok(Some(picture)) => Icon::Found(picture),
                    Ok(None) => Icon::Missing,

                    Err(error) => {
                        tracing::warn!(
                            app_id,
                            error = &error as &dyn std::error::Error,
                            "an icon could not be read"
                        );
                        Icon::Missing
                    }
                };

                shell.knows_the_icon((app_id, side), icon);
            }

            vde_icons_v1::Request::ShowNone { app_id, side } => {
                shell.knows_the_icon((app_id, side), Icon::Missing);
            }

            vde_icons_v1::Request::IsAGame { app_id } if shell.icons.met.contains(&app_id) => {
                shell.knows_the_game(app_id);
            }

            vde_icons_v1::Request::Forget => {
                shell.icons.known.clear();
                shell.ask_for_icons();
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeIconsV1, (): &()) {
        shell.icons.finders.retain(|finder| finder != raw);
    }
}

const fn kibibytes_of(size: Size) -> u32 {
    const PIXELS_OF_A_KIBIBYTE: u32 = 256;

    (size.width.unsigned_abs() * size.height.unsigned_abs()).div_ceil(PIXELS_OF_A_KIBIBYTE)
}

fn is_a_name(name: &str) -> bool {
    const LONGEST: usize = 256;

    !name.is_empty() && name.len() <= LONGEST && !name.contains('/')
}

pub(super) fn held(picture: &Picture) -> io::Result<File> {
    let memory = File::from(memfd_create("icon", MemfdFlags::CLOEXEC)?);

    memory.write_all_at(&picture.bytes, 0)?;
    Ok(memory)
}

fn read(memory: OwnedFd, side: u32, size: Size) -> io::Result<Option<Picture>> {
    let within = 1..=side.min(LARGEST as u32) as i32;

    if !within.contains(&size.width) || !within.contains(&size.height) {
        return Ok(None);
    }

    let mut pixels = Pixels::clear(size);

    File::from(memory).read_exact_at(&mut pixels.bytes, 0)?;
    Ok(Some(pixels.into()))
}

fn read_buffer(buffer: &shm::Buffer) -> io::Result<Picture> {
    let mut pixels = Pixels::clear(buffer.size);
    let row_bytes = buffer.size.width.unsigned_abs() as usize * Pixels::BYTES_OF_ONE;

    if buffer.stride as usize == row_bytes {
        buffer.read(0, &mut pixels.bytes)?;
    } else {
        for (row, slice) in pixels.bytes.chunks_exact_mut(row_bytes).enumerate() {
            buffer.read(row as u32, slice)?;
        }
    }

    if !buffer.has_alpha {
        for pixel in pixels.bytes.as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>().0 {
            pixel[3] = u8::MAX;
        }
    }

    while pixels.size.width > LARGEST {
        pixels = pixels.halved();
    }

    Ok(pixels.into())
}

#[cfg(test)]
mod tests {
    use super::is_a_name;

    #[test]
    fn a_window_names_an_icon_and_never_a_file() {
        assert!(is_a_name("document-edit"));
        assert!(!is_a_name("/dev/zero"));
        assert!(!is_a_name("../secret"));
        assert!(!is_a_name(""));
        assert!(!is_a_name(&"a".repeat(300)));
    }
}
