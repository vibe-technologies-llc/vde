use std::{env, fs::File, io::Read, path::Path};

use crate::limits;

const EVERYONE: &str = "/etc/passwd";

pub(crate) fn name_of_this_person() -> Option<String> {
    let told = ["USER", "LOGNAME"]
        .into_iter()
        .filter_map(|variable| env::var(variable).ok())
        .find(|name| is_plain(name));
    let known = small_file(Path::new(EVERYONE)).unwrap_or_default();

    named(&known, rustix::process::geteuid().as_raw(), told)
}

pub(crate) fn small_file(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();

    File::open(path)
        .ok()?
        .take(limits::SMALL_FILE)
        .read_to_end(&mut bytes)
        .ok()?;

    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn is_plain(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name
            .chars()
            .any(|letter| letter.is_whitespace() || letter.is_control())
}

fn named(known: &str, number: u32, told: Option<String>) -> Option<String> {
    let all: Vec<&str> = known
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(':');

            let name = fields.next()?;

            (fields.nth(1)?.parse() == Ok(number) && is_plain(name)).then_some(name)
        })
        .collect();

    if let Some(told) = told.as_ref()
        && all.contains(&told.as_str())
    {
        return Some(told.clone());
    }

    all.first().map(|name| (*name).to_owned()).or(told)
}

#[cfg(test)]
mod tests {
    use super::named;

    const KNOWN: &str = "root:x:0:0::/root:/bin/sh\nola:x:1000:1000::/home/ola:/bin/sh\n\
                         toor:x:0:0::/root:/bin/sh\nbroken\n";

    #[test]
    fn the_one_with_the_number_is_the_person() {
        assert_eq!(named(KNOWN, 1000, None).as_deref(), Some("ola"));
        assert_eq!(
            named(KNOWN, 1000, Some("somebody".to_owned())).as_deref(),
            Some("ola")
        );
    }

    #[test]
    fn of_two_names_of_one_number_the_one_signed_in_counts() {
        assert_eq!(named(KNOWN, 0, None).as_deref(), Some("root"));
        assert_eq!(
            named(KNOWN, 0, Some("toor".to_owned())).as_deref(),
            Some("toor")
        );
    }

    #[test]
    fn one_kept_elsewhere_is_named_as_the_session_names_them() {
        assert_eq!(
            named(KNOWN, 60_001, Some("anna".to_owned())).as_deref(),
            Some("anna")
        );
        assert_eq!(named(KNOWN, 60_001, None), None);
    }
}
