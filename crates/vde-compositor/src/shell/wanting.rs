use std::{
    collections::{HashMap, HashSet},
    fmt, mem,
    time::Duration,
};

use vde_config::Power;
use wayland_server::{Client, Resource, backend::ClientId};

use super::Shell;

const ASKED_AT_ONCE: usize = 32;
const WAITING_AT_MOST: usize = 64;
const A_YES_WAITS: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Once,
    WhileItRuns,
}

type Then = Box<dyn FnOnce(&mut Shell, bool)>;

struct Held {
    client: ClientId,
    then: Then,
}

struct Wanted {
    number: u32,
    program: String,
    power: Power,
    askers: Vec<ClientId>,
    held: Vec<Held>,
}

#[derive(Default)]
pub struct Wanting {
    pending: Vec<Wanted>,
    given: HashMap<(ClientId, Power), Span>,
    refused: HashSet<(ClientId, Power)>,
    passes: HashMap<(String, Power), (Span, Duration)>,
    last: u32,
}

impl Span {
    pub const fn of(said: u32) -> Option<Self> {
        match said {
            1 => Some(Self::Once),
            2 => Some(Self::WhileItRuns),
            _ => None,
        }
    }
}

impl Wanted {
    fn waits_for(&mut self, client: ClientId, then: Option<Then>) -> Option<Then> {
        if !self.askers.contains(&client) && self.askers.len() < WAITING_AT_MOST {
            self.askers.push(client.clone());
        }

        match then {
            Some(then) if self.held.len() < WAITING_AT_MOST => {
                self.held.push(Held { client, then });
                None
            }

            then => then,
        }
    }
}

impl fmt::Debug for Wanting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Wanting")
            .field("pending", &self.pending.len())
            .field("given", &self.given)
            .finish_non_exhaustive()
    }
}

impl Wanting {
    pub fn has_given(&self, client: &ClientId, power: Power) -> bool {
        self.given.contains_key(&(client.clone(), power))
    }

    fn settled(
        &mut self,
        client: &ClientId,
        program: &str,
        power: Power,
        now: Duration,
    ) -> Option<bool> {
        let key = (client.clone(), power);

        if self.given.get(&key) == Some(&Span::WhileItRuns) {
            return Some(true);
        }

        if self.refused.contains(&key) {
            return Some(false);
        }

        let (span, until) = self.passes.remove(&(program.to_owned(), power))?;

        (now <= until).then(|| {
            self.given.insert(key, span);
            true
        })
    }

    fn waiting(&mut self, client: &ClientId, power: Power) -> Option<&mut Wanted> {
        self.pending.iter_mut().find(|wanted| {
            wanted.power == power && wanted.held.iter().any(|held| held.client == *client)
        })
    }
}

impl Shell {
    pub(super) fn gives_or_asks<I: Resource>(
        &mut self,
        client: &Client,
        then: impl FnOnce(&mut Self, bool) + 'static,
    ) {
        match self.offering.would_ask(client, I::interface().name) {
            Some((program, power)) => {
                let asker = client.clone();
                let noted = move |shell: &mut Self, may| {
                    if may {
                        shell.notes_a_use(&asker, I::interface().name);
                    }

                    then(shell, may);
                };

                self.asks_the_person_for(client.id(), program, power, Some(Box::new(noted)));
            }

            None => {
                let may = self.gives::<I>(client);

                then(self, may);
            }
        }
    }

    pub(super) fn after_the_question<I: Resource>(
        &mut self,
        client: &Client,
        then: impl FnOnce(&mut Self, bool) + 'static,
    ) {
        let waiting = Power::behind(I::interface().name)
            .and_then(|power| self.offering.wanting.waiting(&client.id(), power));

        match waiting {
            Some(wanted) => {
                if let Some(then) = wanted.waits_for(client.id(), Some(Box::new(then))) {
                    then(self, false);
                }
            }

            None => {
                let may = self.lets::<I>(client);

                then(self, may);
            }
        }
    }

    pub(super) fn asks_the_person_for(
        &mut self,
        client: ClientId,
        program: String,
        power: Power,
        then: Option<Then>,
    ) -> Option<bool> {
        let now = self.now;
        let wanting = &mut self.offering.wanting;

        if let Some(may) = wanting.settled(&client, &program, power, now) {
            if let Some(then) = then {
                then(self, may);
            }

            return Some(may);
        }

        let known = wanting
            .pending
            .iter_mut()
            .find(|wanted| wanted.program == program && wanted.power == power);

        if let Some(wanted) = known {
            if let Some(then) = wanted.waits_for(client, then) {
                then(self, false);
            }

            return None;
        }

        let number = wanting.last.wrapping_add(1);
        let is_asked = wanting.pending.len() < ASKED_AT_ONCE
            && self.leaves.tells_of_a_want(number, &program, power);

        if !is_asked {
            if let Some(then) = then {
                then(self, false);
            }

            return Some(false);
        }

        let mut wanted = Wanted {
            number,
            program,
            power,
            askers: Vec::new(),
            held: Vec::new(),
        };

        let unheld = wanted.waits_for(client, then);

        wanting.last = number;
        wanting.pending.push(wanted);

        if let Some(then) = unheld {
            then(self, false);
        }

        None
    }

    pub(super) fn is_answered(&mut self, number: u32, said: Option<Span>) {
        let wanting = &mut self.offering.wanting;
        let Some(at) = wanting
            .pending
            .iter()
            .position(|wanted| wanted.number == number)
        else {
            return;
        };

        let wanted = wanting.pending.remove(at);

        match said {
            Some(span) => {
                for held in &wanted.held {
                    wanting
                        .given
                        .insert((held.client.clone(), wanted.power), span);
                }

                if wanted.held.is_empty() {
                    let until = self.now + A_YES_WAITS;

                    wanting
                        .passes
                        .insert((wanted.program, wanted.power), (span, until));
                }
            }

            None => wanting.refused.extend(
                wanted
                    .askers
                    .into_iter()
                    .map(|client| (client, wanted.power)),
            ),
        }

        for held in wanted.held {
            (held.then)(self, said.is_some());
        }
    }

    pub(super) fn tells_what_is_wanted(&self) {
        for wanted in &self.offering.wanting.pending {
            self.leaves
                .tells_of_a_want(wanted.number, &wanted.program, wanted.power);
        }
    }

    pub(super) fn settles_what_was_wanted(&mut self) {
        let (settled, pending): (Vec<_>, Vec<_>) = mem::take(&mut self.offering.wanting.pending)
            .into_iter()
            .partition(|wanted| {
                self.offering
                    .is_said_without_asking(&wanted.program, wanted.power)
            });

        self.offering.wanting.pending = pending;

        for wanted in settled {
            let may = self.offering.would_allow(&wanted.program, wanted.power);

            for held in wanted.held {
                (held.then)(self, may);
            }
        }
    }

    pub(super) fn refuses_what_nobody_answers(&mut self) {
        for wanted in mem::take(&mut self.offering.wanting.pending) {
            for held in wanted.held {
                (held.then)(self, false);
            }
        }
    }

    pub(super) fn forget_what_the_gone_wanted(&mut self) {
        let clients = self.handle.backend_handle();
        let is_there = |client: &ClientId| clients.get_client_data(client.clone()).is_ok();
        let wanting = &mut self.offering.wanting;

        wanting.given.retain(|(client, _), _| is_there(client));
        wanting.refused.retain(|(client, _)| is_there(client));

        for wanted in &mut wanting.pending {
            wanted.askers.retain(is_there);
            wanted.held.retain(|held| is_there(&held.client));
        }
    }
}
