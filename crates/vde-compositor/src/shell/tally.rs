use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use wayland_server::Resource;

use super::{
    Shell,
    sandbox::{Guest, Visitor},
};

const MORE_THAN_IT_MAY: &str = "it holds more than a program may";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counts {
    Surfaces,
    Files,
    Doors,
    Icons,
    KibibytesOfIcons,
    StepsOfRegions,
    Sessions,
    BufferParams,
    Feedbacks,
    Callbacks,
    VirtualKeyboards,
}

#[derive(Debug)]
pub struct Held<T> {
    pub raw: T,
    _counted: Option<Counted>,
}

impl<T> Held<T> {
    pub const fn new(raw: T, counted: Option<Counted>) -> Self {
        Self {
            raw,
            _counted: counted,
        }
    }
}

#[derive(Debug)]
pub struct Tally {
    held: [AtomicU32; Counts::KINDS],
    most: [u32; Counts::KINDS],
}

#[derive(Debug)]
pub struct Counted {
    tally: Arc<Tally>,
    counts: Counts,
    amount: u32,
}

impl Counts {
    pub const KINDS: usize = Self::ALL.len();

    const ALL: [Self; 11] = [
        Self::Surfaces,
        Self::Files,
        Self::Doors,
        Self::Icons,
        Self::KibibytesOfIcons,
        Self::StepsOfRegions,
        Self::Sessions,
        Self::BufferParams,
        Self::Feedbacks,
        Self::Callbacks,
        Self::VirtualKeyboards,
    ];

    const fn most(self) -> u32 {
        match self {
            Self::Surfaces | Self::Files | Self::Feedbacks | Self::Callbacks => 4096,
            Self::Doors | Self::VirtualKeyboards => 64,
            Self::Icons | Self::Sessions | Self::BufferParams => 1024,
            Self::KibibytesOfIcons => 128 << 10,
            Self::StepsOfRegions => 64 << 10,
        }
    }
}

impl Tally {
    pub fn up_to(most: [u32; Counts::KINDS]) -> Self {
        Self {
            held: Default::default(),
            most,
        }
    }

    pub fn of(guest: Guest) -> Self {
        const PROGRAMS_OF_THE_X_SERVER: u32 = 8;

        let programs = match guest {
            Guest::X11 => PROGRAMS_OF_THE_X_SERVER,
            Guest::Part | Guest::Helper | Guest::Program | Guest::Sandboxed => 1,
        };

        Self::up_to(Counts::ALL.map(|counts| counts.most() * programs))
    }
}

impl Counted {
    fn nothing_yet(tally: &Arc<Tally>, counts: Counts) -> Self {
        Self {
            tally: Arc::clone(tally),
            counts,
            amount: 0,
        }
    }

    pub fn grow(&mut self, by: u32) {
        self.amount += by;
        self.tally.held[self.counts as usize].fetch_add(by, Ordering::Relaxed);
    }

    pub fn is_too_much(&self) -> bool {
        let at = self.counts as usize;

        self.tally.held[at].load(Ordering::Relaxed) > self.tally.most[at]
    }
}

impl Clone for Counted {
    fn clone(&self) -> Self {
        let mut counted = Self::nothing_yet(&self.tally, self.counts);

        counted.grow(self.amount);
        counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.tally.held[self.counts as usize].fetch_sub(self.amount, Ordering::Relaxed);
    }
}

impl Shell {
    pub(super) fn count(&self, made: &impl Resource, counts: Counts) -> Option<Counted> {
        self.count_as(made, counts, 1)
    }

    pub(super) fn count_as(
        &self,
        made: &impl Resource,
        counts: Counts,
        amount: u32,
    ) -> Option<Counted> {
        let client = made.client()?;
        let visitor = client.get_data::<Visitor>()?;
        let mut counted = Counted::nothing_yet(&visitor.tally, counts);

        counted.grow(amount);

        if counted.is_too_much() {
            self.cut_off_for_holding_too_much(made);
        }

        Some(counted)
    }

    pub(super) fn cut_off_for_holding_too_much(&self, made: &impl Resource) {
        self.cut_off(made, MORE_THAN_IT_MAY);
    }

    pub(super) fn cut_off(&self, made: &impl Resource, why: &str) {
        const NO_MEMORY: u32 = 2;

        let client = made.client();
        let program = client
            .as_ref()
            .and_then(|client| client.get_data::<Visitor>())
            .and_then(|visitor| visitor.program.as_deref());

        tracing::warn!(
            program = program.unwrap_or("?"),
            why,
            "a program is cut off, as it would take from the others"
        );
        made.post_error(NO_MEMORY, why);
    }
}
