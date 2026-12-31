use std::{
    fs,
    path::{Path, PathBuf},
    process,
};

const CARRIERS: [&str; 3] = ["pipewire", "wireplumber", "pipewire-media-session"];

pub fn holder_of(device: &Path, processes: &Path) -> Option<PathBuf> {
    let ourselves = process::id().to_string();

    fs::read_dir(processes)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let number = entry.file_name().into_string().ok()?;

            (number != ourselves && number.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| entry.path())
        })
        .find_map(|process| {
            let holds = fs::read_dir(process.join("fd"))
                .ok()?
                .filter_map(|fd| fs::read_link(fd.ok()?.path()).ok())
                .any(|held| held == device);
            let program = holds.then(|| fs::read_link(process.join("exe")).ok())??;
            let name = program.file_name()?.to_str()?;

            (!CARRIERS.contains(&name)).then_some(program)
        })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::symlink, path::Path, process};

    use super::holder_of;

    #[test]
    fn who_holds_the_camera_is_found_and_what_only_carries_it_is_passed_by() {
        let processes = env::temp_dir().join(format!("vde-camera-holders-{}", process::id()));
        let device = Path::new("/dev/video-made-up");

        for (number, program, holds) in [
            ("10", "/usr/bin/pipewire", "/dev/video-made-up"),
            ("20", "/usr/bin/quiet", "/dev/null"),
            ("self", "/usr/bin/other", "/dev/video-made-up"),
            ("30", "/usr/lib/browser/browser", "/dev/video-made-up"),
        ] {
            let folder = processes.join(number);

            fs::create_dir_all(folder.join("fd")).unwrap();
            symlink(program, folder.join("exe")).unwrap();
            symlink(holds, folder.join("fd/3")).unwrap();
        }

        assert_eq!(
            holder_of(device, &processes),
            Some("/usr/lib/browser/browser".into())
        );
        assert_eq!(holder_of(Path::new("/dev/video9"), &processes), None);

        fs::remove_dir_all(processes).unwrap();
    }
}
