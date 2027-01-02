use vde_core::{Rect, Size};
use vde_protocol::server::{
    vde_pass_v1::{self, VdePassV1},
    vde_passes_v1::{self, VdePassesV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, backend::ClientId,
};

use super::{
    Shell,
    capture::{ScreenRegion, Source},
    manners::made_up,
    offering::Audience,
    sandbox::Guest,
    toplevels::identifier_of,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Sees {
    Everything,
    Only(Source),
}

#[derive(Debug)]
struct Pass {
    raw: VdePassV1,
    key: String,
    sees: Vec<Sees>,
    process: Option<i32>,
    entered: Vec<ClientId>,
    is_given_back: bool,
}

#[derive(Debug, Default)]
pub struct Passes(Vec<Pass>);

impl Sees {
    fn holds(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Everything, _) => true,
            (Self::Only(ours), Self::Only(theirs)) => ours.holds(theirs),
            (Self::Only(_), Self::Everything) => false,
        }
    }
}

impl Passes {
    fn let_in(&self, client: &ClientId, sees: &Sees) -> bool {
        self.0
            .iter()
            .filter(|pass| pass.entered.contains(client))
            .flat_map(|pass| &pass.sees)
            .any(|held| held.holds(sees))
    }

    fn enters(&mut self, client: ClientId, process: i32, key: &str) {
        let known = self.0.iter_mut().find(|pass| {
            pass.key == key
                && pass
                    .process
                    .map_or(!pass.is_given_back, |known| known == process)
        });

        if let Some(pass) = known {
            pass.process = Some(process);
            pass.entered.push(client);
        }
    }

    pub fn forget_who_left(&mut self, is_here: impl Fn(&ClientId) -> bool) {
        for pass in &mut self.0 {
            pass.entered.retain(&is_here);
        }

        self.0
            .retain(|pass| !pass.is_given_back || !pass.entered.is_empty());
    }
}

impl Shell {
    pub(super) fn was_let_in_to(&self, client: &Client, source: &Source) -> bool {
        self.passes
            .let_in(&client.id(), &Sees::Only(source.clone()))
    }

    fn may_hand_on(&self, client: &Client, sees: &Sees) -> bool {
        Guest::is_a_part(client) || self.passes.let_in(&client.id(), sees)
    }
}

impl GlobalDispatch<VdePassesV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdePassesV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdePassesV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &VdePassesV1,
        request: vde_passes_v1::Request,
        (): &(),
        handle: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_passes_v1::Request::Make { id } => {
                let raw = data.init(id, ());
                let Some(key) = made_up() else {
                    return;
                };

                raw.key(key.clone());
                shell.passes.0.push(Pass {
                    raw,
                    key,
                    sees: Vec::new(),
                    process: None,
                    entered: Vec::new(),
                    is_given_back: false,
                });
            }

            vde_passes_v1::Request::Enter { key } => {
                if let Ok(known) = client.get_credentials(handle) {
                    shell.passes.enters(client.id(), known.pid, &key);
                }
            }

            _ => {}
        }
    }
}

impl Dispatch<VdePassV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &VdePassV1,
        request: vde_pass_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let sees = match request {
            vde_pass_v1::Request::AllowEverything => Some(Sees::Everything),

            vde_pass_v1::Request::AllowScreen { name } => Some(Sees::Only(Source::Screen(name))),

            vde_pass_v1::Request::AllowWindow { identifier } => shell
                .toplevels
                .keys()
                .find(|window| identifier_of(**window) == identifier)
                .map(|window| Sees::Only(Source::Window(*window))),

            vde_pass_v1::Request::AllowRegion {
                screen,
                of_width,
                of_height,
                x,
                y,
                width,
                height,
            } => Some(Sees::Only(Source::Region(ScreenRegion {
                screen,
                of: Size {
                    width: of_width,
                    height: of_height,
                },
                part: Rect::new(x, y, width, height),
            }))),

            _ => None,
        };
        let Some(sees) = sees.filter(|sees| shell.may_hand_on(client, sees)) else {
            return;
        };

        if let Some(pass) = shell.passes.0.iter_mut().find(|pass| pass.raw == *raw) {
            pass.sees.push(sees);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdePassV1, (): &()) {
        if let Some(pass) = shell.passes.0.iter_mut().find(|pass| pass.raw == *raw) {
            pass.is_given_back = true;
        }

        shell
            .passes
            .0
            .retain(|pass| !pass.is_given_back || !pass.entered.is_empty());
    }
}
