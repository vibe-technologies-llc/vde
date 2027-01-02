use std::{
    env,
    io::{self, Read, Write},
};

use vde_password::{SecurityKey, SecurityKeys, person_numbered, unhex};

pub const ALLOWED: &str = "allowed";

#[derive(Debug, thiserror::Error)]
pub enum Unchanged {
    #[error("pkexec did not say who asks")]
    NobodyAsks,
    #[error("nobody here has the number {number}")]
    Nobody { number: u32 },
    #[error("it was not said whether a security key is to be added or removed, and which")]
    NotSaid,
    #[error("the one who asked could not be heard")]
    NotHeard(#[from] io::Error),
    #[error(transparent)]
    Password(#[from] vde_password::Error),
}

pub fn changed(arguments: &[String]) -> Result<(), Unchanged> {
    let number = env::var("PKEXEC_UID")
        .ok()
        .and_then(|number| number.parse().ok())
        .ok_or(Unchanged::NobodyAsks)?;

    changed_for(
        number,
        arguments,
        &SecurityKeys::of_the_system(),
        io::stdin().lock(),
        io::stdout(),
    )
}

fn changed_for(
    number: u32,
    arguments: &[String],
    keys: &SecurityKeys,
    asker: impl Read,
    mut told: impl Write,
) -> Result<(), Unchanged> {
    const LONGEST: u64 = 8192;
    const INSTEAD_OF: &str = "instead-of ";

    let person = person_numbered(number)?.ok_or(Unchanged::Nobody { number })?;

    match arguments {
        [what] if what == "add" => {
            writeln!(told, "{ALLOWED}")?;
            told.flush()?;

            let mut said = String::new();

            asker.take(LONGEST).read_to_string(&mut said)?;

            let Some(said) = said.strip_suffix('\n') else {
                return Ok(());
            };
            let (line, instead_of) = match said.split_once('\n') {
                Some((line, rest)) => (
                    line,
                    Some(
                        rest.strip_prefix(INSTEAD_OF)
                            .and_then(unhex)
                            .ok_or(Unchanged::NotSaid)?,
                    ),
                ),
                None => (said, None),
            };
            let key = SecurityKey::read(line).ok_or(vde_password::Error::BrokenKey)?;

            keys.add(&person, key, instead_of.as_deref())?;
        }

        [what, which] if what == "remove" => {
            let which = unhex(which).ok_or(Unchanged::NotSaid)?;

            keys.remove(&person, &which)?;
        }

        _ => return Err(Unchanged::NotSaid),
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{env, fs, io::Cursor, process};

    use rustix::process::getuid;
    use vde_password::{People, SecurityKey, SecurityKeys, hex};

    use super::{ALLOWED, Unchanged, changed_for};

    fn said(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn a_key_is_added_and_removed_only_for_the_one_who_asks() {
        let folder = env::temp_dir().join(format!("vde-helper-keys-{}", process::id()));
        let number = getuid().as_raw();

        let keys = SecurityKeys::kept_in(folder.join("security-keys"), number);
        let person = People::who_runs_this().unwrap();
        let mut point = [1; 65];

        point[0] = 4;

        let key = SecurityKey {
            credential: vec![9; 32],
            point,
            asks_who: true,
            count: 0,
            added: 5,
            name: "key".to_owned(),
        };
        let mut told = Vec::new();

        for nothing in ["", "key 00", "half a line"] {
            changed_for(
                number,
                &said(&["add"]),
                &keys,
                Cursor::new(nothing),
                &mut told,
            )
            .unwrap();
        }

        assert!(keys.of(&person).unwrap().is_empty());
        assert!(matches!(
            changed_for(
                number,
                &said(&["add"]),
                &keys,
                Cursor::new("key zz\n"),
                &mut told
            ),
            Err(Unchanged::Password(vde_password::Error::BrokenKey))
        ));

        told.clear();
        changed_for(
            number,
            &said(&["add"]),
            &keys,
            Cursor::new(format!("{}\n", key.written())),
            &mut told,
        )
        .unwrap();

        assert_eq!(told, format!("{ALLOWED}\n").into_bytes());
        assert_eq!(keys.of(&person).unwrap(), std::slice::from_ref(&key));

        for wrong in [
            said(&[]),
            said(&["add", "more"]),
            said(&["remove"]),
            said(&["remove", "../other"]),
        ] {
            assert!(matches!(
                changed_for(number, &wrong, &keys, Cursor::new(""), &mut told),
                Err(Unchanged::NotSaid)
            ));
        }

        let stronger = SecurityKey {
            credential: vec![8; 32],
            ..key.clone()
        };

        changed_for(
            number,
            &said(&["add"]),
            &keys,
            Cursor::new(format!(
                "{}\ninstead-of {}\n",
                stronger.written(),
                hex(&key.credential)
            )),
            &mut told,
        )
        .unwrap();

        assert_eq!(keys.of(&person).unwrap(), std::slice::from_ref(&stronger));

        let which = hex(&stronger.credential);

        changed_for(
            number,
            &said(&["remove", &which]),
            &keys,
            Cursor::new(""),
            &mut told,
        )
        .unwrap();

        assert!(keys.of(&person).unwrap().is_empty());

        fs::remove_dir_all(folder).unwrap();
    }
}
