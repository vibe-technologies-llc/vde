use std::{
    os::fd::{AsFd, BorrowedFd},
    path::Path,
    rc::Rc,
};

pub use crate::error::{Error, Result};
use crate::{input::INPUTS, kms::WINDOWS, outer::Outer};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum DeviceId {
    Windows,
    Inputs,
}

pub struct Taken {
    pub id: DeviceId,
    pub fd: Rc<Outer>,
    pub is_active: bool,
}

pub enum Event {
    GivenUp { device: DeviceId },
    NotGivenBack { device: DeviceId, error: Error },
    Gone { device: DeviceId },
    Back { device: DeviceId, fd: Rc<Outer> },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plugged {
    pub inputs: bool,
    pub screens: bool,
    pub leases: bool,
}

pub struct Seat;

pub struct Control(Rc<Outer>);

pub struct Plugs(Rc<Outer>);

impl DeviceId {
    pub fn of(path: &Path) -> Result<Self> {
        match path.to_str() {
            Some(WINDOWS) => Ok(Self::Windows),
            Some(INPUTS) => Ok(Self::Inputs),
            _ => Err(Error::NothingOpen),
        }
    }
}

impl Seat {
    pub const fn current() -> Result<Self> {
        Ok(Self)
    }

    pub fn controlled(&self) -> Result<Control> {
        Outer::opened().map(Control)
    }
}

impl AsFd for Control {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Control {
    pub fn take(&self, path: &Path) -> Result<Taken> {
        Ok(Taken {
            id: DeviceId::of(path)?,
            fd: Rc::clone(&self.0),
            is_active: true,
        })
    }

    pub const fn let_go(&self, _: DeviceId) -> Result<()> {
        Ok(())
    }

    pub const fn switch_to(&self, _: u32) -> Result<()> {
        Ok(())
    }

    pub fn events(&self) -> Result<Vec<Event>> {
        self.0.hear()?;
        Ok(Vec::new())
    }

    pub fn was_closed(&self) -> bool {
        self.0.told().is_over
    }
}

impl AsFd for Plugs {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Plugs {
    pub fn watched() -> Result<Self> {
        Outer::here().map(Self)
    }

    pub fn news(&self) -> Plugged {
        Plugged {
            inputs: false,
            screens: std::mem::take(&mut self.0.told().has_other_screens),
            leases: false,
        }
    }
}
