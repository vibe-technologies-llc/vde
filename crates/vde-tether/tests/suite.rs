#[path = "suite/between.rs"]
mod between;
#[cfg(unix)]
#[path = "suite/browse.rs"]
mod browse;
#[path = "suite/files.rs"]
mod files;
#[path = "suite/lines.rs"]
mod lines;
#[path = "suite/measures.rs"]
mod measures;
#[path = "suite/pairing.rs"]
mod pairing;
#[path = "suite/sides.rs"]
mod sides;
#[path = "suite/strangers.rs"]
mod strangers;
