use std::sync::Arc;

use parking_lot::Mutex;
use vde_core::{Point, Scale, Size, Turn};
use wayland_protocols_wlr::output_management::v1::server::{
    zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{AdaptiveSyncState, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::ZwlrOutputModeV1,
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_output::Transform,
};

use super::{
    Shell,
    offering::{Audience, Withdrawn},
};

const NAMED_SINCE: u32 = 2;
const VARIES_SINCE: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadMode {
    pub size: Size,
    pub millihertz: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub name: String,
    pub model: Option<String>,
    pub millimetres: Size,
    pub modes: Vec<HeadMode>,
    pub shown: Option<HeadShown>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadShown {
    pub mode: usize,
    pub turned: Turn,
    pub scale: Scale,
    pub varies: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeadWish {
    pub is_on: bool,
    pub mode: Option<HeadMode>,
    pub at: Option<Point>,
    pub turned: Option<Turn>,
    pub scale: Option<f64>,
    pub varies: Option<bool>,
}

#[derive(Debug)]
pub struct WishedHeads {
    pub heads: Vec<(String, HeadWish)>,
    asked: ZwlrOutputConfigurationV1,
}

#[derive(Debug, Default)]
pub struct Heads {
    known: Vec<Head>,
    serial: u32,
    managers: Vec<Manager>,
    wished: Vec<WishedHeads>,
}

#[derive(Debug)]
struct Manager {
    raw: ZwlrOutputManagerV1,
    heads: Vec<Told>,
}

#[derive(Debug)]
struct Told {
    head: Head,
    raw: ZwlrOutputHeadV1,
    modes: Vec<ZwlrOutputModeV1>,
}

#[derive(Debug, Default)]
pub struct Drafted {
    serial: u32,
    heads: Vec<(String, Arc<Mutex<HeadWish>>)>,
    is_used: bool,
}

impl WishedHeads {
    pub fn was_done(self, is_done: bool) {
        if is_done {
            self.asked.succeeded();
        } else {
            self.asked.failed();
        }
    }
}

impl Shell {
    pub fn knows_the_heads(&mut self, heads: Vec<Head>) {
        if self.heads.known == heads && self.heads.serial > 0 {
            return;
        }

        self.heads.known = heads;
        self.tell_the_heads();
    }

    pub(super) fn tell_the_heads(&mut self) {
        self.heads.serial = self.next_serial();

        let mut managers = std::mem::take(&mut self.heads.managers);

        for manager in &mut managers {
            self.tell_a_manager(manager);
        }

        self.heads.managers = managers;
    }

    pub fn wished_heads(&mut self) -> Vec<WishedHeads> {
        std::mem::take(&mut self.heads.wished)
    }

    pub(super) fn take_back_the_arranging(&mut self) {
        let managers = std::mem::take(&mut self.heads.managers);
        let (kept, refused): (Vec<Manager>, Vec<Manager>) = managers
            .into_iter()
            .partition(|manager| self.still_lets::<ZwlrOutputManagerV1>(&manager.raw));

        self.heads.managers = kept;

        for manager in refused {
            for told in &manager.heads {
                for mode in &told.modes {
                    mode.finished();
                }

                told.raw.finished();
            }

            manager.raw.done(self.heads.serial);
            self.offering
                .withdraw(self.now, Withdrawn::Arranger(manager.raw));
        }

        let wished = std::mem::take(&mut self.heads.wished);
        let (kept, refused): (Vec<WishedHeads>, Vec<WishedHeads>) = wished
            .into_iter()
            .partition(|wished| self.still_lets::<ZwlrOutputManagerV1>(&wished.asked));

        self.heads.wished = kept;

        for wished in refused {
            wished.was_done(false);
        }
    }

    fn tell_a_manager(&self, manager: &mut Manager) {
        let Some(client) = manager.raw.client() else {
            return;
        };
        let (kept, gone): (Vec<Told>, Vec<Told>) = std::mem::take(&mut manager.heads)
            .into_iter()
            .partition(|told| {
                self.heads.known.iter().any(|head| {
                    (&head.name, &head.model, &head.modes)
                        == (&told.head.name, &told.head.model, &told.head.modes)
                })
            });

        for told in gone {
            for mode in &told.modes {
                mode.finished();
            }

            told.raw.finished();
        }

        manager.heads = kept;

        for head in &self.heads.known {
            let known = manager
                .heads
                .iter()
                .position(|told| told.head.name == head.name);
            let at = match known {
                Some(at) => at,

                None => {
                    let Some(told) = self.introduced(&client, &manager.raw, head) else {
                        continue;
                    };

                    manager.heads.push(told);
                    manager.heads.len() - 1
                }
            };

            self.tell_a_head(&mut manager.heads[at], head);
        }

        manager.raw.done(self.heads.serial);
    }

    fn introduced(
        &self,
        client: &Client,
        manager: &ZwlrOutputManagerV1,
        head: &Head,
    ) -> Option<Told> {
        let version = manager.version();
        let raw: ZwlrOutputHeadV1 = client
            .create_resource::<_, String, Self>(&self.handle, version, head.name.clone())
            .ok()?;
        let model = head.model.clone().unwrap_or_else(|| head.name.clone());
        let mut modes = Vec::new();

        manager.head(&raw);
        raw.name(head.name.clone());
        raw.description(format!("{model} ({})", head.name));

        if head.millimetres.width > 0 {
            raw.physical_size(head.millimetres.width, head.millimetres.height);
        }

        if version >= NAMED_SINCE {
            raw.model(model);
        }

        for (at, mode) in head.modes.iter().enumerate() {
            let told: ZwlrOutputModeV1 = client
                .create_resource::<_, HeadMode, Self>(&self.handle, version.min(3), *mode)
                .ok()?;

            raw.mode(&told);
            told.size(mode.size.width, mode.size.height);
            told.refresh(mode.millihertz);

            if at == 0 {
                told.preferred();
            }

            modes.push(told);
        }

        Some(Told {
            head: head.clone(),
            raw,
            modes,
        })
    }

    fn tell_a_head(&self, told: &mut Told, head: &Head) {
        let raw = &told.raw;

        raw.enabled(head.shown.is_some().into());

        if let Some(shown) = head.shown {
            if let Some(mode) = told.modes.get(shown.mode) {
                raw.current_mode(mode);
            }

            if let Some(area) = self.area_of(&head.name) {
                raw.position(area.origin.x, area.origin.y);
            }

            raw.transform(transform_of(shown.turned));
            raw.scale(shown.scale.factor());

            if let Some(varies) = shown.varies.filter(|_| raw.version() >= VARIES_SINCE) {
                raw.adaptive_sync(if varies {
                    AdaptiveSyncState::Enabled
                } else {
                    AdaptiveSyncState::Disabled
                });
            }
        }

        told.head = head.clone();
    }

    fn is_shown_somewhere(&self, name: &str, wish: &HeadWish) -> bool {
        !wish.is_on
            || self.heads.known.iter().any(|head| {
                head.name == name && wish.mode.is_none_or(|mode| head.modes.contains(&mode))
            })
    }
}

impl GlobalDispatch<ZwlrOutputManagerV1, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: New<ZwlrOutputManagerV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let raw = data.init(new, ());

        shell.gives_or_asks::<ZwlrOutputManagerV1>(client, move |shell, may| {
            if !raw.is_alive() {
                return;
            }

            if !may {
                raw.done(shell.heads.serial);
                shell.offering.withdraw(shell.now, Withdrawn::Arranger(raw));
                return;
            }

            let mut manager = Manager {
                raw,
                heads: Vec::new(),
            };

            shell.tell_a_manager(&mut manager);
            shell.heads.managers.push(manager);
        });
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwlrOutputManagerV1,
        request: zwlr_output_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_output_manager_v1::Request::CreateConfiguration { id, serial } => {
                data.init(
                    id,
                    Mutex::new(Drafted {
                        serial,
                        ..Drafted::default()
                    }),
                );
            }

            zwlr_output_manager_v1::Request::Stop => {
                shell.heads.managers.retain(|manager| manager.raw != *raw);
                shell.offering.keeps_back(raw);
                raw.finished();
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrOutputManagerV1, (): &()) {
        shell.heads.managers.retain(|manager| manager.raw != *raw);
        shell.offering.keeps_back(raw);
    }
}

impl Dispatch<ZwlrOutputHeadV1, String> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputHeadV1,
        _: wayland_protocols_wlr::output_management::v1::server::zwlr_output_head_v1::Request,
        _: &String,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputModeV1, HeadMode> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputModeV1,
        _: wayland_protocols_wlr::output_management::v1::server::zwlr_output_mode_v1::Request,
        _: &HeadMode,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, Mutex<Drafted>> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwlrOutputConfigurationV1,
        request: zwlr_output_configuration_v1::Request,
        drafted: &Mutex<Drafted>,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_v1::{Error, Request};

        let mut drafted = drafted.lock();

        let is_over = drafted.is_used && !matches!(request, Request::Destroy);
        let mut said = |head: &ZwlrOutputHeadV1, is_on| {
            let name = head.data::<String>().cloned().unwrap_or_default();
            let wish = Arc::new(Mutex::new(HeadWish {
                is_on,
                ..HeadWish::default()
            }));
            let is_first = !drafted.heads.iter().any(|(known, _)| *known == name);

            if is_first {
                drafted.heads.push((name, Arc::clone(&wish)));
            } else {
                raw.post_error(Error::AlreadyConfiguredHead, "the head was said already");
            }

            wish
        };

        match request {
            Request::EnableHead { id, head } => {
                let wish = said(&head, true);

                data.init(id, wish);
            }

            Request::DisableHead { head } => {
                said(&head, false);
            }

            Request::Apply | Request::Test if !is_over => {
                let is_complete = shell
                    .heads
                    .known
                    .iter()
                    .all(|head| drafted.heads.iter().any(|(name, _)| *name == head.name));
                let heads: Vec<(String, HeadWish)> = drafted
                    .heads
                    .iter()
                    .map(|(name, wish)| (name.clone(), *wish.lock()))
                    .collect();
                let can_be_done = heads.iter().any(|(_, wish)| wish.is_on)
                    && heads
                        .iter()
                        .all(|(name, wish)| shell.is_shown_somewhere(name, wish));

                drafted.is_used = true;

                let is_refused = !shell.lets::<ZwlrOutputManagerV1>(client);

                if is_refused || drafted.serial != shell.heads.serial {
                    raw.cancelled();
                } else if !is_complete {
                    raw.post_error(Error::UnconfiguredHead, "a head was left out");
                } else if !can_be_done {
                    raw.failed();
                } else if matches!(request, Request::Test) {
                    raw.succeeded();
                } else {
                    shell.heads.wished.push(WishedHeads {
                        heads,
                        asked: raw.clone(),
                    });
                }
            }

            _ => {}
        }

        if is_over {
            raw.post_error(Error::AlreadyUsed, "this was asked for already");
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, Arc<Mutex<HeadWish>>> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        raw: &ZwlrOutputConfigurationHeadV1,
        request: zwlr_output_configuration_head_v1::Request,
        wish: &Arc<Mutex<HeadWish>>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_head_v1::{Error, Request};

        let mut wish = wish.lock();

        let is_first = match request {
            Request::SetMode { mode } => match mode.data::<HeadMode>() {
                Some(mode) => wish.mode.replace(*mode).is_none(),
                None => return,
            },

            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => wish
                .mode
                .replace(HeadMode {
                    size: Size { width, height },
                    millihertz: refresh,
                })
                .is_none(),

            Request::SetPosition { x, y } => wish.at.replace(Point { x, y }).is_none(),

            Request::SetTransform { transform } => {
                let Some(turn) = transform.into_result().ok().and_then(turn_of) else {
                    raw.post_error(Error::InvalidTransform, "no screen is turned like that");
                    return;
                };

                wish.turned.replace(turn).is_none()
            }

            Request::SetScale { scale } if !scale.is_finite() || scale <= 0.0 => {
                raw.post_error(Error::InvalidScale, "nothing would be seen");
                return;
            }

            Request::SetScale { scale } => wish.scale.replace(scale).is_none(),

            Request::SetAdaptiveSync { state } => match state.into_result() {
                Ok(state) => wish
                    .varies
                    .replace(state == AdaptiveSyncState::Enabled)
                    .is_none(),

                Err(_) => {
                    raw.post_error(Error::InvalidAdaptiveSyncState, "it varies or it does not");
                    return;
                }
            },

            _ => return,
        };

        if !is_first {
            raw.post_error(Error::AlreadySet, "that was said already");
        }
    }
}

pub const fn transform_of(turn: Turn) -> Transform {
    match turn {
        Turn::Upright => Transform::Normal,
        Turn::Quarter => Transform::_90,
        Turn::Half => Transform::_180,
        Turn::ThreeQuarters => Transform::_270,
    }
}

const fn turn_of(transform: Transform) -> Option<Turn> {
    match transform {
        Transform::Normal => Some(Turn::Upright),
        Transform::_90 => Some(Turn::Quarter),
        Transform::_180 => Some(Turn::Half),
        Transform::_270 => Some(Turn::ThreeQuarters),
        _ => None,
    }
}
