use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::net::UnixStream,
    process::{Command, Stdio},
    sync::mpsc::channel,
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::{read, write},
};
use vde_core::Secret;
use vde_greet::{DOOR, Refusal, Reply, Request, Welcome, Wire};
use vde_password::SecurityKey;
use vde_proof::{AskedOfAKey, Challenge, Purpose, Signed};
use vde_status::{Consent, Enrolling, Heard, KeyStands, KeyWink, Keyholes, SoftKey, SoftKeyMake};

const SOON: Duration = Duration::from_secs(30);
const PIN: &str = "2468";
const PERSON: &str = "second";
const KEPT: &str = "/etc/vde/security-keys/1999";

fn is_in_the_machine() {
    let told = fs::read_to_string("/proc/cmdline").unwrap_or_default();

    assert!(
        told.split_whitespace().any(|word| word == "vde.task=keys"),
        "this runs only inside the virtual machine of `cargo xtask keys-test`"
    );
}

fn kept() -> Vec<SecurityKey> {
    fs::read_to_string(KEPT)
        .unwrap()
        .lines()
        .filter_map(SecurityKey::read)
        .collect()
}

fn signed_by_the_key(to_be_signed: [u8; 32]) -> Signed {
    let (tells, told) = channel();
    let wanted = kept();

    let watching = Keyholes::of_the_machine()
        .watched_for(
            move || wanted,
            move || Some(to_be_signed),
            move |wink| {
                let _ = tells.send(wink);
            },
        )
        .unwrap();

    loop {
        match told.recv_timeout(SOON).unwrap() {
            KeyWink::Stands(KeyStands::WantsPin) => watching.tries_pin(Secret::of(PIN)),
            KeyWink::Stands(_) => {}
            KeyWink::Opens { signed, .. } => return signed,
        }
    }
}

fn is_plugged_in() -> File {
    const CREATE: u32 = 11;
    const USB: u16 = 3;
    const DESCRIBES: [u8; 34] = [
        0x06, 0xd0, 0xf1, 0x09, 0x01, 0xa1, 0x01, 0x09, 0x20, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75,
        0x08, 0x95, 0x40, 0x81, 0x02, 0x09, 0x21, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95,
        0x40, 0x91, 0x02, 0xc0,
    ];

    let mut name = [0; 128];
    let called = b"Soft Key";

    name[..called.len()].copy_from_slice(called);

    let mut asks = Vec::new();

    asks.extend(CREATE.to_ne_bytes());
    asks.extend(name);
    asks.extend([0; 64 + 64]);
    asks.extend(u16::try_from(DESCRIBES.len()).unwrap().to_ne_bytes());
    asks.extend(USB.to_ne_bytes());
    asks.extend(
        [0x1209_u32, 0x0001, 1, 0]
            .into_iter()
            .flat_map(u32::to_ne_bytes),
    );
    asks.extend(DESCRIBES);

    let mut device = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/uhid")
        .unwrap();

    device.write_all(&asks).unwrap();
    device
}

#[test]
#[ignore = "runs inside a virtual machine, by `cargo xtask keys-test`"]
fn a_key_of_software_lies_in_the_machine() {
    const TO_THE_KEY: u32 = 6;
    const FROM_THE_KEY: u32 = 12;
    const EVENT: usize = 4380;
    const LENGTH_AT: usize = 4 + 4096;

    is_in_the_machine();

    let soft = SoftKey::new(SoftKeyMake {
        pin: Some(PIN),
        ..SoftKeyMake::default()
    });

    soft.is_touched_whenever_asked();

    let mut device = is_plugged_in();
    let wire = soft.plugged_in();

    loop {
        let mut ready = [
            PollFd::new(&device, PollFlags::IN),
            PollFd::new(&wire, PollFlags::IN),
        ];

        poll(&mut ready, None).unwrap();

        let [by_the_host, by_the_key] = ready.map(|end| !end.revents().is_empty());

        if by_the_host {
            let mut event = vec![0; EVENT];

            let read = device.read(&mut event).unwrap();
            let kind = u32::from_ne_bytes(event[..4].try_into().unwrap());

            if kind == TO_THE_KEY && read > LENGTH_AT + 1 {
                let long =
                    usize::from(u16::from_ne_bytes([event[LENGTH_AT], event[LENGTH_AT + 1]]));

                write(&wire, &event[4..4 + long]).unwrap();
            }
        }

        if by_the_key {
            let mut report = [0; 64];

            let long = read(&wire, &mut report).unwrap();
            let mut event = Vec::new();

            event.extend(FROM_THE_KEY.to_ne_bytes());
            event.extend(u16::try_from(long).unwrap().to_ne_bytes());
            event.extend(&report[..long]);
            device.write_all(&event).unwrap();
        }
    }
}

#[test]
#[ignore = "runs inside a virtual machine, by `cargo xtask keys-test`"]
fn the_key_is_added_by_the_helper() {
    is_in_the_machine();

    let (tells, told) = channel();
    let enrolment = Keyholes::of_the_machine()
        .enrols(PERSON.to_owned(), Vec::new(), move |enrolling| {
            let _ = tells.send(enrolling);
        })
        .unwrap();

    let key = loop {
        match told.recv_timeout(SOON).unwrap() {
            Enrolling::WantsPin { left: None } => enrolment.tries_pin(Secret::of(PIN)),
            Enrolling::PlugOneIn | Enrolling::Awaits { .. } => {}
            Enrolling::Made { key, .. } => break key,
            other => panic!("{other:?}"),
        }
    };

    assert!(key.asks_who);

    let mut helper = Command::new("/vde/programs/vde-helper")
        .args(["security-key", "add"])
        .env("PKEXEC_UID", "1999")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();

    writeln!(helper.stdin.take().unwrap(), "{}", key.written()).unwrap();

    assert!(helper.wait().unwrap().success());
    assert_eq!(kept().len(), 1);
}

#[test]
#[ignore = "runs inside a virtual machine, by `cargo xtask keys-test`"]
fn the_key_signs_in_at_the_login_screen() {
    is_in_the_machine();

    let stream = UnixStream::connect(DOOR).unwrap();

    stream.set_read_timeout(Some(SOON)).unwrap();

    let mut wire = Wire::over(stream);

    let welcome: Welcome = wire.hear().unwrap();
    let guest = |name: &str| {
        welcome
            .people
            .iter()
            .find(|guest| guest.name == name)
            .unwrap()
    };

    assert!(guest(PERSON).without_a_password.by_a_key);
    assert!(!guest("third").without_a_password.by_a_key);

    let mut asks = |request: Request| -> Reply {
        wire.say(&request).unwrap();
        wire.hear().unwrap()
    };

    assert_eq!(
        asks(Request::AsksForAChallenge {
            user: "third".to_owned()
        }),
        Reply::Refused(Refusal::NotOffered)
    );
    assert_eq!(
        asks(Request::Start {
            desktop: "vde".to_owned()
        }),
        Reply::OutOfTurn
    );

    let until = Instant::now() + SOON;

    loop {
        let Reply::Challenge { challenge, .. } = asks(Request::AsksForAChallenge {
            user: PERSON.to_owned(),
        }) else {
            panic!("no challenge came");
        };

        let challenge = Challenge::of(challenge);
        let signed = signed_by_the_key(challenge.to_be_signed(Purpose::SignIn { person: PERSON }));
        let request = || Request::Signed {
            which: 0,
            data: signed.data.clone(),
            signature: signed.signature.clone(),
        };

        match asks(request()) {
            Reply::Granted => break,
            Reply::Refused(Refusal::NotOffered) if Instant::now() < until => {}
            other => panic!("{other:?}"),
        }
    }

    assert_eq!(
        asks(Request::Start {
            desktop: "vde".to_owned()
        }),
        Reply::Starting
    );
}

#[test]
#[ignore = "runs inside a virtual machine, by `cargo xtask keys-test`"]
fn a_question_of_polkit_is_answered_by_the_key() {
    is_in_the_machine();

    let (asks, asked) = channel();

    Consent::watched(move |consent| asks.send(consent).is_ok());

    for answers_with_the_right_person in [false, true] {
        let pkexec = {
            let until = Instant::now() + SOON;

            thread::spawn(move || {
                loop {
                    let said = Command::new("pkexec")
                        .args([
                            "--disable-internal-agent",
                            "/usr/bin/bash",
                            "-c",
                            "echo $EUID",
                        ])
                        .output()
                        .unwrap();

                    if said.status.code() != Some(127)
                        || !String::from_utf8_lossy(&said.stderr)
                            .contains("No authentication agent")
                        || Instant::now() > until
                    {
                        return said;
                    }

                    thread::sleep(Duration::from_millis(200));
                }
            })
        };
        let consent = asked.recv_timeout(SOON).unwrap();
        let which = consent
            .people
            .iter()
            .position(|person| person.name == PERSON)
            .expect("the person may answer");

        if which != 0 {
            consent.reply.answers_as(consent.people[which].clone());
        }

        consent.reply.is_shown();

        let mut answer = None;

        loop {
            match consent.heard.recv_timeout(SOON).unwrap() {
                Heard::Says(said) => {
                    let Some(AskedOfAKey(challenge)) = AskedOfAKey::heard(&said) else {
                        continue;
                    };
                    let person = if answers_with_the_right_person {
                        PERSON
                    } else {
                        "third"
                    };

                    let signed =
                        signed_by_the_key(challenge.to_be_signed(Purpose::Polkit { person }));

                    answer = Some(AskedOfAKey::answered(0, &signed));
                }

                Heard::Wants { .. } => {
                    if let Some(answer) = answer.take() {
                        consent.reply.secret(Secret::new(answer));
                    }
                }

                Heard::Wrong => {
                    assert!(!answers_with_the_right_person);

                    consent.reply.gives_up();
                    break;
                }

                Heard::Over => {
                    assert!(answers_with_the_right_person);

                    break;
                }

                other => panic!("{other:?}"),
            }
        }

        let said = pkexec.join().unwrap();

        assert_eq!(said.status.success(), answers_with_the_right_person);
        assert_eq!(said.stdout == b"0\n", answers_with_the_right_person);
    }
}
