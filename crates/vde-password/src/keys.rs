use std::{
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    error::{Error, Result},
    people::Person,
    written::{self, Unread},
};

const KEPT_IN: &str = "/etc/vde/security-keys";
const ROOT: u32 = 0;
const LONGEST_NAME: usize = 64;
const LONGEST_CREDENTIAL: usize = 1023;
const POINT: usize = 65;

pub const MOST_KEYS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityKey {
    pub credential: Vec<u8>,
    pub point: [u8; POINT],
    pub asks_who: bool,
    pub count: u32,
    pub added: u64,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct SecurityKeys {
    folder: PathBuf,
    owner: u32,
}

#[derive(Clone, Debug)]
pub struct KeyCounts(PathBuf);

impl SecurityKey {
    pub fn named(said: &str) -> String {
        let kept: String = said
            .chars()
            .filter(|letter| !letter.is_control() && !is_turning_the_line(*letter))
            .take(LONGEST_NAME)
            .collect();

        kept.trim().to_owned()
    }

    pub fn written(&self) -> String {
        let asks = if self.asks_who { "who" } else { "touch" };

        format!(
            "key {} {} {asks} {} {} {}",
            hex(&self.credential),
            hex(&self.point),
            self.count,
            self.added,
            Self::named(&self.name),
        )
    }

    pub fn read(line: &str) -> Option<Self> {
        let mut parts = line.splitn(7, ' ');

        if parts.next()? != "key" {
            return None;
        }

        let credential = unhex(parts.next()?)
            .filter(|bytes| !bytes.is_empty() && bytes.len() <= LONGEST_CREDENTIAL)?;
        let point: [u8; POINT] = unhex(parts.next()?)?.try_into().ok()?;
        let asks_who = match parts.next()? {
            "who" => true,
            "touch" => false,
            _ => return None,
        };
        let count = parts.next()?.parse().ok()?;
        let added = parts.next()?.parse().ok()?;
        let name = Self::named(parts.next().unwrap_or_default());

        (point[0] == 4).then_some(Self {
            credential,
            point,
            asks_who,
            count,
            added,
            name,
        })
    }
}

impl SecurityKeys {
    pub fn of_the_system() -> Self {
        Self::kept_in(PathBuf::from(KEPT_IN), ROOT)
    }

    pub const fn kept_in(folder: PathBuf, owner: u32) -> Self {
        Self { folder, owner }
    }

    pub fn of(&self, person: &Person) -> Result<Vec<SecurityKey>> {
        const LONGEST: u64 = 64 * 1024;

        let said = written::of_the_owner_alone(&self.file_of(person), self.owner, LONGEST)
            .map_err(|unread| match unread {
                Unread::Failed(source) => Error::KeysNotRead { source },
                Unread::NotTrusted => Error::KeysNotTrusted,
            })?;
        let Some(said) = said else {
            return Ok(Vec::new());
        };
        let mut lines = said.lines();

        if lines.next().and_then(|line| line.strip_prefix("of ")) != Some(&person.name) {
            return Ok(Vec::new());
        }

        Ok(lines
            .filter_map(SecurityKey::read)
            .take(MOST_KEYS)
            .collect())
    }

    pub fn add(&self, person: &Person, key: SecurityKey, instead_of: Option<&[u8]>) -> Result<()> {
        let mut kept = self.of(person)?;

        kept.retain(|known| Some(known.credential.as_slice()) != instead_of);

        if kept.iter().any(|known| known.credential == key.credential) {
            return Err(Error::KeyKeptAlready);
        }

        if kept.len() >= MOST_KEYS {
            return Err(Error::TooManyKeys { most: MOST_KEYS });
        }

        kept.push(key);
        self.keep(person, &kept)
    }

    pub fn remove(&self, person: &Person, credential: &[u8]) -> Result<()> {
        let mut kept = self.of(person)?;

        let before = kept.len();

        kept.retain(|known| known.credential != credential);

        if kept.len() == before {
            return Err(Error::NoSuchKey);
        }

        self.keep(person, &kept)
    }

    fn file_of(&self, person: &Person) -> PathBuf {
        self.folder.join(person.number.to_string())
    }

    fn keep(&self, person: &Person, kept: &[SecurityKey]) -> Result<()> {
        let path = self.file_of(person);
        let not_kept = |source| Error::KeysNotKept { source };

        if kept.is_empty() {
            return removed(&path).map_err(not_kept);
        }

        let mut said = format!("of {}\n", person.name);

        for key in kept {
            let _ = writeln!(said, "{}", key.written());
        }

        written::for_all_to_read(&path, &said).map_err(not_kept)
    }
}

impl KeyCounts {
    pub const fn kept_at(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn of(&self, key: &SecurityKey) -> u32 {
        self.all()
            .into_iter()
            .filter(|(credential, _)| *credential == key.credential)
            .fold(key.count, |most, (_, count)| most.max(count))
    }

    pub fn remember(&self, key: &SecurityKey, count: u32) -> Result<()> {
        const MOST: usize = 1000;

        if count == 0 {
            return Ok(());
        }

        let mut all = self.all();

        all.retain(|(credential, _)| *credential != key.credential);
        all.push((key.credential.clone(), count));

        let first = all.len().saturating_sub(MOST);
        let said = all[first..]
            .iter()
            .fold(String::new(), |mut said, (credential, count)| {
                let _ = writeln!(said, "{} {count}", hex(credential));
                said
            });

        written::for_all_to_read(&self.0, &said).map_err(|source| Error::KeysNotKept { source })
    }

    fn all(&self) -> Vec<(Vec<u8>, u32)> {
        fs::read_to_string(&self.0)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (credential, count) = line.split_once(' ')?;

                Some((unhex(credential)?, count.parse().ok()?))
            })
            .collect()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut said, byte| {
            let _ = write!(said, "{byte:02x}");
            said
        })
}

pub fn unhex(said: &str) -> Option<Vec<u8>> {
    let digits = said.as_bytes();
    let is_whole = digits.len().is_multiple_of(2) && digits.iter().all(u8::is_ascii_hexdigit);

    is_whole.then(|| {
        digits
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| std::str::from_utf8(pair).ok())
            .filter_map(|pair| u8::from_str_radix(pair, 16).ok())
            .collect()
    })
}

fn is_turning_the_line(letter: char) -> bool {
    matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn removed(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process};

    use rustix::process::getuid;

    use super::{KeyCounts, MOST_KEYS, SecurityKey, SecurityKeys, hex, unhex};
    use crate::{error::Error, people::People};

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-keys-{name}-{}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn kept_in(folder: &std::path::Path) -> SecurityKeys {
        SecurityKeys::kept_in(folder.join("security-keys"), getuid().as_raw())
    }

    fn key(which: u8) -> SecurityKey {
        let mut point = [which; 65];

        point[0] = 4;

        SecurityKey {
            credential: vec![which; 48],
            point,
            asks_who: which.is_multiple_of(2),
            count: 7,
            added: 1_800_000_000,
            name: "A key with spaces".to_owned(),
        }
    }

    fn people() -> People {
        People::read("ada:x:1000:1000::/home/ada:/bin/sh\nbea:x:1001:1001::/home/bea:/bin/sh")
    }

    #[test]
    fn keys_are_kept_for_one_person_and_removed_one_by_one() {
        let folder = folder("one-by-one");
        let keys = kept_in(&folder);
        let people = people();
        let (ada, bea) = (people.named("ada").unwrap(), people.named("bea").unwrap());

        assert!(keys.of(ada).unwrap().is_empty());

        keys.add(ada, key(1), None).unwrap();
        keys.add(ada, key(2), None).unwrap();

        assert_eq!(keys.of(ada).unwrap(), [key(1), key(2)]);
        assert!(keys.of(bea).unwrap().is_empty());
        assert!(matches!(
            keys.add(ada, key(1), None),
            Err(Error::KeyKeptAlready)
        ));
        assert!(matches!(
            keys.remove(bea, &key(1).credential),
            Err(Error::NoSuchKey)
        ));

        keys.remove(ada, &key(1).credential).unwrap();

        assert_eq!(keys.of(ada).unwrap(), [key(2)]);

        keys.remove(ada, &key(2).credential).unwrap();

        assert!(!folder.join("security-keys/1000").exists());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_number_given_to_another_person_does_not_bring_the_keys_of_the_one_before() {
        let folder = folder("number-again");
        let keys = kept_in(&folder);
        let before = people();
        let after = People::read("cleo:x:1000:1000::/home/cleo:/bin/sh");

        keys.add(before.named("ada").unwrap(), key(1), None)
            .unwrap();

        assert!(keys.of(after.named("cleo").unwrap()).unwrap().is_empty());

        keys.add(after.named("cleo").unwrap(), key(2), None)
            .unwrap();

        assert_eq!(keys.of(after.named("cleo").unwrap()).unwrap(), [key(2)]);
        assert!(keys.of(before.named("ada").unwrap()).unwrap().is_empty());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_others_could_have_written_is_not_believed() {
        let folder = folder("not-trusted");
        let keys = kept_in(&folder);
        let people = people();
        let ada = people.named("ada").unwrap();

        keys.add(ada, key(1), None).unwrap();

        let file = folder.join("security-keys/1000");

        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();

        assert!(matches!(keys.of(ada), Err(Error::KeysNotTrusted)));

        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(
            folder.join("security-keys"),
            fs::Permissions::from_mode(0o777),
        )
        .unwrap();

        assert!(matches!(keys.of(ada), Err(Error::KeysNotTrusted)));

        let of_another = SecurityKeys::kept_in(folder.join("security-keys"), getuid().as_raw() + 1);

        assert!(matches!(of_another.of(ada), Err(Error::KeysNotTrusted)));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn no_more_than_a_few_keys_are_kept_for_one_person() {
        let folder = folder("few");
        let keys = kept_in(&folder);
        let people = people();
        let ada = people.named("ada").unwrap();
        let most = u8::try_from(MOST_KEYS).unwrap();

        for which in 0..most {
            keys.add(ada, key(which), None).unwrap();
        }

        assert!(matches!(
            keys.add(ada, key(most), None),
            Err(Error::TooManyKeys { most: MOST_KEYS })
        ));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_key_takes_the_place_of_the_one_it_was_made_for_also_where_no_other_has_room() {
        let folder = folder("instead");
        let keys = kept_in(&folder);
        let people = people();
        let ada = people.named("ada").unwrap();
        let most = u8::try_from(MOST_KEYS).unwrap();

        for which in 0..most {
            keys.add(ada, key(which), None).unwrap();
        }

        keys.add(ada, key(most), Some(&key(0).credential)).unwrap();

        let kept = keys.of(ada).unwrap();

        assert_eq!(kept.len(), MOST_KEYS);
        assert!(!kept.contains(&key(0)) && kept.contains(&key(most)));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn how_far_a_key_counted_only_goes_up_and_is_kept_for_each_key() {
        let folder = folder("counts");
        let counts = KeyCounts::kept_at(folder.join("counts"));

        assert_eq!(counts.of(&key(1)), 7);

        counts.remember(&key(1), 9).unwrap();
        counts.remember(&key(2), 3).unwrap();
        counts.remember(&key(2), 0).unwrap();

        assert_eq!((counts.of(&key(1)), counts.of(&key(2))), (9, 7));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_line_that_is_not_a_whole_key_is_no_key() {
        let whole = key(3).written();

        assert_eq!(SecurityKey::read(&whole).unwrap(), key(3));

        for broken in [
            "",
            "key",
            "key zz 04 who 0 0 x",
            "key 0a 04 who 0 0 x",
            "lock 0a",
            &whole.replacen("key ", "key  ", 1),
            &whole
                .replace(" touch ", " maybe ")
                .replace(" who ", " maybe "),
        ] {
            assert_eq!(SecurityKey::read(broken), None, "{broken}");
        }

        for length in 0..=whole.find(" 7 ").unwrap() + " 7".len() {
            assert_eq!(SecurityKey::read(&whole[..length]), None);
        }
    }

    #[test]
    fn a_name_keeps_no_line_breaks_or_turns_and_is_not_long() {
        assert_eq!(SecurityKey::named(" Yubi\nKey\u{202e} 5\0 "), "YubiKey 5");
        assert_eq!(SecurityKey::named(&"a".repeat(500)).len(), 64);
    }

    #[test]
    fn bytes_go_into_letters_and_back_and_half_a_byte_is_refused() {
        assert_eq!(hex(&[0, 15, 255]), "000fff");
        assert_eq!(unhex("000fFf"), Some(vec![0, 15, 255]));

        for broken in ["0", "0g", "+1", "é1"] {
            assert_eq!(unhex(broken), None, "{broken}");
        }
    }
}
