use std::{error::Error, io};

use crate::common;

pub fn reason(error: &(dyn Error + 'static)) -> String {
    in_plain_words(error).map_or_else(|| without_its_number(&error.to_string()), str::to_owned)
}

fn in_plain_words(error: &(dyn Error + 'static)) -> Option<&'static str> {
    error
        .downcast_ref()
        .and_then(plain)
        .or_else(|| in_plain_words(error.source()?))
}

fn plain(error: &io::Error) -> Option<&'static str> {
    const INPUT_OUTPUT: i32 = 5;

    if error.raw_os_error() == Some(INPUT_OUTPUT) {
        return Some(common::why_drive_fails());
    }

    Some(match error.kind() {
        io::ErrorKind::StorageFull => common::why_drive_is_full(),
        io::ErrorKind::QuotaExceeded => common::why_quota_is_used_up(),
        io::ErrorKind::ReadOnlyFilesystem => common::why_read_only(),
        io::ErrorKind::PermissionDenied => common::why_no_permission(),
        io::ErrorKind::NotFound => common::why_does_not_exist(),
        io::ErrorKind::AlreadyExists => common::why_exists_already(),
        io::ErrorKind::ResourceBusy => common::why_in_use(),
        io::ErrorKind::IsADirectory => common::why_is_a_folder(),
        io::ErrorKind::InvalidFilename => common::why_too_long(),
        io::ErrorKind::FileTooLarge => common::why_too_large(),
        io::ErrorKind::TimedOut => common::why_took_too_long(),
        io::ErrorKind::NetworkDown
        | io::ErrorKind::NetworkUnreachable
        | io::ErrorKind::HostUnreachable => common::why_no_network(),
        io::ErrorKind::ConnectionRefused => common::why_refused(),
        io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::BrokenPipe => common::why_broken_off(),
        _ => return None,
    })
}

fn without_its_number(said: &str) -> String {
    let mut left = said.to_owned();

    while let Some(at) = left.find(" (os error ") {
        let Some(end) = left[at..].find(')') else {
            break;
        };

        left.replace_range(at..=at + end, "");
    }

    left
}

#[cfg(test)]
mod tests {
    use std::{error::Error, fmt, io};

    use super::reason;

    #[derive(Debug)]
    struct Wrapped(io::Error);

    impl fmt::Display for Wrapped {
        fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(to, "/home/notes: {}", self.0)
        }
    }

    impl Error for Wrapped {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            Some(&self.0)
        }
    }

    #[test]
    fn what_the_system_says_is_told_in_words_people_know() {
        for (number, told) in [
            (2, "it does not exist"),
            (5, "the drive reported an error"),
            (13, "you do not have permission"),
            (28, "the drive is full"),
            (30, "this drive is read-only"),
        ] {
            assert_eq!(reason(&io::Error::from_raw_os_error(number)), told);
        }
    }

    #[test]
    fn a_reason_is_found_below_the_error_that_carries_it() {
        let full = Wrapped(io::ErrorKind::StorageFull.into());

        assert_eq!(reason(&full), "the drive is full");
    }

    #[test]
    fn what_has_no_words_of_its_own_is_told_without_the_number_of_the_system() {
        let odd = Wrapped(io::Error::from_raw_os_error(22));
        let own = io::Error::other("line 3 has no value");

        assert_eq!(reason(&odd), "/home/notes: Invalid argument");
        assert_eq!(reason(&own), "line 3 has no value");
    }
}
