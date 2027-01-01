use vde_config::Power;
use vde_protocol::server::vde_captures_v1::{self, VdeCapturesV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{Shell, capture::Source, sandbox::Guest, wanting::Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Awaited,
    Given,
    Refused,
}

#[derive(Debug)]
struct Asked {
    number: u32,
    client: ClientId,
    process: u32,
    leave: Leave,
}

#[derive(Debug, Default)]
pub struct Leaves {
    needs_none: bool,
    keeper: Option<VdeCapturesV1>,
    asked: Vec<Asked>,
    last: u32,
}

impl Leaves {
    pub fn tells_of_a_refusal(&self, program: Option<&str>, power: Power) {
        if let Some(keeper) = &self.keeper {
            keeper.refused(
                program.unwrap_or_default().to_owned(),
                power.key().to_owned(),
            );
        }
    }

    pub fn tells_of_a_use(&self, program: &str, power: Power) {
        if let Some(keeper) = &self.keeper {
            keeper.used(program.to_owned(), power.key().to_owned());
        }
    }

    pub fn tells_of_a_want(&self, number: u32, program: &str, power: Power) -> bool {
        let Some(keeper) = &self.keeper else {
            return false;
        };

        keeper.wanted(number, program.to_owned(), power.key().to_owned());
        true
    }
}

impl Shell {
    pub fn asks_before_a_capture(&mut self, asks: bool) {
        self.leaves.needs_none = !asks;
        self.the_leaves_have_changed();
    }

    pub(super) fn leave_of(&self, client: &Client, source: &Source) -> Option<Leave> {
        if self.leaves.needs_none {
            return Some(Leave::Given);
        }

        match Guest::of(client) {
            Some(Guest::Part) => return Some(Leave::Given),

            Some(Guest::Helper) => {
                return Some(if self.was_let_in_to(client, source) {
                    Leave::Given
                } else {
                    Leave::Refused
                });
            }

            _ => {}
        }

        self.leaves
            .asked
            .iter()
            .find(|asked| asked.client == client.id())
            .map(|asked| asked.leave)
    }

    pub(super) fn may_see(&self, client: &Client, source: &Source) -> bool {
        self.leave_of(client, source) == Some(Leave::Given)
    }

    pub(super) fn asks_for_leave(&mut self, client: &Client, source: &Source) -> Leave {
        if let Some(leave) = self.leave_of(client, source) {
            return leave;
        }

        let process = client
            .get_credentials(&self.handle)
            .ok()
            .and_then(|known| u32::try_from(known.pid).ok())
            .unwrap_or_default();

        self.leaves.last = self.leaves.last.wrapping_add(1);

        let asked = Asked {
            number: self.leaves.last,
            client: client.id(),
            process,
            leave: Leave::Awaited,
        };

        if let Some(keeper) = &self.leaves.keeper {
            keeper.asked(asked.number, process);
        }

        self.leaves.asked.push(asked);
        Leave::Awaited
    }

    pub(super) fn takes_the_leave_of(&mut self, client: &ClientId) {
        let known = self
            .leaves
            .asked
            .iter_mut()
            .find(|asked| asked.client == *client);

        if let Some(asked) = known {
            asked.leave = Leave::Refused;
        }
    }

    pub(super) fn is_answered_for_by(&mut self, keeper: VdeCapturesV1) {
        for asked in &self.leaves.asked {
            keeper.asked(asked.number, asked.process);
        }

        self.leaves.keeper = Some(keeper);

        for (program, power) in self.offering.refused() {
            self.leaves.tells_of_a_refusal(program, power);
        }

        for (program, power) in self.offering.used() {
            self.leaves.tells_of_a_use(program, power);
        }

        self.tells_what_is_wanted();
    }

    pub(super) fn forget_who_left(&mut self) {
        let clients = self.handle.backend_handle();
        let left = self.leaves.asked.extract_if(.., |asked| {
            clients.get_client_data(asked.client.clone()).is_err()
        });

        for asked in left {
            if let Some(keeper) = &self.leaves.keeper {
                keeper.left(asked.number);
            }
        }

        self.passes
            .forget_who_left(|client| clients.get_client_data(client.clone()).is_ok());
    }

    fn is_answered_for(&mut self, number: u32, may: u32) {
        let known = self
            .leaves
            .asked
            .iter_mut()
            .find(|known| known.number == number);

        if let Some(known) = known {
            known.leave = if may == 0 {
                Leave::Refused
            } else {
                Leave::Given
            };
            self.the_leaves_have_changed();
        }
    }

    fn the_leaves_have_changed(&mut self) {
        self.take_back_the_captures();
        self.offer_what_was_waited_for();
    }
}

impl Dispatch<VdeCapturesV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeCapturesV1,
        request: vde_captures_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if shell.leaves.keeper.as_ref() != Some(raw) {
            return;
        }

        match request {
            vde_captures_v1::Request::Answer { asked, may } => shell.is_answered_for(asked, may),

            vde_captures_v1::Request::AnswerWanted { asked, span } => {
                shell.is_answered(asked, Span::of(span));
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeCapturesV1, (): &()) {
        if shell
            .leaves
            .keeper
            .take_if(|keeper| keeper == raw)
            .is_some()
        {
            shell.refuses_what_nobody_answers();
        }
    }
}
