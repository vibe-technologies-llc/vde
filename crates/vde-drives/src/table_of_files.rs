use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub number: String,
    pub at: PathBuf,
    pub format: String,
    pub source: PathBuf,
}

pub fn mounts_in(listed: &str) -> Vec<Mount> {
    listed.lines().filter_map(mount_of).collect()
}

pub fn places_in(fstab: &str) -> Vec<PathBuf> {
    fstab
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(unescaped)
        .collect()
}

pub fn unescaped(written: &str) -> PathBuf {
    let mut bytes = Vec::with_capacity(written.len());
    let mut rest = written.as_bytes();

    while let Some((first, after)) = rest.split_first() {
        let number = (*first == b'\\')
            .then(|| after.get(..3))
            .flatten()
            .and_then(|digits| str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());

        bytes.push(number.unwrap_or(*first));
        rest = if number.is_some() { &after[3..] } else { after };
    }

    PathBuf::from(OsString::from_vec(bytes))
}

fn mount_of(line: &str) -> Option<Mount> {
    let (mount, files) = line.split_once(" - ")?;
    let mut mount = mount.split(' ').skip(2);
    let mut files = files.split(' ');

    Some(Mount {
        number: mount.next()?.to_owned(),
        at: unescaped(mount.nth(1)?),
        format: files.next()?.to_owned(),
        source: unescaped(files.next()?),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{places_in, unescaped};

    #[test]
    fn names_with_spaces_are_read_as_they_are_written_in_the_tables() {
        assert_eq!(
            unescaped("/mnt/My\\040films\\134x"),
            PathBuf::from("/mnt/My films\\x")
        );
        assert_eq!(unescaped("/mnt/a\\9"), PathBuf::from("/mnt/a\\9"));
        assert_eq!(
            places_in("# /dev/x /mnt/no ext4\nUUID=1 / ext4\n\nUUID=2\t/mnt/My\\040films auto\n"),
            ["/", "/mnt/My films"].map(PathBuf::from)
        );
    }
}
