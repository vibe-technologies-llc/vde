use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::{
    bytes::Bytes,
    content::Content,
    door::worded,
    error::{Error, Result},
    file::written,
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Seen {
    vault: Bytes,
    saved: u64,
}

impl Seen {
    pub fn of(content: &Content) -> Self {
        Self {
            vault: content.vault.clone(),
            saved: content.saved,
        }
    }

    pub fn read(path: &Path) -> Result<Option<Self>> {
        match fs::read(path) {
            Ok(told) => serde_json::from_slice(&told)
                .map(Some)
                .map_err(|source| Error::NotUnderstood { source }),

            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),

            Err(source) => Err(Error::NotRead {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    pub fn is_kept_at(&self, path: &Path) -> Result<()> {
        written(path, &worded(self)?, |_| Ok(())).map_err(|source| Error::NotWritten {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn is_of_another_or_later_than(&self, content: &Content) -> bool {
        self.vault != content.vault || self.saved > content.saved
    }

    pub const fn saved(&self) -> u64 {
        self.saved
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::Seen;
    use crate::{bytes::Bytes, content::Content};

    #[test]
    fn what_was_seen_last_is_read_again_and_told_from_what_is_older_or_another() {
        let folder = env::temp_dir().join(format!("vde-vault-seen-{}", process::id()));
        let path = folder.join("keyring-seen");
        let saved = |vault: &[u8], saved| {
            let mut content = Content::default();

            content.vault = Bytes::of(vault);
            content.saved = saved;
            content
        };

        assert_eq!(Seen::read(&path).unwrap(), None);

        let seen = Seen::of(&saved(b"one", 7));

        seen.is_kept_at(&path).unwrap();

        assert_eq!(Seen::read(&path).unwrap(), Some(seen.clone()));

        for (content, is_odd) in [
            (saved(b"one", 7), false),
            (saved(b"one", 8), false),
            (saved(b"one", 6), true),
            (saved(b"two", 9), true),
            (Content::default(), true),
        ] {
            assert_eq!(seen.is_of_another_or_later_than(&content), is_odd);
        }

        fs::write(&path, "no mark").unwrap();

        assert!(Seen::read(&path).is_err());

        fs::remove_dir_all(folder).unwrap();
    }
}
