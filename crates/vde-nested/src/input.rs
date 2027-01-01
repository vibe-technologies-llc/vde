use std::{
    os::fd::{AsFd, BorrowedFd},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use vde_input::{Input, Lights, Manners, PenManner, PlaceInAWindow, Result, TabletDevice};

use crate::outer::Outer;

pub(crate) const INPUTS: &str = "inputs";

pub struct Device(Rc<Outer>);

pub fn nodes() -> Result<Vec<PathBuf>> {
    Ok(vec![PathBuf::from(INPUTS)])
}

impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Device {
    pub const fn over(outer: Rc<Outer>) -> Result<Option<Self>> {
        Ok(Some(Self(outer)))
    }

    pub const fn name(&self) -> &str {
        "the pointer and keys of the desktop"
    }

    pub const fn is_a_touchscreen(&self) -> bool {
        false
    }

    pub const fn tablet_device(&self) -> Option<&TabletDevice> {
        None
    }

    pub const fn lights_up(&mut self, _: Lights) {}

    pub fn holds_the_pointer(&mut self) {
        self.0.holds_the_pointer();
    }

    pub fn lets_go_of_the_pointer(&mut self, places: &[PlaceInAWindow]) {
        self.0.lets_go_of_the_pointer(places);
    }

    pub const fn behaves(&mut self, _: &Manners) {}

    pub const fn draws_by(&mut self, _: PenManner) {}

    pub const fn a_key_was_pressed(&mut self, _: Duration) {}

    pub const fn due(&self) -> Option<Duration> {
        None
    }

    pub const fn inputs_due(&mut self, _: Duration) -> Vec<Input> {
        Vec::new()
    }

    pub fn inputs(&mut self, now: Duration) -> Result<Vec<(Duration, Input)>> {
        let told = std::mem::take(&mut self.0.told().inputs);

        Ok(told.into_iter().map(|input| (now, input)).collect())
    }
}
