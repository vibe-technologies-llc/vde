use std::io;

use rustix::thread::{CapabilitySet, CapabilitySets, set_capabilities};
use vde_traffic::Counter;
use vde_work::{TrafficTrouble, serve_traffic};

pub fn told() -> vde_work::Result<()> {
    serve_traffic(io::stdin(), io::stdout(), |person| {
        let mut counter = Counter::of_the_programs_of(person).map_err(not_counted)?;

        keeps_only_what_reading_takes().map_err(|_| TrafficTrouble::NotCounted)?;

        Ok(move || counter.read().map_err(not_counted))
    })
}

fn keeps_only_what_reading_takes() -> rustix::io::Result<()> {
    set_capabilities(
        None,
        CapabilitySets {
            effective: CapabilitySet::BPF,
            permitted: CapabilitySet::BPF,
            inheritable: CapabilitySet::empty(),
        },
    )
}

fn not_counted(error: vde_traffic::Error) -> TrafficTrouble {
    eprintln!("vde-helper: the network of apps is not counted: {error:?}");
    TrafficTrouble::NotCounted
}
