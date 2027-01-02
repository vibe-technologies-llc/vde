mod error;
mod types;
mod wire;

pub use crate::{
    error::{Error, Result},
    types::{
        Battery, CodeEnd, CodeShown, Device, DeviceKey, DeviceKind, Power, Powers, Refusal, Reply,
        Request, State, Transfer, TransferDirection, TransferId, TransferStage,
    },
    wire::{Client, Gate, LONGEST_MESSAGE, Line, VERSION, Watching, door, opened_door},
};

pub const PORT: u16 = 23833;
