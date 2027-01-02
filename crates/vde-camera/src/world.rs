use std::{any::Any, path::PathBuf, sync::Arc};

use vde_core::Maps;
use vde_eye::{Eye, Frame, Order, Portal, Sight, Surroundings};
use vde_filming::Hears;
use vde_status::{Device, Ear, Mixer};

use crate::{
    error::Result,
    filming::{Coders, of_this_computer},
};

pub type Told<T> = Box<dyn Fn(T) + Send>;

pub trait Sees {
    fn order(&self, order: Order);

    fn newest(&self) -> Option<Frame>;
}

pub trait World {
    fn eye(&self, told: Told<Sight>) -> Result<Box<dyn Sees>>;

    fn microphones(&self, told: Told<Vec<Device>>) -> Box<dyn Any>;

    fn coders(&self) -> Coders;

    fn ears(&self, source: Option<u32>) -> Vec<Hears>;
}

pub struct Real {
    pub maps: &'static dyn Maps,
}

impl Sees for Eye {
    fn order(&self, order: Order) {
        self.order(order);
    }

    fn newest(&self) -> Option<Frame> {
        self.newest()
    }
}

impl World for Real {
    fn eye(&self, told: Told<Sight>) -> Result<Box<dyn Sees>> {
        const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

        let around = Surroundings {
            program: "vde-camera",
            maps: self.maps,
            processes: PathBuf::from("/proc"),
            devices: PathBuf::from("/dev"),
            patience: PATIENCE,
        };
        let eye = Eye::opened(Box::new(Portal::for_program("vde-camera")), around, told)?;

        Ok(Box::new(eye))
    }

    fn microphones(&self, told: Told<Vec<Device>>) -> Box<dyn Any> {
        Box::new(Mixer::watched(move |sound| {
            told(sound.map(|sound| sound.inputs).unwrap_or_default());
            true
        }))
    }

    fn coders(&self) -> Coders {
        Arc::clone(&of_this_computer())
    }

    fn ears(&self, source: Option<u32>) -> Vec<Hears> {
        let ear = source.map_or(Ear::Microphone, Ear::Source);

        vec![Box::new(move |hears| {
            if let Err(error) = ear.listens(hears) {
                eprintln!("vde-camera: {ear:?} is not heard: {error}");
            }
        })]
    }
}
