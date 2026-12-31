use std::{fs, fs::File, os::fd::AsRawFd, path::Path};

use rustix::fs::fstat;

pub fn is_of_the_system(file: &File) -> bool {
    const OF_THE_PACKAGES: &str = "/usr/";
    const OTHERS_MAY_WRITE: u32 = 0o022;

    let is_roots_alone =
        fstat(file).is_ok_and(|told| told.st_uid == 0 && told.st_mode & OTHERS_MAY_WRITE == 0);

    is_roots_alone
        && fs::read_link(Path::new("/proc/self/fd").join(file.as_raw_fd().to_string()))
            .is_ok_and(|place| place.starts_with(OF_THE_PACKAGES))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, fs::File, os::unix::fs::symlink, process};

    use super::is_of_the_system;

    #[test]
    fn only_what_root_alone_can_write_among_the_packages_is_of_the_system() {
        let folder = env::temp_dir().join(format!("vde-apart-system-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let own = folder.join("own");
        let link = folder.join("link");

        fs::write(&own, "mine").unwrap();

        let _ = fs::remove_file(&link);

        symlink("/usr/bin/env", &link).unwrap();

        let is_so = |path: &std::path::Path| is_of_the_system(&File::open(path).unwrap());

        assert!(is_so("/usr/bin/env".as_ref()));
        assert!(is_so(&link));
        assert!(!is_so(&own));
        assert!(!is_so("/etc/passwd".as_ref()));

        fs::remove_dir_all(folder).unwrap();
    }
}
