use std::{
    collections::HashMap,
    ffi::{CStr, CString},
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::PathBuf,
};

use drm::control::{
    AtomicCommitFlags, Device as ControlDevice, RawResourceHandle, ResourceHandle,
    atomic::AtomicModeReq,
    property::{self, ValueType},
};

use crate::{
    error::{Error, Result},
    stacking::Height,
};

pub(crate) const NOTHING: u64 = 0;
pub(crate) const HEIGHT: &str = "zpos";

pub(crate) struct Node {
    pub path: PathBuf,
    pub fd: OwnedFd,
}

impl AsFd for Node {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl drm::Device for Node {}

impl ControlDevice for Node {}

impl Node {
    pub fn connectors_failed(&self) -> impl Fn(io::Error) -> Error {
        |source| Error::Connectors {
            path: self.path.clone(),
            source,
        }
    }

    pub fn commit(&self, flags: AtomicCommitFlags, request: AtomicModeReq) -> Result<()> {
        self.atomic_commit(flags, request)
            .map_err(|source| Error::Commit {
                path: self.path.clone(),
                source,
            })
    }
}

pub(crate) struct Properties {
    object: RawResourceHandle,
    known: HashMap<String, (property::Handle, u64)>,
}

impl Properties {
    pub fn of<H: ResourceHandle>(node: &Node, object: H) -> io::Result<Self> {
        let mut known = HashMap::new();

        for (property, value) in &node.get_properties(object)? {
            let told = node.get_property(*property)?;
            let name = told.name().to_string_lossy().into_owned();

            known.insert(name, (*property, *value));
        }

        Ok(Self {
            object: object.into(),
            known,
        })
    }

    pub fn knows(&self, name: &str) -> bool {
        self.known.contains_key(name)
    }

    pub fn choice(&self, node: &Node, name: &str, wanted: &CStr) -> Option<u64> {
        let choices = self.choices(node, name);

        chosen_from(
            choices
                .iter()
                .map(|(name, value)| (name.as_c_str(), *value)),
            wanted,
        )
    }

    pub fn choices(&self, node: &Node, name: &str) -> Vec<(CString, u64)> {
        let told = self
            .known
            .get(name)
            .and_then(|(property, _)| node.get_property(*property).ok());

        match told.as_ref().map(property::Info::value_type) {
            Some(ValueType::Enum(choices)) => choices
                .values()
                .1
                .iter()
                .map(|choice| (choice.name().to_owned(), choice.value()))
                .collect(),

            _ => Vec::new(),
        }
    }

    pub fn chosen(&self, node: &Node, name: &str) -> Option<CString> {
        let now = self.value(name);

        self.choices(node, name)
            .into_iter()
            .find(|(_, value)| *value == now)
            .map(|(name, _)| name)
    }

    pub fn written(
        &self,
        name: &str,
        value: u64,
    ) -> Option<(RawResourceHandle, property::Handle, u64)> {
        let (property, _) = self.known.get(name)?;

        Some((self.object, *property, value))
    }

    pub fn range(&self, node: &Node, name: &str) -> Option<(u64, u64)> {
        let (property, _) = self.known.get(name)?;

        match node.get_property(*property).ok()?.value_type() {
            ValueType::UnsignedRange(least, most) => Some((*least, *most)),
            _ => None,
        }
    }

    pub fn height(&self, node: &Node) -> Option<Height> {
        let (property, now) = self.known.get(HEIGHT)?;
        let told = node.get_property(*property).ok()?;
        let ValueType::UnsignedRange(least, most) = told.value_type() else {
            return None;
        };

        Some(Height {
            now: *now,
            reaches: told.mutable().then_some((*least, *most)),
        })
    }

    pub fn value(&self, name: &str) -> u64 {
        self.known.get(name).map_or(NOTHING, |(_, value)| *value)
    }

    pub fn set(&self, request: &mut AtomicModeReq, values: &[(&'static str, u64)]) -> Result<()> {
        for (name, value) in values {
            let (property, _) = self.known.get(*name).ok_or(Error::NoProperty { name })?;

            request.add_raw_property(self.object, *property, *value);
        }

        Ok(())
    }

    pub fn set_if_known(&self, request: &mut AtomicModeReq, values: &[(&'static str, u64)]) {
        for (name, value) in values {
            if let Some((property, _)) = self.known.get(*name) {
                request.add_raw_property(self.object, *property, *value);
            }
        }
    }
}

pub(crate) fn chosen_from<'a>(
    choices: impl IntoIterator<Item = (&'a CStr, u64)>,
    wanted: &CStr,
) -> Option<u64> {
    choices
        .into_iter()
        .find(|(name, _)| *name == wanted)
        .map(|(_, value)| value)
}
