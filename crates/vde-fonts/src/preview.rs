use std::{
    env,
    fs::{self, DirBuilder},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use vde_core::FontFile;
use vde_faces::{Candidate, CandidateStatus, InstallPlan};

#[derive(Clone, Debug, Default)]
pub struct Previews {
    files: Vec<Option<FontFile>>,
    _folder: Option<Arc<Folder>>,
}

#[derive(Debug)]
struct Folder(PathBuf);

impl Previews {
    pub fn of(plan: &InstallPlan) -> Self {
        env::var_os("XDG_RUNTIME_DIR")
            .filter(|folder| !folder.is_empty())
            .and_then(|folder| Self::within(Path::new(&folder), plan).ok())
            .unwrap_or_default()
    }

    pub fn within(runtime_folder: &Path, plan: &InstallPlan) -> io::Result<Self> {
        const MOST_TOGETHER: usize = 64 * 1024 * 1024;

        let folder = Folder::new_in(runtime_folder)?;
        let mut left = MOST_TOGETHER;

        let files = plan
            .candidates
            .iter()
            .enumerate()
            .map(|(place, candidate)| {
                left = left.checked_sub(candidate.bytes.len())?;
                written(candidate, &folder.0.join(place.to_string()))
            })
            .collect();

        Ok(Self {
            files,
            _folder: Some(Arc::new(folder)),
        })
    }

    pub fn file(&self, place: usize) -> Option<&FontFile> {
        self.files.get(place)?.as_ref()
    }
}

impl Folder {
    fn new_in(runtime_folder: &Path) -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);

        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = runtime_folder.join(format!("vde-fonts-{}-{count}", process::id()));

        DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn written(candidate: &Candidate, path: &Path) -> Option<FontFile> {
    let faces = match &candidate.status {
        CandidateStatus::New { faces }
        | CandidateStatus::AlreadyInstalledSameVersion { faces, .. }
        | CandidateStatus::AlreadyInstalledOtherVersion { faces, .. } => faces,
        CandidateStatus::Broken { .. } => return None,
    };

    if candidate.bytes.is_empty() {
        return None;
    }

    fs::write(path, &candidate.bytes).ok()?;

    let about = fs::metadata(path).ok()?;

    Some(FontFile {
        path: Arc::from(path),
        index: faces.first()?.index,
        size: about.size(),
        modified_sec: about.mtime(),
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_faces::{BrokenReason, Candidate, CandidateStatus, InstallPlan};

    use super::Previews;
    use crate::tests::minimal_face;

    #[test]
    fn fonts_to_install_are_laid_out_to_be_seen_and_gone_when_the_question_is() {
        let runtime_folder = env::temp_dir().join(format!("vde-fonts-seen-{}", process::id()));
        let plan = InstallPlan {
            source_name: "Posters.zip".to_owned(),
            candidates: vec![
                Candidate {
                    file_name: "harbor.ttf".to_owned(),
                    bytes: vec![1, 2, 3],
                    status: CandidateStatus::New {
                        faces: vec![minimal_face("Harbor", "1.0")],
                    },
                },
                Candidate {
                    file_name: "torn.ttf".to_owned(),
                    bytes: vec![4],
                    status: CandidateStatus::Broken {
                        reason: BrokenReason::NotAFont,
                    },
                },
            ],
        };

        fs::create_dir_all(&runtime_folder).unwrap();

        let previews = Previews::within(&runtime_folder, &plan).unwrap();
        let seen = previews.file(0).unwrap().path.clone();

        assert_eq!(fs::read(&seen).unwrap(), [1, 2, 3]);
        assert!(previews.file(1).is_none());
        assert!(previews.file(2).is_none());

        let another = previews.clone();

        drop(previews);

        assert!(seen.exists());

        drop(another);

        assert!(!seen.exists());

        let _ = fs::remove_dir_all(&runtime_folder);
    }
}
