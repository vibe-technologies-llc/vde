use std::{
    env, io,
    path::{Path, PathBuf},
};

use vde_password::{KeptWays, Pam, Person, Ways, person_numbered, with_a_seed_for_polkit};
use vde_proof::Seed;

#[derive(Debug, thiserror::Error)]
pub enum Unchanged {
    #[error("pkexec did not say who asks")]
    NobodyAsks,
    #[error("nobody here has the number {number}")]
    Nobody { number: u32 },
    #[error("it was not said what is to be turned on or off")]
    NotSaid,
    #[error("where this program lies is not known")]
    Unplaced(#[source] io::Error),
    #[error(transparent)]
    Proof(#[from] vde_proof::Error),
    #[error(transparent)]
    Password(#[from] vde_password::Error),
}

pub struct Machine {
    ways: KeptWays,
    pam: Pam,
    helper: PathBuf,
    keeps_a_seed: fn(&str) -> vde_password::Result<()>,
}

impl Machine {
    fn this_one() -> Result<Self, Unchanged> {
        Ok(Self {
            ways: KeptWays::of_the_system(),
            pam: Pam::of_the_system(),
            helper: env::current_exe().map_err(Unchanged::Unplaced)?,
            keeps_a_seed: with_a_seed_for_polkit,
        })
    }

    fn signs_in(&self, person: &Person, said: &[String]) -> Result<(), Unchanged> {
        let [what, wanted] = said else {
            return Err(Unchanged::NotSaid);
        };
        let is_on = is_wanted(wanted)?;
        let ways = self.ways.of(person)?;

        let ways = match what.as_str() {
            "security-key" => Ways {
                key_signs_in: is_on,
                ..ways
            },
            "finger" => Ways {
                finger_signs_in: is_on,
                ..ways
            },
            _ => return Err(Unchanged::NotSaid),
        };

        self.ways.keep(person, ways)?;
        Ok(())
    }

    fn answers_polkit(&self, person: &Person, said: &[String]) -> Result<(), Unchanged> {
        let [wanted] = said else {
            return Err(Unchanged::NotSaid);
        };
        let is_on = is_wanted(wanted)?;
        let ways = Ways {
            key_answers_polkit: is_on,
            ..self.ways.of(person)?
        };

        if is_on {
            (self.keeps_a_seed)(&Seed::drawn()?.written())?;
            self.pam.lets_a_key_answer_polkit(Some(&self.helper))?;
            self.ways.keep(person, ways)?;
            return Ok(());
        }

        self.ways.keep(person, ways)?;

        if !self.ways.does_any_key_answer_polkit()? {
            self.pam.lets_a_key_answer_polkit(None::<&Path>)?;
        }

        Ok(())
    }
}

pub fn signs_in(said: &[String]) -> Result<(), Unchanged> {
    Machine::this_one()?.signs_in(&who_asks()?, said)
}

pub fn answers_polkit(said: &[String]) -> Result<(), Unchanged> {
    Machine::this_one()?.answers_polkit(&who_asks()?, said)
}

pub fn who_asks() -> Result<Person, Unchanged> {
    let number = env::var("PKEXEC_UID")
        .ok()
        .and_then(|number| number.parse().ok())
        .ok_or(Unchanged::NobodyAsks)?;

    person_numbered(number)?.ok_or(Unchanged::Nobody { number })
}

fn is_wanted(said: &str) -> Result<bool, Unchanged> {
    match said {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(Unchanged::NotSaid),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use rustix::process::getuid;
    use vde_password::{KeptWays, KeyForPolkit, Pam, People, Ways};

    use super::{Machine, Unchanged};

    fn machine(name: &str) -> (Machine, PathBuf) {
        let root = env::temp_dir().join(format!("vde-helper-ways-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&root);

        for (file, said) in [
            ("usr/lib/pam.d/polkit-1", "auth include system-auth\n"),
            ("usr/lib/security/pam_exec.so", ""),
        ] {
            let file = root.join(file);

            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, said).unwrap();
        }

        let machine = Machine {
            ways: KeptWays::kept_in(root.join("ways"), getuid().as_raw()),
            pam: Pam::below(root.clone()),
            helper: PathBuf::from("/usr/lib/vde/vde-helper"),
            keeps_a_seed: |_| Ok(()),
        };

        (machine, root)
    }

    fn said(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn each_way_is_turned_on_alone_and_only_for_who_asks() {
        let (machine, root) = machine("alone");
        let people =
            People::read("ada:x:1000:1000::/home/ada:/bin/sh\nbea:x:1001:1001::/home/bea:/bin/sh");
        let (ada, bea) = (people.named("ada").unwrap(), people.named("bea").unwrap());

        machine
            .signs_in(ada, &said(&["security-key", "on"]))
            .unwrap();
        machine.signs_in(ada, &said(&["finger", "on"])).unwrap();
        machine
            .signs_in(ada, &said(&["security-key", "off"]))
            .unwrap();

        assert_eq!(
            machine.ways.of(ada).unwrap(),
            Ways {
                finger_signs_in: true,
                ..Ways::default()
            }
        );
        assert_eq!(machine.ways.of(bea).unwrap(), Ways::default());

        for wrong in [
            said(&[]),
            said(&["finger"]),
            said(&["finger", "yes"]),
            said(&["password", "on"]),
            said(&["finger", "on", "bea"]),
        ] {
            assert!(matches!(
                machine.signs_in(ada, &wrong),
                Err(Unchanged::NotSaid)
            ));
        }

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pam_asks_for_keys_only_as_long_as_somebody_wants_it() {
        let (machine, root) = machine("polkit");
        let people =
            People::read("ada:x:1000:1000::/home/ada:/bin/sh\nbea:x:1001:1001::/home/bea:/bin/sh");
        let (ada, bea) = (people.named("ada").unwrap(), people.named("bea").unwrap());
        let turned = |person, wanted| {
            machine.answers_polkit(person, &said(&[wanted])).unwrap();
            machine.pam.key_for_polkit()
        };

        assert_eq!(turned(ada, "on"), KeyForPolkit::OnByVde);
        assert_eq!(turned(bea, "on"), KeyForPolkit::OnByVde);
        assert_eq!(turned(ada, "off"), KeyForPolkit::OnByVde);
        assert!(!machine.ways.of(ada).unwrap().key_answers_polkit);
        assert_eq!(turned(bea, "off"), KeyForPolkit::Off);
        assert!(matches!(
            machine.answers_polkit(ada, &said(&["maybe"])),
            Err(Unchanged::NotSaid)
        ));

        fs::remove_dir_all(root).unwrap();
    }
}
