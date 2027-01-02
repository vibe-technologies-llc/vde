use std::{fs, io, path::Path};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use vde_password::{hex, unhex};
use zeroize::Zeroizing;

use crate::{
    challenge::{CHALLENGE, Challenge},
    error::{Error, Result},
    signed::Signed,
};

const SEED: usize = 32;

#[derive(Clone, PartialEq, Eq)]
pub struct Seed(Zeroizing<[u8; SEED]>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    number: u32,
    began: u64,
    boot: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskedOfAKey(pub Challenge);

impl Seed {
    pub fn drawn() -> Result<Self> {
        let mut drawn = Zeroizing::new([0; SEED]);

        getrandom::fill(drawn.as_mut_slice()).map_err(|source| Error::NoChance { source })?;
        Ok(Self(drawn))
    }

    pub fn written(&self) -> Zeroizing<String> {
        Zeroizing::new(hex(self.0.as_slice()))
    }

    pub fn read(said: &str) -> Option<Self> {
        let bytes = Zeroizing::new(unhex(said.trim_end())?);

        Some(Self(Zeroizing::new(bytes.as_slice().try_into().ok()?)))
    }

    pub fn challenge(&self, process: &Process, person: &str) -> Challenge {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(self.0.as_slice())
            .expect("HMAC takes any key");

        mac.update(&process.number.to_be_bytes());
        mac.update(&process.began.to_be_bytes());
        mac.update(process.boot.as_bytes());
        mac.update(&[0]);
        mac.update(person.as_bytes());

        let drawn: [u8; CHALLENGE] = mac.finalize().into_bytes().into();

        Challenge::of(drawn)
    }
}

impl Process {
    pub fn that_began_this_one() -> io::Result<Option<Self>> {
        const FIRST: u32 = 1;

        let proc = Path::new("/proc");
        let own = fs::read_to_string(proc.join("self/stat"))?;
        let Some(number) = field(&own, Self::PARENT).and_then(|number| u32::try_from(number).ok())
        else {
            return Ok(None);
        };

        if number <= FIRST {
            return Ok(None);
        }

        let told = fs::read_to_string(proc.join(number.to_string()).join("stat"))?;
        let boot = fs::read_to_string(proc.join("sys/kernel/random/boot_id"))?;

        Ok(field(&told, Self::BEGAN).map(|began| Self {
            number,
            began,
            boot,
        }))
    }

    const PARENT: usize = 1;
    const BEGAN: usize = 19;
}

impl AskedOfAKey {
    const SAID_BEFORE: &str = "vde-security-key ";

    pub fn said(self) -> String {
        format!("{}{}", Self::SAID_BEFORE, hex(&self.0.bytes()))
    }

    pub fn heard(said: &str) -> Option<Self> {
        let bytes = unhex(said.strip_prefix(Self::SAID_BEFORE)?)?;

        Some(Self(Challenge::of(bytes.try_into().ok()?)))
    }

    pub fn answered(which: usize, signed: &Signed) -> String {
        format!(
            "{}{which} {} {}",
            Self::SAID_BEFORE,
            hex(&signed.data),
            hex(&signed.signature)
        )
    }

    pub fn answer(said: &str) -> Option<(usize, Signed)> {
        let mut parts = said.strip_prefix(Self::SAID_BEFORE)?.split(' ');

        let which = parts.next()?.parse().ok()?;
        let (data, signature) = (unhex(parts.next()?)?, unhex(parts.next()?)?);

        parts.next().is_none().then_some((
            which,
            Signed {
                credential: None,
                data,
                signature,
            },
        ))
    }
}

fn field(stat: &str, after_the_state: usize) -> Option<u64> {
    stat.rsplit_once(") ")?
        .1
        .split(' ')
        .nth(after_the_state)?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use std::process::{Command, id};

    use super::{AskedOfAKey, Process, Seed, field};
    use crate::{challenge::Challenge, signed::Signed};

    fn process(number: u32, began: u64) -> Process {
        Process {
            number,
            began,
            boot: "one\n".to_owned(),
        }
    }

    #[test]
    fn a_challenge_is_of_one_process_one_person_one_boot_and_one_computer() {
        let (seed, other) = (Seed::drawn().unwrap(), Seed::drawn().unwrap());
        let asked = seed.challenge(&process(70, 1000), "ada");

        assert_eq!(seed.challenge(&process(70, 1000), "ada"), asked);

        for different in [
            seed.challenge(&process(71, 1000), "ada"),
            seed.challenge(&process(70, 1001), "ada"),
            seed.challenge(&process(70, 1000), "bea"),
            seed.challenge(
                &Process {
                    boot: "two\n".to_owned(),
                    ..process(70, 1000)
                },
                "ada",
            ),
            other.challenge(&process(70, 1000), "ada"),
        ] {
            assert_ne!(different, asked);
        }
    }

    #[test]
    fn a_seed_is_read_as_it_was_written_and_half_of_one_is_none() {
        let seed = Seed::drawn().unwrap();
        let written = seed.written();

        assert!(Seed::read(&written) == Some(seed.clone()));
        assert!(Seed::read(&format!("{}\n", *written)) == Some(seed));
        assert!(Seed::read(&written[2..]).is_none());
        assert!(Seed::read("").is_none());
    }

    #[test]
    fn the_process_that_began_this_one_is_known_by_its_number_and_when_it_began() {
        const AS_A_CHILD: &str = "VDE_TEST_TELLS_ITS_PARENT";
        const THIS: &str = "polkit::tests::the_process_that_began_this_one_is_known_by_its_number_and_when_it_began";

        if std::env::var_os(AS_A_CHILD).is_some() {
            println!("{:?}", Process::that_began_this_one().unwrap());
            return;
        }

        let told = || {
            let told = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", THIS, "--nocapture"])
                .env(AS_A_CHILD, "1")
                .output()
                .unwrap();

            String::from_utf8(told.stdout).unwrap()
        };
        let first = told();

        assert!(first.contains(&format!("number: {}", id())), "{first}");
        assert_eq!(
            first.lines().find(|line| line.contains("number")),
            told().lines().find(|line| line.contains("number"))
        );
    }

    #[test]
    fn a_program_named_to_mislead_is_read_right() {
        let stat = "12 (a) R 1 (b) S 34 12 12 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 5678 0";

        assert_eq!(field(stat, Process::PARENT), Some(34));
        assert_eq!(field(stat, Process::BEGAN), Some(5678));
        assert_eq!(field("12", Process::PARENT), None);
    }

    #[test]
    fn what_is_said_over_pam_comes_back_whole_and_fits_what_pam_carries() {
        const MOST_OF_PAM: usize = 512;

        let asked = AskedOfAKey(Challenge::of([9; 32]));
        let signed = Signed {
            credential: None,
            data: vec![1; 37],
            signature: vec![2; 72],
        };
        let answer = AskedOfAKey::answered(7, &signed);

        assert_eq!(AskedOfAKey::heard(&asked.said()), Some(asked));
        assert_eq!(AskedOfAKey::answer(&answer), Some((7, signed)));
        assert!(answer.len() < MOST_OF_PAM);

        for none in [
            "",
            "hunter2",
            "vde-security-key",
            "vde-security-key 1",
            "vde-security-key 1 00",
            "vde-security-key -1 00 00",
            "vde-security-key 1 00 0g",
            "vde-security-key 1 00 00 00",
        ] {
            assert_eq!(AskedOfAKey::answer(none), None, "{none}");
            assert_eq!(AskedOfAKey::heard(none), None, "{none}");
        }
    }
}
