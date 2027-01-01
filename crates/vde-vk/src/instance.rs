use std::{ffi::CStr, rc::Rc};

use ash::{Entry, vk};
use vde_core::DeviceNumber;

use crate::{
    adapter::{Adapter, Extension, Kind},
    device::Device,
    error::{Error, Op, Result},
    priority::Priority,
    version::{BASELINE, Version},
};

const NAME: &CStr = c"vde";
const BEFORE_VERSIONS_COULD_BE_ASKED: u32 = vk::API_VERSION_1_0;

pub(crate) struct Loaded {
    pub raw: ash::Instance,
    pub loader: Entry,
}

impl Drop for Loaded {
    fn drop(&mut self) {
        unsafe { self.raw.destroy_instance(None) };
    }
}

pub struct Instance {
    loaded: Rc<Loaded>,
}

impl Instance {
    pub fn open() -> Result<Self> {
        let loader = unsafe { Entry::load() }.map_err(|source| Error::LoaderMissing {
            source: Box::new(source),
        })?;
        let offered = unsafe { loader.try_enumerate_instance_version() }
            .map_err(Op::AskingTheLoaderItsVersion.failed())?
            .unwrap_or(BEFORE_VERSIONS_COULD_BE_ASKED);
        let found = Version::unpacked(offered);

        if found < BASELINE {
            return Err(Error::LoaderTooOld {
                found,
                needed: BASELINE,
            });
        }

        let application = vk::ApplicationInfo::default()
            .application_name(NAME)
            .engine_name(NAME)
            .api_version(BASELINE.packed());
        let asked = vk::InstanceCreateInfo::default().application_info(&application);
        let raw = unsafe { loader.create_instance(&asked, None) }
            .map_err(Op::CreatingTheInstance.failed())?;

        Ok(Self {
            loaded: Rc::new(Loaded { raw, loader }),
        })
    }

    pub fn adapters(&self) -> Result<Vec<Adapter>> {
        self.devices()?
            .into_iter()
            .map(|device| self.adapter(device))
            .collect()
    }

    pub fn device(&self, adapter: &Adapter, priority: Priority) -> Result<Device> {
        Device::open(&self.loaded, self.found(adapter)?, adapter, priority)
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub fn device_without_a_node(&self, adapter: &Adapter) -> Result<Device> {
        Device::open_without_a_node(&self.loaded, self.found(adapter)?, adapter)
    }

    pub fn device_to_draw(&self, adapter: &Adapter) -> Result<Device> {
        Device::open_to_draw(&self.loaded, self.found(adapter)?, adapter)
    }

    pub fn device_that_films(&self, adapter: &Adapter) -> Result<Device> {
        Device::open_to_film(&self.loaded, self.found(adapter)?, adapter)
    }

    pub fn device_for_a_film(&self, adapter: &Adapter) -> Result<Device> {
        match self.device_that_films(adapter) {
            Err(Error::FilmsNothing { .. }) => self.device(adapter, Priority::Ordinary),
            opened => opened,
        }
    }

    fn found(&self, adapter: &Adapter) -> Result<vk::PhysicalDevice> {
        for device in self.devices()? {
            if self.adapter(device)?.uuid == adapter.uuid {
                return Ok(device);
            }
        }

        Err(Error::DeviceGone {
            name: adapter.name.clone(),
        })
    }

    fn devices(&self) -> Result<Vec<vk::PhysicalDevice>> {
        unsafe { self.loaded.raw.enumerate_physical_devices() }.map_err(Op::ListingDevices.failed())
    }

    fn adapter(&self, device: vk::PhysicalDevice) -> Result<Adapter> {
        let raw = &self.loaded.raw;
        let offered = unsafe { raw.enumerate_device_extension_properties(device) }
            .map_err(Op::ListingExtensions.failed())?;
        let is_offered = |wanted: &Extension| {
            offered
                .iter()
                .any(|offered| offered.extension_name_as_c_str() == Ok(wanted.name()))
        };
        let has_a_node = is_offered(&Extension::DrmNode);

        let mut identity = vk::PhysicalDeviceIDProperties::default();
        let mut node = vk::PhysicalDeviceDrmPropertiesEXT::default();
        let mut driver = vk::PhysicalDeviceDriverProperties::default();

        let mut asked = vk::PhysicalDeviceProperties2::default()
            .push_next(&mut identity)
            .push_next(&mut driver);

        if has_a_node {
            asked = asked.push_next(&mut node);
        }

        unsafe { raw.get_physical_device_properties2(device, &mut asked) };

        let properties = asked.properties;

        Ok(Adapter {
            driver: told_of_the_driver(
                driver.driver_name_as_c_str().unwrap_or_default(),
                driver.driver_info_as_c_str().unwrap_or_default(),
            ),
            name: properties
                .device_name_as_c_str()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            kind: Kind::of(properties.device_type),
            version: Version::unpacked(properties.api_version),
            missing: Extension::TO_SHOW
                .into_iter()
                .filter(|wanted| !is_offered(wanted))
                .collect(),
            uuid: identity.device_uuid,
            card: number_of(node.has_primary, node.primary_major, node.primary_minor),
            render: number_of(node.has_render, node.render_major, node.render_minor),
        })
    }
}

fn told_of_the_driver(name: &CStr, info: &CStr) -> String {
    let (name, info) = (name.to_string_lossy(), info.to_string_lossy());

    if info.starts_with("Mesa") {
        info.into_owned()
    } else {
        format!("{name} {info}").trim().to_owned()
    }
}

fn number_of(is_there: vk::Bool32, major: i64, minor: i64) -> Option<DeviceNumber> {
    if is_there == vk::FALSE {
        return None;
    }

    Some(DeviceNumber {
        major: major.try_into().ok()?,
        minor: minor.try_into().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::Instance;
    use crate::{Adapter, Priority, Standing};

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_device_asked_to_go_first_opens_whatever_is_answered() {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();

        for adapter in adapters
            .iter()
            .filter(|found| Adapter::can_draw_the_desktop(found))
        {
            let ahead = instance.device(adapter, Priority::High).unwrap();
            let in_turn = instance.device(adapter, Priority::Ordinary).unwrap();

            println!("{} answered {:?}", adapter.name, ahead.standing());

            assert_ne!(ahead.standing(), Standing::Ordinary);
            assert_eq!(in_turn.standing(), Standing::Ordinary);
        }
    }
}
