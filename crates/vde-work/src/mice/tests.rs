use std::{collections::BTreeMap, io};

use vde_mice::{
    CORSAIR_VENDOR_ID, Confirmation, DpiStorage, LOGITECH_VENDOR_ID, ListedMouse, Mice,
    MouseAddress, ProfileControl, RAZER_VENDOR_ID, Slot, SysfsNode, WriteTarget,
    stand_in::{
        FakeDevice, FakeDevices, FakeOnboard, FakeRazerLine, FakeRazerState,
        KEYBOARD_ONLY_DESCRIPTOR, MOUSE_ONLY_DESCRIPTOR,
    },
};

use super::{MouseDone, MouseErrand, MouseTrouble, serves};
use crate::helper::{hear, hear_secret, say, say_secret};

type Done = std::result::Result<MouseDone, MouseTrouble>;

fn served(mice: &Mice<FakeDevices>, errand: &MouseErrand) -> Done {
    let (from, mut asks) = io::pipe().unwrap();
    let (mut answers, into) = io::pipe().unwrap();

    say_secret(&mut asks, errand).unwrap();
    serves(mice, from, into).unwrap();
    hear(&mut answers).unwrap()
}

fn setup() -> FakeDevices {
    let devices = FakeDevices::default();

    devices.add_hidpp_direct(
        "hidraw0",
        0xc094,
        0x0003,
        "SER-A",
        FakeDevice::mouse("G Pro X", 0x1122_3344),
    );

    let mut receiver_slots = BTreeMap::new();

    receiver_slots.insert(1, FakeDevice::keyboard("MX Keys", 0xaaaa_0001));
    receiver_slots.insert(2, FakeDevice::mouse("MX Master 3", 0xbbbb_0002));
    devices.add_receiver("hidraw1", 0xc548, receiver_slots);

    devices.add_raw_node(SysfsNode {
        name: "hidraw2".to_owned(),
        bus: 0x0003,
        vendor: LOGITECH_VENDOR_ID,
        product: 0xc332,
        hid_name: "USB Keyboard".to_owned(),
        phys: "usb-1/input0".to_owned(),
        uniq: String::new(),
        major: 240,
        minor: 2,
        descriptor: KEYBOARD_ONLY_DESCRIPTOR,
    });
    devices.add_raw_node(SysfsNode {
        name: "hidraw3".to_owned(),
        bus: 0x0003,
        vendor: CORSAIR_VENDOR_ID,
        product: 0x1b94,
        hid_name: "Other Mouse".to_owned(),
        phys: "usb-2/input0".to_owned(),
        uniq: String::new(),
        major: 240,
        minor: 3,
        descriptor: MOUSE_ONLY_DESCRIPTOR,
    });

    devices
}

#[test]
fn every_mouse_errand_goes_over_the_pipe_and_reaches_the_device() {
    let devices = setup();
    let mut g502 = FakeDevice::mouse("G502", 0x5020_0001);

    g502.onboard = Some(FakeOnboard {
        profile_count: 5,
        mode: 1,
        active_profile: 0,
    });
    devices.add_hidpp_direct("hidraw4", 0xc08b, 0x0003, "G502", g502);

    let mice = Mice::new(devices);
    let direct = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };
    let onboard = MouseAddress {
        node: "hidraw4".to_owned(),
        slot: Slot::Direct,
    };

    for errand in [
        MouseErrand::List,
        MouseErrand::Read {
            target: direct.clone(),
        },
        MouseErrand::SetDpi {
            target: direct.clone(),
            dpi: 1600,
        },
        MouseErrand::SetSteps {
            target: direct.clone(),
            steps: vec![400, 800, 1600, 3200],
            active: 2,
        },
        MouseErrand::SetReportRate {
            target: direct.clone(),
            hz: 500,
        },
        MouseErrand::SetProfileControl {
            target: onboard.clone(),
            control: ProfileControl::Host,
        },
    ] {
        let (mut from, mut into) = io::pipe().unwrap();

        say_secret(&mut into, &errand).unwrap();

        assert_eq!(hear_secret::<MouseErrand>(&mut from).unwrap(), errand);
        assert!(served(&mice, &errand).is_ok(), "{errand:?}");
    }

    let MouseDone::Listed(listed) = served(&mice, &MouseErrand::List).unwrap() else {
        panic!("expected listed mice");
    };

    assert_eq!(
        listed
            .iter()
            .filter(|entry| matches!(entry, ListedMouse::Supported(_)))
            .count(),
        3
    );
    assert_eq!(
        listed
            .iter()
            .filter(|entry| matches!(entry, ListedMouse::Unsupported(_)))
            .count(),
        1
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetProfileControl {
                target: onboard,
                control: ProfileControl::Onboard,
            }
        )
        .unwrap(),
        MouseDone::ProfileControlSet(DpiStorage::OnboardMemory {
            active_profile: 0,
            profile_count: 5,
        })
    );
}

#[test]
fn every_mouse_trouble_is_read_as_it_was_written() {
    for trouble in [
        MouseTrouble::Dismissed,
        MouseTrouble::NotAllowed,
        MouseTrouble::NoHelper,
        MouseTrouble::NotADevice,
        MouseTrouble::NotSupported,
        MouseTrouble::NotAMouse,
        MouseTrouble::NotFound,
        MouseTrouble::Asleep,
        MouseTrouble::Busy,
        MouseTrouble::Gone,
        MouseTrouble::NoAnswerInTime,
        MouseTrouble::Flooded,
        MouseTrouble::BadAnswer,
        MouseTrouble::UnsupportedProtocol { major: 1, minor: 0 },
        MouseTrouble::ProtocolError { code: 0x05 },
        MouseTrouble::HeldByMouse,
        MouseTrouble::OutOfRange { dpi: 9999 },
        MouseTrouble::InvalidSteps,
        MouseTrouble::NotARate { hz: 333 },
        MouseTrouble::NotConfirmed {
            asked: 1600,
            read_back: 800,
        },
        MouseTrouble::FeatureNotSupported,
        MouseTrouble::Io,
    ] {
        let (mut from, mut into) = io::pipe().unwrap();

        say(&mut into, &Done::Err(trouble)).unwrap();

        assert_eq!(hear::<Done>(&mut from).unwrap(), Err(trouble));
    }
}

#[test]
fn paths_keyboards_nodes_outside_their_kind_and_bad_values_are_refused() {
    let devices = setup();
    let mice = Mice::new(devices.clone());

    for bad_node in [
        "",
        "../etc/passwd",
        "/dev/hidraw0",
        "hidraw0/extra",
        "event0",
        "sda",
        "hidraw",
        "hidraw1234567",
        "hidraw0\n",
    ] {
        let target = MouseAddress {
            node: bad_node.to_owned(),
            slot: Slot::Direct,
        };

        assert_eq!(
            served(&mice, &MouseErrand::Read { target }),
            Err(MouseTrouble::NotADevice),
            "{bad_node}"
        );
    }

    for bad_slot in [Slot::Receiver(0), Slot::Receiver(7)] {
        let target = MouseAddress {
            node: "hidraw1".to_owned(),
            slot: bad_slot,
        };

        assert_eq!(
            served(&mice, &MouseErrand::Read { target }),
            Err(MouseTrouble::NotADevice)
        );
    }

    assert_eq!(
        served(
            &mice,
            &MouseErrand::Read {
                target: MouseAddress {
                    node: "hidraw0".to_owned(),
                    slot: Slot::Receiver(1),
                }
            }
        ),
        Err(MouseTrouble::NotADevice)
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::Read {
                target: MouseAddress {
                    node: "hidraw1".to_owned(),
                    slot: Slot::Direct,
                }
            }
        ),
        Err(MouseTrouble::NotADevice)
    );

    assert_eq!(
        served(
            &mice,
            &MouseErrand::Read {
                target: MouseAddress {
                    node: "hidraw2".to_owned(),
                    slot: Slot::Direct,
                }
            }
        ),
        Err(MouseTrouble::NotAMouse)
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::Read {
                target: MouseAddress {
                    node: "hidraw3".to_owned(),
                    slot: Slot::Direct,
                }
            }
        ),
        Err(MouseTrouble::NotSupported)
    );
    assert!(devices.opened_nodes().is_empty());

    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetDpi {
                target: MouseAddress {
                    node: "hidraw1".to_owned(),
                    slot: Slot::Receiver(1),
                },
                dpi: 800,
            }
        ),
        Err(MouseTrouble::NotAMouse)
    );

    let mouse_addr = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };

    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetDpi {
                target: mouse_addr.clone(),
                dpi: 0,
            }
        ),
        Err(MouseTrouble::OutOfRange { dpi: 0 })
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetDpi {
                target: mouse_addr.clone(),
                dpi: 1200,
            }
        ),
        Err(MouseTrouble::OutOfRange { dpi: 1200 })
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetSteps {
                target: mouse_addr.clone(),
                steps: vec![],
                active: 0,
            }
        ),
        Err(MouseTrouble::InvalidSteps)
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetSteps {
                target: mouse_addr.clone(),
                steps: vec![800, 800],
                active: 0,
            }
        ),
        Err(MouseTrouble::InvalidSteps)
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetSteps {
                target: mouse_addr.clone(),
                steps: vec![800, 1600],
                active: 2,
            }
        ),
        Err(MouseTrouble::InvalidSteps)
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetSteps {
                target: mouse_addr.clone(),
                steps: vec![800, 9999],
                active: 0,
            }
        ),
        Err(MouseTrouble::OutOfRange { dpi: 9999 })
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetReportRate {
                target: mouse_addr.clone(),
                hz: 0,
            }
        ),
        Err(MouseTrouble::NotARate { hz: 0 })
    );
    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetReportRate {
                target: mouse_addr,
                hz: 8000,
            }
        ),
        Err(MouseTrouble::NotARate { hz: 8000 })
    );
}

#[test]
fn malformed_or_oversized_frames_end_the_errand_before_touching_any_device() {
    let devices = setup();
    let mice = Mice::new(devices.clone());
    let framed = |length: u64, bytes: &[u8]| [&length.to_le_bytes(), bytes].concat();

    for asked in [
        Vec::new(),
        framed(1, &[200]),
        framed(4, &[1, 255, 255, 255]),
        framed(9, &[1]),
        framed(u64::MAX, &[]),
        framed(1 << 21, &[0; 64]),
    ] {
        let mut answered = Vec::new();

        assert!(serves(&mice, asked.as_slice(), &mut answered).is_err());
        assert!(answered.is_empty());
    }

    assert!(devices.opened_nodes().is_empty());
}

#[test]
fn other_maker_errands_cross_the_pipe_and_report_device_memory_and_confirmation() {
    let devices = FakeDevices::default();

    devices.add_custom_node(
        SysfsNode {
            name: "hidraw0".to_owned(),
            bus: 0x0003,
            vendor: RAZER_VENDOR_ID,
            product: 0x00b6,
            hid_name: "Razer DeathAdder V3 Pro".to_owned(),
            phys: "usb-0000:00:14.0-1/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 0,
            descriptor: MOUSE_ONLY_DESCRIPTOR,
        },
        FakeRazerLine::new(FakeRazerState::wired_v1("PM231234567890")),
    );

    let mice = Mice::new(devices);
    let target = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };

    let MouseDone::Read(mouse) = served(
        &mice,
        &MouseErrand::Read {
            target: target.clone(),
        },
    )
    .unwrap() else {
        panic!("expected read mouse");
    };

    assert_eq!(mouse.storage, DpiStorage::DeviceMemoryOnly);

    let MouseDone::DpiSet(applied) = served(
        &mice,
        &MouseErrand::SetDpi {
            target: target.clone(),
            dpi: 2400,
        },
    )
    .unwrap() else {
        panic!("expected dpi set");
    };

    assert_eq!(applied.current, 2400);
    assert_eq!(applied.writes_to, WriteTarget::DeviceMemory);
    assert_eq!(applied.confirmation, Confirmation::Confirmed);

    assert_eq!(
        served(
            &mice,
            &MouseErrand::SetProfileControl {
                target,
                control: ProfileControl::Host,
            }
        ),
        Err(MouseTrouble::FeatureNotSupported)
    );
}
