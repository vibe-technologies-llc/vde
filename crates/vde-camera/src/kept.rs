use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};
use vde_toolkit::config::replaced;

use crate::error::{Error, Result};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct OfACamera {
    pub size: Option<[i32; 2]>,
    pub rate: Option<u32>,
    pub microphone: Option<String>,
    pub knobs: Vec<(u32, i32)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Kept {
    #[serde(rename = "mirrored")]
    pub is_mirrored: bool,
    #[serde(rename = "saved-mirrored")]
    pub saves_mirrored: bool,
    pub timer: u32,
    #[serde(rename = "films")]
    pub takes_films: bool,
    pub camera: Option<String>,
    pub hints: u32,
    pub cameras: BTreeMap<String, OfACamera>,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            is_mirrored: true,
            saves_mirrored: false,
            timer: 0,
            takes_films: false,
            camera: None,
            hints: 0,
            cameras: BTreeMap::new(),
        }
    }
}

impl OfACamera {
    pub fn turns(&mut self, knob: u32, value: i32) {
        match self.knobs.iter_mut().find(|(known, _)| *known == knob) {
            Some((_, kept)) => *kept = value,
            None => self.knobs.push((knob, value)),
        }
    }
}

impl Kept {
    pub fn read_from(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml_edit::de::from_str(&text).map_err(|source| Error::NotUnderstood {
                path: path.to_path_buf(),
                source: Box::new(source),
            }),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(Error::NotRead {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    pub fn written_to(&self, path: &Path) -> Result<()> {
        let text = toml_edit::ser::to_string(self).map_err(|source| Error::NotSaid {
            source: Box::new(source),
        })?;

        replaced(path, &text).map_err(|source| Error::NotWritten {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn of(&mut self, camera: &str) -> &mut OfACamera {
        self.cameras.entry(camera.to_owned()).or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::Kept;
    use crate::error::Error;

    #[test]
    fn what_was_chosen_is_read_again_and_a_broken_file_is_told_of() {
        let folder = env::temp_dir().join(format!("vde-camera-kept-{}", process::id()));
        let path = folder.join("camera");

        assert_eq!(Kept::read_from(&path).unwrap(), Kept::default());

        let mut kept = Kept {
            is_mirrored: false,
            saves_mirrored: true,
            timer: 10,
            takes_films: true,
            camera: Some("v4l2_input.desk".to_owned()),
            hints: 2,
            ..Kept::default()
        };

        let of = kept.of("v4l2_input.desk");

        of.size = Some([1280, 720]);
        of.rate = Some(30);
        of.microphone = Some("Desk camera".to_owned());
        of.turns(7, 40);
        of.turns(9, 1);
        of.turns(7, 41);
        kept.written_to(&path).unwrap();

        assert_eq!(Kept::read_from(&path).unwrap(), kept);
        assert_eq!(kept.of("v4l2_input.desk").knobs, [(7, 41), (9, 1)]);

        fs::write(&path, "timer = [").unwrap();

        assert!(matches!(
            Kept::read_from(&path),
            Err(Error::NotUnderstood { .. })
        ));

        fs::remove_dir_all(folder).unwrap();
    }
}
