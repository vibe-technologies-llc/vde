mod basket;
mod browse;
mod code;
mod errors;
mod events;
mod ids;
mod landing;
mod people;
mod phone;
mod words;

pub use crate::{
    basket::{Basket, SendAs},
    browse::{BrowseHost, BrowseRoot},
    code::{CodeAbout, code_scheme, read_code, service_type},
    errors::{CodeError, FileError, HookError, PhoneError, StartError, StoreError},
    events::{
        Arrival, Attention, Ended, Offer, PairingFailed, PhoneEvent, PhoneListener, PhoneStore,
        Refusal, StopReason,
    },
    ids::{ComputerId, PictureId, TransferId},
    landing::{ArrivingFile, FileTaker, Hand},
    people::{Computer, Kind, PhoneSettings, Power},
    phone::Phone,
    words::{Notice, NoticeButton, Player, PlayerCommand, PlayerPower, PlayerState, Word},
};

uniffi::setup_scaffolding!();
