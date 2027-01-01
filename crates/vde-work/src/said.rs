use std::io;

use serde::{Deserialize, Serialize};

pub mod path {
    use std::{
        ffi::{OsStr, OsString},
        path::{Path, PathBuf},
    };

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(path: &Path, into: S) -> Result<S::Ok, S::Error> {
        let path: &OsStr = path.as_os_str();

        path.serialize(into)
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<PathBuf, D::Error> {
        OsString::deserialize(from).map(PathBuf::from)
    }
}

pub mod maybe_path {
    use std::{
        ffi::{OsStr, OsString},
        path::PathBuf,
    };

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(path: &Option<PathBuf>, into: S) -> Result<S::Ok, S::Error> {
        path.as_deref()
            .map(|path| -> &OsStr { path.as_os_str() })
            .serialize(into)
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<OsString>::deserialize(from)?.map(PathBuf::from))
    }
}

pub mod bytes {
    use std::sync::Arc;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(bytes: &Arc<[u8]>, into: S) -> Result<S::Ok, S::Error> {
        bytes.as_ref().serialize(into)
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Arc<[u8]>, D::Error> {
        Vec::deserialize(from).map(Arc::from)
    }
}

pub mod paths {
    use std::{
        ffi::{OsStr, OsString},
        path::PathBuf,
    };

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(paths: &[PathBuf], into: S) -> Result<S::Ok, S::Error> {
        into.collect_seq(paths.iter().map(|path| -> &OsStr { path.as_os_str() }))
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Vec<PathBuf>, D::Error> {
        let paths: Vec<OsString> = Vec::deserialize(from)?;

        Ok(paths.into_iter().map(PathBuf::from).collect())
    }
}

pub mod secret {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use vde_core::Secret;

    pub fn serialize<S: Serializer>(secret: &Option<Secret>, into: S) -> Result<S::Ok, S::Error> {
        secret.as_ref().map(Secret::reveal).serialize(into)
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Option<Secret>, D::Error> {
        Ok(Option::<String>::deserialize(from)?.map(Secret::new))
    }
}

pub fn heard<T: for<'a> Deserialize<'a>>(mut source: impl io::Read) -> io::Result<T> {
    let mut bytes = Vec::new();

    source.read_to_end(&mut bytes)?;
    postcard::from_bytes(&bytes).map_err(io::Error::other)
}

pub fn told(what: &impl Serialize, mut to: impl io::Write) -> io::Result<()> {
    let bytes = postcard::to_stdvec(what).map_err(io::Error::other)?;

    to.write_all(&bytes)?;
    to.flush()
}
