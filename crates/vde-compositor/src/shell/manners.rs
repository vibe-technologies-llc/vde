use std::{
    collections::VecDeque,
    fs::File,
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use wayland_protocols::{
    wp::single_pixel_buffer::v1::server::wp_single_pixel_buffer_manager_v1::{
        self, WpSinglePixelBufferManagerV1,
    },
    xdg::{
        activation::v1::server::{
            xdg_activation_token_v1::{self, XdgActivationTokenV1},
            xdg_activation_v1::{self, XdgActivationV1},
        },
        system_bell::v1::server::xdg_system_bell_v1::{self, XdgSystemBellV1},
        xdg_output::zv1::server::{
            zxdg_output_manager_v1::{self, ZxdgOutputManagerV1},
            zxdg_output_v1::{self, ZxdgOutputV1},
        },
    },
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId};

use super::{
    Shell,
    buffer::Buffer,
    density::Density,
    sandbox::Guest,
    screens::{DONE_SINCE, Screen},
    shm,
    surface::SurfaceId,
};

const TOLD_BY_THE_SCREEN_SINCE: u32 = 3;
const NAMED_SINCE: u32 = 2;

#[derive(Debug, Default)]
pub struct Tokens {
    given: VecDeque<String>,
    last_began: Option<Duration>,
}

#[derive(Debug, Default)]
pub struct Token {
    is_used: AtomicBool,
}

impl Tokens {
    const MOST: usize = 64;

    pub(super) fn give(&mut self, is_trusted: bool) -> String {
        let Some(token) = made_up() else {
            return String::new();
        };

        if is_trusted {
            self.given.push_back(token.clone());

            if self.given.len() > Self::MOST {
                self.given.pop_front();
            }
        }

        token
    }

    fn take(&mut self, token: &str) -> bool {
        let known = self.given.iter().position(|given| given == token);

        known.is_some_and(|at| self.given.remove(at).is_some())
    }
}

impl Shell {
    pub(super) fn has_just_begun_a_program(&self) -> bool {
        const JUST: Duration = Duration::from_secs(5);

        self.tokens
            .last_began
            .is_some_and(|began| self.now.saturating_sub(began) < JUST)
    }

    fn may_bring_windows(&self, client: &Client) -> bool {
        let process = |client: &Client| {
            client
                .get_credentials(&self.handle)
                .ok()
                .map(|known| known.pid)
        };
        let typed_into = self
            .seat
            .typed_into
            .and_then(|id| self.surfaces.get(&id))
            .and_then(|surface| surface.raw.client());
        Guest::is_a_part(client)
            || typed_into.is_some_and(|focused| {
                focused.id() == client.id()
                    || process(&focused).is_some_and(|pid| process(client) == Some(pid))
            })
    }
}

pub fn made_up() -> Option<String> {
    let mut random = [0; 16];

    File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut random))
        .ok()?;

    Some(format!("vde-{:032x}", u128::from_ne_bytes(random)))
}

pub fn told(output: &ZxdgOutputV1, screen: &Screen, density: Density, is_new: bool) {
    let area = density.area_in_pixels(screen.area);

    output.logical_position(area.origin.x, area.origin.y);
    output.logical_size(area.size.width, area.size.height);

    if is_new && output.version() >= NAMED_SINCE {
        output.name(screen.shown.name.clone());
    }

    if output.version() < TOLD_BY_THE_SCREEN_SINCE {
        output.done();
    }
}

impl Dispatch<WpSinglePixelBufferManagerV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpSinglePixelBufferManagerV1,
        request: wp_single_pixel_buffer_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wp_single_pixel_buffer_manager_v1::Request::CreateU32RgbaBuffer { id, r, g, b, a } =
            request
        {
            let pixel = [b, g, r, a].map(|part| (part >> 24) as u8);

            data.init(id, Some(Buffer::Written(shm::Buffer::of_one(pixel))));
        }
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZxdgOutputManagerV1,
        request: zxdg_output_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zxdg_output_manager_v1::Request::GetXdgOutput { id, output } = request else {
            return;
        };
        let told_as = data.init(id, ());
        let density = shell.x11.density_for(&told_as);
        let screen = shell
            .screens
            .iter_mut()
            .find(|screen| screen.bound.contains(&output));

        if let Some(screen) = screen {
            told(&told_as, screen, density, true);

            if told_as.version() >= TOLD_BY_THE_SCREEN_SINCE && output.version() >= DONE_SINCE {
                output.done();
            }

            screen.placed.push(told_as);
        }
    }
}

impl Dispatch<ZxdgOutputV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZxdgOutputV1,
        _: zxdg_output_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, output: &ZxdgOutputV1, (): &()) {
        for screen in &mut shell.screens {
            screen.placed.retain(|placed| placed != output);
        }
    }
}

impl Dispatch<XdgActivationV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &XdgActivationV1,
        request: xdg_activation_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_activation_v1::Request::GetActivationToken { id } => {
                data.init(id, Token::default());
            }

            xdg_activation_v1::Request::Activate { token, surface } => {
                let window = surface
                    .data::<SurfaceId>()
                    .and_then(|id| shell.window_of(*id));

                match window {
                    Some(window)
                        if !shell.is_locked()
                            && shell.tokens.take(&token)
                            && shell.may_come_forward(window) =>
                    {
                        shell.bring(window);
                    }

                    _ => shell.wants_to_be_seen(&surface),
                }
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgSystemBellV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &XdgSystemBellV1,
        request: xdg_system_bell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let xdg_system_bell_v1::Request::Ring { surface } = request {
            let window = surface.as_ref().and_then(|surface| {
                shell.wants_to_be_seen(surface);
                surface
                    .data::<SurfaceId>()
                    .and_then(|id| shell.window_of(*id))
            });

            shell.flash_window(window);
        }
    }
}

impl Dispatch<XdgActivationTokenV1, Token> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &XdgActivationTokenV1,
        request: xdg_activation_token_v1::Request,
        token: &Token,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, xdg_activation_token_v1::Request::Destroy) {
            return;
        }

        let is_committed = matches!(request, xdg_activation_token_v1::Request::Commit);
        let was_used = token.is_used.fetch_or(is_committed, Ordering::Relaxed);

        if was_used {
            raw.post_error(
                xdg_activation_token_v1::Error::AlreadyUsed,
                "the token was given already",
            );
        } else if is_committed {
            let is_trusted = shell.may_bring_windows(client);

            if Guest::is_a_part(client) {
                shell.tokens.last_began = Some(shell.now);
            }

            raw.done(shell.tokens.give(is_trusted));
        }
    }
}
