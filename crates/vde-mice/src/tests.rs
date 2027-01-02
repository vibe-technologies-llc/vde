use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    os::unix::fs::symlink,
    process,
    time::Duration,
};

use crate::{
    descriptor::{DescriptorSummary, MOST_DESCRIPTOR_BYTES, inspect_descriptor},
    error::Error,
    hidpp::{REPORT_LONG, Session},
    razer, roccat, sinowealth,
    stand_in::{
        FakeBattery, FakeDevice, FakeDevices, FakeDpi, FakeLine, FakeOnboard, FakeRate,
        FakeRazerLine, FakeRazerState, FakeRoccatLine, FakeRoccatState, FakeSinowealthLine,
        FakeSinowealthState, FakeSteelSeriesLine, FakeSteelSeriesState, KEYBOARD_ONLY_DESCRIPTOR,
        MOUSE_ONLY_DESCRIPTOR, RazerFault, RoccatFault, SinowealthFault, SteelSeriesFault,
        long_reply,
    },
    steelseries,
    sysfs::{Devices, Machine, Mice, SysfsNode},
    types::{
        BatteryLevel, BatterySource, BatteryState, CORSAIR_VENDOR_ID, Confirmation, DEVICE_DIRECT,
        DpiChoices, DpiRange, DpiStorage, GLORIOUS_VENDOR_ID, LOGITECH_VENDOR_ID, ListedMouse,
        MOST_STEPS, MouseAddress, ProfileControl, RAZER_VENDOR_ID, ROCCAT_VENDOR_ID, ReceiverKind,
        SINOWEALTH_VENDOR_ID, STEELSERIES_VENDOR_ID, Slot, Transport, WriteTarget,
        is_valid_node_name,
    },
};

const RAW_HIDPP_DESC: [u8; 16] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x02, 0xa1, 0x01, 0xc0,
];
const RAW_MOUSE_DESC: [u8; 7] = [0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0xc0];
const RAW_KEYBOARD_DESC: [u8; 7] = [0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0xc0];

#[test]
fn a_hidpp_mouse_over_cable_and_bluetooth_reads_and_sets_dpi_and_reads_it_back() {
    let devices = FakeDevices::default();
    let cable_line = devices.add_hidpp_direct(
        "hidraw0",
        0xc094,
        0x0003,
        "SER-1234",
        FakeDevice::mouse("G Pro X", 0x1122_3344),
    );
    let mut bt = FakeDevice::mouse("MX Master 3S", 0);

    bt.dpi = Some(FakeDpi::Basic {
        choices: DpiChoices::Range(DpiRange {
            min: 200,
            max: 8000,
            step: 50,
        }),
        current: 1000,
        default: 1000,
    });
    bt.report_rate = None;

    devices.add_hidpp_direct("hidraw1", 0xb034, 0x0005, "aa:bb:cc:dd:ee:ff", bt);

    let mice = Mice::new(devices);
    let listed = mice.list();

    assert_eq!(listed.len(), 2);

    let ListedMouse::Supported(cable) = &listed[0] else {
        panic!("expected supported cable mouse");
    };
    let ListedMouse::Supported(bluetooth) = &listed[1] else {
        panic!("expected supported bluetooth mouse");
    };

    assert_eq!(cable.name, "G Pro X");
    assert_eq!(cable.transport, Transport::Usb);
    assert_eq!(
        cable.stable_id().as_deref(),
        Some("046d:c094:unit-11223344")
    );
    assert_eq!(
        cable.dpi.as_ref().unwrap().supported,
        DpiChoices::List(vec![400, 800, 1600, 3200])
    );

    assert_eq!(bluetooth.name, "MX Master 3S");
    assert_eq!(bluetooth.transport, Transport::Bluetooth);
    assert_eq!(
        bluetooth.stable_id().as_deref(),
        Some("046d:b034:serial-aa:bb:cc:dd:ee:ff")
    );
    assert_eq!(
        bluetooth.dpi.as_ref().unwrap().supported,
        DpiChoices::Range(DpiRange {
            min: 200,
            max: 8000,
            step: 50,
        })
    );

    let applied = mice.set_dpi(&cable.address, 1600).unwrap();

    assert_eq!(applied.current, 1600);
    assert_eq!(applied.writes_to, WriteTarget::Volatile);

    let refreshed = mice.read(&cable.address).unwrap();

    assert_eq!(refreshed.dpi.as_ref().unwrap().current, 1600);

    let range_applied = mice.set_dpi(&bluetooth.address, 1250).unwrap();

    assert_eq!(range_applied.current, 1250);
    assert!(matches!(
        mice.set_dpi(&bluetooth.address, 1225),
        Err(Error::OutOfRange { dpi: 1225 })
    ));
    assert!(matches!(
        mice.set_dpi(&cable.address, 1200),
        Err(Error::OutOfRange { dpi: 1200 })
    ));

    cable_line
        .state
        .lock()
        .slots
        .get_mut(&DEVICE_DIRECT)
        .unwrap()
        .ignore_dpi_writes = true;

    assert!(matches!(
        mice.set_dpi(&cable.address, 3200),
        Err(Error::NotConfirmed {
            asked: 3200,
            read_back: 1600
        })
    ));
}

#[test]
fn a_receiver_with_two_devices_lists_each_mouse_by_slot_and_refuses_a_keyboard_slot() {
    let devices = FakeDevices::default();
    let mut slots = BTreeMap::new();

    slots.insert(1, FakeDevice::keyboard("MX Keys", 0xaaaa_0001));
    slots.insert(2, FakeDevice::mouse("MX Anywhere 3", 0xbbbb_0002));
    slots.insert(4, FakeDevice::mouse("MX Vertical", 0xcccc_0004));

    devices.add_receiver("hidraw2", 0xc548, slots);

    let mice = Mice::new(devices);
    let listed = mice.list();

    assert_eq!(listed.len(), 2);

    let names: Vec<(&str, Slot, Transport)> = listed
        .iter()
        .map(|item| match item {
            ListedMouse::Supported(mouse) => {
                (mouse.name.as_str(), mouse.address.slot, mouse.transport)
            }

            ListedMouse::Unsupported(_) => panic!("expected supported mouse"),
        })
        .collect();

    assert_eq!(
        names,
        [
            (
                "MX Anywhere 3",
                Slot::Receiver(2),
                Transport::Receiver(ReceiverKind::Bolt)
            ),
            (
                "MX Vertical",
                Slot::Receiver(4),
                Transport::Receiver(ReceiverKind::Bolt)
            ),
        ]
    );

    let keyboard_addr = MouseAddress {
        node: "hidraw2".to_owned(),
        slot: Slot::Receiver(1),
    };

    assert!(matches!(mice.read(&keyboard_addr), Err(Error::NotAMouse)));
    assert!(matches!(
        mice.set_dpi(&keyboard_addr, 800),
        Err(Error::NotAMouse)
    ));
}

#[test]
fn extended_dpi_and_both_report_rate_features_work_and_confirm_on_read_back() {
    let devices = FakeDevices::default();
    let mut superlight = FakeDevice::mouse("PRO X Superlight 2", 0x2020_2020);

    superlight.dpi = Some(FakeDpi::Extended {
        choices: DpiChoices::Range(DpiRange {
            min: 100,
            max: 32000,
            step: 50,
        }),
        current_x: 1600,
        current_y: 1600,
        default_x: 800,
        lod: 2,
        endless_pages: false,
    });
    superlight.report_rate = Some(FakeRate::Extended {
        mask: 0x007f,
        current_index: 3,
    });

    let sl_line = devices.add_hidpp_direct("hidraw0", 0xc09b, 0x0003, "SL2", superlight);

    let mut legacy = FakeDevice::mouse("G305", 0x3050_3050);

    legacy.report_rate = Some(FakeRate::Legacy {
        mask: 0x8b,
        current_ms: 4,
    });

    devices.add_hidpp_direct("hidraw1", 0xc53f, 0x0003, "G305", legacy);

    let mice = Mice::new(devices);
    let sl_addr = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };
    let legacy_addr = MouseAddress {
        node: "hidraw1".to_owned(),
        slot: Slot::Receiver(1),
    };

    let sl = mice.read(&sl_addr).unwrap();

    assert_eq!(sl.dpi.as_ref().unwrap().current, 1600);
    assert_eq!(
        sl.report_rate.as_ref().unwrap().supported_hz,
        vec![125, 250, 500, 1000, 2000, 4000, 8000]
    );
    assert_eq!(sl.report_rate.as_ref().unwrap().current_hz, 1000);

    let applied_steps = mice
        .set_steps(&sl_addr, &[400, 800, 1600, 3200], 3)
        .unwrap();

    assert_eq!(applied_steps.current, 3200);
    assert_eq!(applied_steps.active, 3);

    let applied_rate = mice.set_report_rate(&sl_addr, 4000).unwrap();

    assert_eq!(applied_rate.current_hz, 4000);
    assert!(matches!(
        mice.set_report_rate(&sl_addr, 333),
        Err(Error::NotARate { hz: 333 })
    ));

    sl_line
        .state
        .lock()
        .slots
        .get_mut(&DEVICE_DIRECT)
        .unwrap()
        .ignore_rate_writes = true;

    assert!(matches!(
        mice.set_report_rate(&sl_addr, 8000),
        Err(Error::NotConfirmed {
            asked: 8000,
            read_back: 4000
        })
    ));

    let legacy_devices = FakeDevices::default();
    let mut legacy_mouse = FakeDevice::mouse("G403", 0x4030_4030);

    legacy_mouse.report_rate = Some(FakeRate::Legacy {
        mask: 0x8b,
        current_ms: 4,
    });
    legacy_devices.add_hidpp_direct("hidraw5", 0xc083, 0x0003, "G403", legacy_mouse);

    let legacy_mice = Mice::new(legacy_devices);
    let g403_addr = MouseAddress {
        node: "hidraw5".to_owned(),
        slot: Slot::Direct,
    };

    let g403 = legacy_mice.read(&g403_addr).unwrap();

    assert_eq!(
        g403.report_rate.as_ref().unwrap().supported_hz,
        vec![125, 250, 500, 1000]
    );
    assert_eq!(g403.report_rate.as_ref().unwrap().current_hz, 250);
    assert_eq!(
        legacy_mice
            .set_report_rate(&g403_addr, 500)
            .unwrap()
            .current_hz,
        500
    );
    assert!(matches!(
        legacy_mice.set_report_rate(&g403_addr, 2000),
        Err(Error::NotARate { hz: 2000 })
    ));
    assert!(matches!(mice.read(&legacy_addr), Err(Error::NotFound)));
}

#[test]
fn all_three_battery_features_report_charge_and_state() {
    let devices = FakeDevices::default();

    let mut status_mouse = FakeDevice::mouse("MX Master 2S", 1);

    status_mouse.battery = Some(FakeBattery::Status {
        level: 45,
        next_level: 20,
        status: 1,
    });
    devices.add_hidpp_direct("hidraw0", 0x4069, 0x0003, "A", status_mouse);

    let mut voltage_mouse = FakeDevice::mouse("G903", 2);

    voltage_mouse.battery = Some(FakeBattery::Voltage {
        millivolts: 3890,
        flags: 0x00,
    });
    devices.add_hidpp_direct("hidraw1", 0xc086, 0x0003, "B", voltage_mouse);

    let mut unified_mouse = FakeDevice::mouse("MX Master 3S", 3);

    unified_mouse.battery = Some(FakeBattery::Unified {
        capabilities: 0x03,
        soc: 100,
        level_bits: 0x08,
        status: 3,
    });
    devices.add_hidpp_direct("hidraw2", 0xb034, 0x0005, "C", unified_mouse);

    let mice = Mice::new(devices);

    let status = mice
        .read(&MouseAddress {
            node: "hidraw0".to_owned(),
            slot: Slot::Direct,
        })
        .unwrap()
        .battery
        .unwrap();

    assert_eq!(status.source, BatterySource::Status);
    assert_eq!(status.percent, Some(45));
    assert_eq!(status.state, BatteryState::Charging);
    assert_eq!(status.millivolts, None);

    let voltage = mice
        .read(&MouseAddress {
            node: "hidraw1".to_owned(),
            slot: Slot::Direct,
        })
        .unwrap()
        .battery
        .unwrap();

    assert_eq!(voltage.source, BatterySource::Voltage);
    assert_eq!(voltage.millivolts, Some(3890));
    assert_eq!(voltage.percent, Some(60));
    assert_eq!(voltage.level, Some(BatteryLevel::Good));
    assert_eq!(voltage.state, BatteryState::Discharging);

    let unified = mice
        .read(&MouseAddress {
            node: "hidraw2".to_owned(),
            slot: Slot::Direct,
        })
        .unwrap()
        .battery
        .unwrap();

    assert_eq!(unified.source, BatterySource::Unified);
    assert_eq!(unified.percent, Some(100));
    assert_eq!(unified.level, Some(BatteryLevel::Full));
    assert_eq!(unified.state, BatteryState::Full);
}

#[test]
fn asleep_and_gone_in_the_middle_are_typed_errors() {
    let devices = FakeDevices::default();
    let mut sleepy = FakeDevice::mouse("Sleepy Mouse", 0x9999);

    sleepy.asleep = true;

    let mut receiver_slots = BTreeMap::new();

    receiver_slots.insert(1, sleepy);
    devices.add_receiver("hidraw0", 0xc52b, receiver_slots);

    let leaving = devices.add_hidpp_direct(
        "hidraw1",
        0xc094,
        0x0003,
        "LEAVE",
        FakeDevice::mouse("Leaving Mouse", 0x8888),
    );

    leaving.state.lock().fail_after_sends = Some(2);

    let mice = Mice::new(devices);

    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw0".to_owned(),
            slot: Slot::Receiver(1),
        }),
        Err(Error::Asleep)
    ));
    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw1".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::Gone)
    ));
}

#[test]
fn late_answers_from_earlier_questions_and_unasked_reports_are_passed_over() {
    let mut line = FakeLine::with_direct(FakeDevice::mouse("Clean Mouse", 0x1234));

    {
        let mut state = line.state.lock();

        state
            .queued_before_next_reply
            .push_back(vec![0x01, 0x00, 0x05, 0x00]);
        state
            .queued_before_next_reply
            .push_back(long_reply(0x02, 0x00, 0x11, &[4, 5, 0x5a]));
        state.queued_before_next_reply.push_back(long_reply(
            DEVICE_DIRECT,
            0x05,
            0x00,
            &[99, 0, 0],
        ));
        state.queued_before_next_reply.push_back(long_reply(
            DEVICE_DIRECT,
            0x00,
            0x1f,
            &[1, 0, 0x5a],
        ));
    }

    let mut session = Session::new(&mut line, true, true);

    let version = session.protocol_version(DEVICE_DIRECT).unwrap();

    assert_eq!(version, (4, 5));
}

#[test]
fn hostile_devices_never_panic_spin_or_grow_without_bound() {
    let mut flood_line = FakeLine::with_direct(FakeDevice::mouse("Flooder", 1));

    flood_line.state.lock().flood_count = 1000;

    let mut flood_session = Session::new(&mut flood_line, true, true);

    assert!(matches!(
        flood_session.protocol_version(DEVICE_DIRECT),
        Err(Error::Flooded)
    ));

    let mut short_line = FakeLine::with_direct(FakeDevice::mouse("Truncated", 1));

    short_line.state.lock().force_short_garbage = true;

    let mut short_session = Session::new(&mut short_line, true, true);

    assert!(matches!(
        short_session.protocol_version(DEVICE_DIRECT),
        Err(Error::BadAnswer)
    ));

    let mut silent_line = FakeLine::with_direct(FakeDevice::mouse("Silent", 1));

    silent_line.state.lock().silent = true;

    let mut silent_session =
        Session::new(&mut silent_line, true, true).with_timeout(Duration::from_millis(10));

    assert!(matches!(
        silent_session.protocol_version(DEVICE_DIRECT),
        Err(Error::NoAnswerInTime)
    ));

    let mut endless_dpi = FakeDevice::mouse("Endless", 2);

    endless_dpi.dpi = Some(FakeDpi::Extended {
        choices: DpiChoices::List(vec![800]),
        current_x: 800,
        current_y: 800,
        default_x: 800,
        lod: 1,
        endless_pages: true,
    });

    let devices = FakeDevices::default();

    devices.add_hidpp_direct("hidraw0", 0xc09b, 0x0003, "ENDLESS", endless_dpi);

    let mut bad_step = FakeDevice::mouse("ZeroStep", 3);

    bad_step.raw_dpi_entries_override = Some(vec![100, 0xe000, 3200]);
    devices.add_hidpp_direct("hidraw1", 0xc09b, 0x0003, "ZEROSTEP", bad_step);

    let mut huge_name = FakeDevice::mouse("HugeName", 4);

    huge_name.declared_name_len_override = Some(255);
    devices.add_hidpp_direct("hidraw2", 0xc09b, 0x0003, "HUGENAME", huge_name);

    let mice = Mice::new(devices);

    for node in ["hidraw0", "hidraw1", "hidraw2"] {
        assert!(matches!(
            mice.read(&MouseAddress {
                node: node.to_owned(),
                slot: Slot::Direct,
            }),
            Err(Error::BadAnswer)
        ));
    }

    let oversized = vec![0x06_u8; MOST_DESCRIPTOR_BYTES + 1];

    assert_eq!(inspect_descriptor(&oversized), Default::default());

    for truncated in 0..RAW_HIDPP_DESC.len() {
        let _ = inspect_descriptor(&RAW_HIDPP_DESC[..truncated]);
    }

    let _ = inspect_descriptor(&[0xfe, 0xff, 0x00]);
    let _ = inspect_descriptor(&[REPORT_LONG, 0xff, 0xfe]);
}

#[test]
fn a_mouse_holding_its_own_profile_reports_it_and_refuses_host_writes_until_switched() {
    let devices = FakeDevices::default();
    let mut g502 = FakeDevice::mouse("G502 HERO", 0x5020_5020);

    g502.onboard = Some(FakeOnboard {
        profile_count: 5,
        mode: 1,
        active_profile: 2,
    });
    devices.add_hidpp_direct("hidraw0", 0xc08b, 0x0003, "G502", g502);

    let mice = Mice::new(devices);
    let addr = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };

    let mouse = mice.read(&addr).unwrap();

    assert_eq!(
        mouse.storage,
        DpiStorage::OnboardMemory {
            active_profile: 2,
            profile_count: 5,
        }
    );
    assert!(matches!(mice.set_dpi(&addr, 1600), Err(Error::HeldByMouse)));
    assert!(matches!(
        mice.set_steps(&addr, &[800, 1600], 1),
        Err(Error::HeldByMouse)
    ));
    assert!(matches!(
        mice.set_report_rate(&addr, 500),
        Err(Error::HeldByMouse)
    ));

    let switched = mice
        .set_profile_control(&addr, ProfileControl::Host)
        .unwrap();

    assert_eq!(switched, DpiStorage::Host);
    assert_eq!(mice.set_dpi(&addr, 1600).unwrap().current, 1600);
}

#[test]
fn unknown_vendors_and_keyboards_are_never_opened_or_probed() {
    let devices = FakeDevices::default();

    devices.add_raw_node(SysfsNode {
        name: "hidraw0".to_owned(),
        bus: 0x0003,
        vendor: CORSAIR_VENDOR_ID,
        product: 0x1b94,
        hid_name: "Corsair M65 RGB Ultra".to_owned(),
        phys: "usb-0000:00:14.0-1/input0".to_owned(),
        uniq: "CR123".to_owned(),
        major: 240,
        minor: 0,
        descriptor: MOUSE_ONLY_DESCRIPTOR,
    });
    devices.add_raw_node(SysfsNode {
        name: "hidraw1".to_owned(),
        bus: 0x0003,
        vendor: LOGITECH_VENDOR_ID,
        product: 0xc332,
        hid_name: "Logitech Keyboard".to_owned(),
        phys: "usb-0000:00:14.0-2/input0".to_owned(),
        uniq: String::new(),
        major: 240,
        minor: 1,
        descriptor: KEYBOARD_ONLY_DESCRIPTOR,
    });

    let mice = Mice::new(devices.clone());
    let listed = mice.list();

    assert_eq!(listed.len(), 1);
    assert!(matches!(
        &listed[0],
        ListedMouse::Unsupported(mouse)
            if mouse.name == "Corsair M65 RGB Ultra" && mouse.vendor == CORSAIR_VENDOR_ID
    ));
    assert!(devices.opened_nodes().is_empty());

    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw0".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotSupported)
    ));
    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw1".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotAMouse)
    ));
    assert!(devices.opened_nodes().is_empty());
}

#[test]
fn sysfs_machine_checks_names_refuses_symlinks_and_non_character_nodes() {
    let root = env::temp_dir().join(format!("vde-mice-sysfs-{}", process::id()));
    let sysfs = root.join("sys/class/hidraw");
    let dev = root.join("dev");

    let _ = fs::remove_dir_all(&root);

    let make_node = |name: &str, vid: u16, pid: u16, desc: &[u8]| {
        let dir = sysfs.join(name);

        fs::create_dir_all(dir.join("device")).unwrap();
        fs::write(dir.join("dev"), "240:0\n").unwrap();
        fs::write(
            dir.join("device/uevent"),
            format!(
                "HID_ID=0003:{vid:08X}:{pid:08X}\nHID_NAME=Test Device\nHID_PHYS=usb-1/input0\n"
            ),
        )
        .unwrap();
        fs::write(dir.join("device/report_descriptor"), desc).unwrap();
    };

    fs::create_dir_all(&dev).unwrap();
    make_node("hidraw0", LOGITECH_VENDOR_ID, 0xc094, &RAW_HIDPP_DESC);
    make_node("hidraw1", 0x1234, 0x5678, &RAW_MOUSE_DESC);
    make_node("hidraw2", LOGITECH_VENDOR_ID, 0xc332, &RAW_KEYBOARD_DESC);

    fs::write(dev.join("hidraw0"), b"regular file").unwrap();
    symlink(dev.join("hidraw0"), dev.join("hidraw3")).unwrap();
    make_node("hidraw3", LOGITECH_VENDOR_ID, 0xc094, &RAW_HIDPP_DESC);

    let machine = Machine::in_folders(sysfs, dev);

    for bad in [
        "",
        "../etc/passwd",
        "/dev/hidraw0",
        "event0",
        "hidraw",
        "hidraw9999999",
    ] {
        assert!(!is_valid_node_name(bad), "{bad}");
        assert!(matches!(machine.node(bad), Err(Error::NotADevice)));
    }

    let hidpp = machine.node("hidraw0").unwrap();
    let other_mouse = machine.node("hidraw1").unwrap();
    let keyboard = machine.node("hidraw2").unwrap();
    let link_node = machine.node("hidraw3").unwrap();

    assert!(hidpp.can_speak_hidpp());
    assert!(!other_mouse.can_speak_hidpp() && other_mouse.descriptor.has_mouse);
    assert!(!keyboard.can_speak_hidpp() && keyboard.descriptor.has_keyboard);

    assert!(matches!(machine.open(&hidpp), Err(Error::NotADevice)));
    assert!(matches!(machine.open(&link_node), Err(Error::Io(_))));
    assert!(matches!(
        machine.open(&other_mouse),
        Err(Error::NotSupported)
    ));
    assert!(matches!(machine.open(&keyboard), Err(Error::NotSupported)));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn every_razer_table_row_has_valid_bounds_unique_ids_and_fitting_steps() {
    let mut seen = BTreeSet::new();

    for model in razer::MODELS {
        assert_eq!(model.vendor, RAZER_VENDOR_ID);
        assert!(
            seen.insert((model.vendor, model.product)),
            "duplicate razer model {:04x}:{:04x}",
            model.vendor,
            model.product
        );
        assert!(!model.name.is_empty());

        let range = model.dpi_range();

        assert!(range.is_valid());
        assert!((range.max - range.min).is_multiple_of(range.step));
        assert!(model.max_steps >= 1 && usize::from(model.max_steps) <= MOST_STEPS);
        assert!(model.max_steps <= razer::MAX_DPI_STAGES);

        let rates = model.supported_rates();

        for window in rates.windows(2) {
            assert!(window[0] < window[1]);
        }
    }
}

#[test]
fn a_razer_mouse_lists_reads_sets_dpi_steps_rate_and_battery_and_reads_them_back() {
    let devices = FakeDevices::default();
    let dav3_line = FakeRazerLine::new(FakeRazerState::wired_v1("PM231234567890"));
    let v4_line = FakeRazerLine::new(FakeRazerState::wired_v1("PM259999999999"));
    let orochi_line = FakeRazerLine::new(FakeRazerState::wired_v1("PM210000000001"));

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
        dav3_line.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw1".to_owned(),
            bus: 0x0003,
            vendor: RAZER_VENDOR_ID,
            product: 0x00e6,
            hid_name: "Razer Viper V4 Pro".to_owned(),
            phys: "usb-0000:00:14.0-2/input3".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 1,
            descriptor: DescriptorSummary::default().with_usage_page(0xff00),
        },
        v4_line.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw2".to_owned(),
            bus: 0x0003,
            vendor: RAZER_VENDOR_ID,
            product: 0x0094,
            hid_name: "Razer Orochi V2".to_owned(),
            phys: "usb-0000:00:14.0-3/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 2,
            descriptor: MOUSE_ONLY_DESCRIPTOR,
        },
        orochi_line.clone(),
    );

    let mice = Mice::new(devices);
    let listed = mice.list();

    assert_eq!(listed.len(), 3);

    let ListedMouse::Supported(dav3) = &listed[0] else {
        panic!("expected supported DeathAdder V3 Pro");
    };
    let ListedMouse::Supported(v4) = &listed[1] else {
        panic!("expected supported Viper V4 Pro");
    };
    let ListedMouse::Supported(orochi) = &listed[2] else {
        panic!("expected supported Orochi V2");
    };

    assert_eq!(dav3.name, "Razer DeathAdder V3 Pro (Wired)");
    assert_eq!(dav3.storage, DpiStorage::DeviceMemoryOnly);
    assert_eq!(
        dav3.stable_id().as_deref(),
        Some("1532:00b6:serial-PM231234567890")
    );
    assert_eq!(dav3.dpi.as_ref().unwrap().current, 1600);
    assert!(dav3.dpi.as_ref().unwrap().current_known);
    assert_eq!(
        dav3.dpi.as_ref().unwrap().writes_to,
        WriteTarget::DeviceMemory
    );
    assert_eq!(dav3.report_rate.as_ref().unwrap().current_hz, 1000);
    assert_eq!(
        dav3.report_rate.as_ref().unwrap().supported_hz,
        vec![125, 500, 1000]
    );

    let dav3_bat = dav3.battery.unwrap();

    assert_eq!(dav3_bat.source, BatterySource::Direct);
    assert_eq!(dav3_bat.percent, Some(80));
    assert_eq!(dav3_bat.state, BatteryState::Charging);

    assert_eq!(
        v4.report_rate.as_ref().unwrap().supported_hz,
        vec![125, 500, 1000, 2000, 4000, 8000]
    );
    assert_eq!(orochi.battery.unwrap().state, BatteryState::Discharging);

    let applied_dpi = mice.set_dpi(&dav3.address, 3200).unwrap();

    assert_eq!(applied_dpi.current, 3200);
    assert_eq!(applied_dpi.writes_to, WriteTarget::DeviceMemory);
    assert_eq!(applied_dpi.confirmation, Confirmation::Confirmed);

    let applied_steps = mice
        .set_steps(&dav3.address, &[400, 800, 1600, 3200], 2)
        .unwrap();

    assert_eq!(applied_steps.current, 1600);
    assert_eq!(applied_steps.steps, vec![400, 800, 1600, 3200]);
    assert_eq!(applied_steps.active, 2);
    assert_eq!(applied_steps.confirmation, Confirmation::Confirmed);

    let applied_rate_v1 = mice.set_report_rate(&dav3.address, 500).unwrap();

    assert_eq!(applied_rate_v1.current_hz, 500);
    assert_eq!(applied_rate_v1.confirmation, Confirmation::Confirmed);

    let applied_rate_v2 = mice.set_report_rate(&v4.address, 4000).unwrap();

    assert_eq!(applied_rate_v2.current_hz, 4000);
    assert_eq!(applied_rate_v2.confirmation, Confirmation::Confirmed);

    assert!(matches!(
        mice.set_dpi(&dav3.address, 125),
        Err(Error::OutOfRange { dpi: 125 })
    ));
    assert!(matches!(
        mice.set_report_rate(&dav3.address, 2000),
        Err(Error::NotARate { hz: 2000 })
    ));
    assert!(matches!(
        mice.set_steps(&dav3.address, &[400, 800, 1200, 1600, 2000, 2400], 0),
        Err(Error::InvalidSteps)
    ));

    dav3_line.state.lock().ignore_dpi_writes = true;

    assert!(matches!(
        mice.set_dpi(&dav3.address, 800),
        Err(Error::NotConfirmed {
            asked: 800,
            read_back: 1600
        })
    ));
}

#[test]
fn razer_faults_cover_asleep_refused_busy_nonsense_flood_and_gone() {
    let make = |fault: RazerFault| {
        let devices = FakeDevices::default();
        let mut state = FakeRazerState::wired_v1("SERIAL1");

        state.fault = fault;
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
            FakeRazerLine::new(state),
        );

        Mice::new(devices)
    };
    let addr = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };

    assert!(matches!(
        make(RazerFault::Asleep).read(&addr),
        Err(Error::Asleep)
    ));
    assert!(matches!(
        make(RazerFault::Refused).read(&addr),
        Err(Error::ProtocolError { code: 0x03 })
    ));
    assert!(matches!(
        make(RazerFault::Busy).read(&addr),
        Err(Error::Busy)
    ));
    assert!(make(RazerFault::BusyOnce).read(&addr).is_ok());
    assert!(matches!(
        make(RazerFault::BadCrc).read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(RazerFault::Truncated).read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(RazerFault::FloodMismatch).read(&addr),
        Err(Error::Flooded)
    ));
    assert!(matches!(
        make(RazerFault::GoneOnSendAfter(1)).read(&addr),
        Err(Error::Gone)
    ));
    assert!(matches!(
        make(RazerFault::GoneOnGetAfter(1)).read(&addr),
        Err(Error::Gone)
    ));
}

#[test]
fn an_unlisted_razer_model_never_gets_a_single_byte() {
    let devices = FakeDevices::default();
    let line = FakeRazerLine::new(FakeRazerState::wired_v1("UNLISTED"));

    devices.add_custom_node(
        SysfsNode {
            name: "hidraw0".to_owned(),
            bus: 0x0003,
            vendor: RAZER_VENDOR_ID,
            product: 0x00ff,
            hid_name: "Razer Unknown Future Mouse".to_owned(),
            phys: "usb-0000:00:14.0-1/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 0,
            descriptor: MOUSE_ONLY_DESCRIPTOR,
        },
        line.clone(),
    );

    let mice = Mice::new(devices.clone());
    let listed = mice.list();

    assert_eq!(listed.len(), 1);
    assert!(matches!(listed[0], ListedMouse::Unsupported(_)));
    assert!(devices.opened_nodes().is_empty());
    assert_eq!(line.state.lock().send_count, 0);
    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw0".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotSupported)
    ));
    assert_eq!(line.state.lock().send_count, 0);
}

#[test]
fn every_steelseries_table_row_has_valid_bounds_unique_ids_and_fitting_steps() {
    let mut seen = BTreeSet::new();

    for model in steelseries::MODELS {
        assert_eq!(model.vendor, STEELSERIES_VENDOR_ID);
        assert!(
            seen.insert((model.vendor, model.product)),
            "duplicate steelseries model {:04x}:{:04x}",
            model.vendor,
            model.product
        );
        assert!(!model.name.is_empty());
        assert!(model.max_steps >= 1 && usize::from(model.max_steps) <= MOST_STEPS);

        match model.dpi {
            steelseries::DpiSpec::List(values) => {
                assert!(!values.is_empty());

                for window in values.windows(2) {
                    assert!(window[0] < window[1]);
                }
            }

            steelseries::DpiSpec::Range { min, max, step } => {
                let range = DpiRange { min, max, step };

                assert!(range.is_valid());
                assert!((max - min).is_multiple_of(step));
            }
        }

        for window in model.report_rates.windows(2) {
            assert!(window[0] < window[1]);
        }
    }
}

#[test]
fn steelseries_mice_across_protocols_write_volatile_only_and_mark_unreadable_values_unconfirmed() {
    let devices = FakeDevices::default();
    let v1_line = FakeSteelSeriesLine::new(FakeSteelSeriesState::new(steelseries::Protocol::V1));
    let v2_line = FakeSteelSeriesLine::new(FakeSteelSeriesState::new(steelseries::Protocol::V2));
    let v3_line = FakeSteelSeriesLine::new(FakeSteelSeriesState::new(steelseries::Protocol::V3));
    let v4_line = FakeSteelSeriesLine::new(FakeSteelSeriesState::new(steelseries::Protocol::V4));

    let v1_desc = DescriptorSummary::default().with_usage_page(0xff00);
    let modern_desc = DescriptorSummary::default()
        .with_usage_page(0x0001)
        .with_report_id(0x01);

    devices.add_custom_node(
        SysfsNode {
            name: "hidraw0".to_owned(),
            bus: 0x0003,
            vendor: STEELSERIES_VENDOR_ID,
            product: 0x1702,
            hid_name: "SteelSeries Rival 100".to_owned(),
            phys: "usb-0000:00:14.0-1/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 0,
            descriptor: v1_desc,
        },
        v1_line.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw1".to_owned(),
            bus: 0x0003,
            vendor: STEELSERIES_VENDOR_ID,
            product: 0x1720,
            hid_name: "SteelSeries Rival 310".to_owned(),
            phys: "usb-0000:00:14.0-2/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 1,
            descriptor: modern_desc,
        },
        v2_line.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw2".to_owned(),
            bus: 0x0003,
            vendor: STEELSERIES_VENDOR_ID,
            product: 0x1724,
            hid_name: "SteelSeries Rival 600".to_owned(),
            phys: "usb-0000:00:14.0-3/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 2,
            descriptor: modern_desc,
        },
        v3_line.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw3".to_owned(),
            bus: 0x0003,
            vendor: STEELSERIES_VENDOR_ID,
            product: 0x1726,
            hid_name: "SteelSeries Rival 650".to_owned(),
            phys: "usb-0000:00:14.0-4/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 3,
            descriptor: modern_desc,
        },
        v4_line.clone(),
    );

    let mice = Mice::new(devices);
    let listed = mice.list();

    assert_eq!(listed.len(), 4);

    let ListedMouse::Supported(rival100) = &listed[0] else {
        panic!("expected Rival 100");
    };
    let ListedMouse::Supported(rival310) = &listed[1] else {
        panic!("expected Rival 310");
    };
    let ListedMouse::Supported(rival600) = &listed[2] else {
        panic!("expected Rival 600");
    };
    let ListedMouse::Supported(rival650) = &listed[3] else {
        panic!("expected Rival 650");
    };

    assert_eq!(rival100.storage, DpiStorage::Host);
    assert!(!rival100.dpi.as_ref().unwrap().current_known);
    assert!(!rival100.report_rate.as_ref().unwrap().current_known);
    assert!(rival310.dpi.as_ref().unwrap().current_known);
    assert_eq!(rival310.dpi.as_ref().unwrap().current, 800);
    assert!(!rival310.report_rate.as_ref().unwrap().current_known);
    assert!(!rival600.dpi.as_ref().unwrap().current_known);
    assert!(!rival650.dpi.as_ref().unwrap().current_known);

    let v1_dpi = mice.set_dpi(&rival100.address, 1000).unwrap();

    assert_eq!(v1_dpi.confirmation, Confirmation::Unconfirmed);
    assert_eq!(v1_dpi.writes_to, WriteTarget::Volatile);
    assert_eq!(v1_line.state.lock().slot_raw, [6, 6]);

    let v2_dpi = mice.set_dpi(&rival310.address, 1600).unwrap();

    assert_eq!(v2_dpi.current, 1600);
    assert_eq!(v2_dpi.confirmation, Confirmation::Confirmed);
    assert_eq!(v2_dpi.writes_to, WriteTarget::Volatile);

    let v2_steps = mice.set_steps(&rival310.address, &[800, 2400], 1).unwrap();

    assert_eq!(v2_steps.confirmation, Confirmation::Confirmed);
    assert_eq!(v2_steps.steps, vec![800, 2400]);

    let v2_rate = mice.set_report_rate(&rival310.address, 500).unwrap();

    assert_eq!(v2_rate.current_hz, 500);
    assert_eq!(v2_rate.confirmation, Confirmation::Unconfirmed);

    let v3_dpi = mice.set_dpi(&rival600.address, 1200).unwrap();

    assert_eq!(v3_dpi.confirmation, Confirmation::Unconfirmed);

    let v4_dpi = mice.set_dpi(&rival650.address, 2000).unwrap();

    assert_eq!(v4_dpi.confirmation, Confirmation::Unconfirmed);
    assert_eq!(
        mice.set_report_rate(&rival650.address, 250)
            .unwrap()
            .confirmation,
        Confirmation::Unconfirmed
    );

    for sent in &v1_line.state.lock().sent {
        assert_ne!(sent[1], 0x09);
    }

    for sent in &v2_line.state.lock().sent {
        assert_ne!(sent[1], 0x59);
    }

    for sent in &v3_line.state.lock().sent {
        assert_ne!(sent[1], 0x09);
    }

    for sent in &v4_line.state.lock().sent {
        assert_ne!(sent[1], 0x09);
    }

    v2_line.state.lock().ignore_dpi_writes = true;

    assert!(matches!(
        mice.set_dpi(&rival310.address, 3200),
        Err(Error::NotConfirmed {
            asked: 3200,
            read_back: 800
        })
    ));
}

#[test]
fn steelseries_faults_and_unlisted_models_are_handled_safely() {
    let make_v2 = |fault: SteelSeriesFault| {
        let devices = FakeDevices::default();
        let mut state = FakeSteelSeriesState::new(steelseries::Protocol::V2);

        state.fault = fault;
        devices.add_custom_node(
            SysfsNode {
                name: "hidraw0".to_owned(),
                bus: 0x0003,
                vendor: STEELSERIES_VENDOR_ID,
                product: 0x1720,
                hid_name: "SteelSeries Rival 310".to_owned(),
                phys: "usb-0000:00:14.0-1/input0".to_owned(),
                uniq: String::new(),
                major: 240,
                minor: 0,
                descriptor: DescriptorSummary::default()
                    .with_usage_page(0x0001)
                    .with_report_id(0x01),
            },
            FakeSteelSeriesLine::new(state),
        );

        Mice::new(devices)
    };
    let addr = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };

    assert!(matches!(
        make_v2(SteelSeriesFault::Silent).read(&addr),
        Err(Error::NoAnswerInTime)
    ));
    assert!(matches!(
        make_v2(SteelSeriesFault::BadActive).read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make_v2(SteelSeriesFault::FloodShort).read(&addr),
        Err(Error::Flooded)
    ));
    assert!(matches!(
        make_v2(SteelSeriesFault::GoneAfter(0)).read(&addr),
        Err(Error::Gone)
    ));
    assert!(matches!(
        make_v2(SteelSeriesFault::GoneAfter(1)).set_steps(&addr, &[800, 1600], 0),
        Err(Error::Gone)
    ));

    let devices = FakeDevices::default();
    let unlisted_line =
        FakeSteelSeriesLine::new(FakeSteelSeriesState::new(steelseries::Protocol::V2));

    devices.add_custom_node(
        SysfsNode {
            name: "hidraw9".to_owned(),
            bus: 0x0003,
            vendor: STEELSERIES_VENDOR_ID,
            product: 0x9999,
            hid_name: "SteelSeries Unknown".to_owned(),
            phys: "usb-0000:00:14.0-9/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 9,
            descriptor: DescriptorSummary::default()
                .with_usage_page(0x0001)
                .with_report_id(0x01),
        },
        unlisted_line.clone(),
    );

    let mice = Mice::new(devices.clone());

    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw9".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotSupported)
    ));
    assert!(devices.opened_nodes().is_empty());
    assert!(unlisted_line.state.lock().sent.is_empty());
}

#[test]
fn every_sinowealth_table_row_has_valid_bounds_unique_ids_and_fitting_steps() {
    let mut seen = BTreeSet::new();

    for model in sinowealth::MODELS {
        assert!(matches!(
            model.vendor,
            SINOWEALTH_VENDOR_ID | GLORIOUS_VENDOR_ID
        ));
        assert!(
            seen.insert((model.vendor, model.product, *model.firmware)),
            "duplicate sinowealth model {:04x}:{:04x}:{:?}",
            model.vendor,
            model.product,
            model.firmware
        );
        assert!(!model.name.is_empty());

        let range = DpiRange {
            min: model.dpi_min,
            max: model.dpi_max,
            step: model.dpi_step,
        };

        assert!(range.is_valid());
        assert!((range.max - range.min).is_multiple_of(range.step));
        assert!(model.max_steps >= 1 && usize::from(model.max_steps) <= MOST_STEPS);

        for window in model.report_rates.windows(2) {
            assert!(window[0] < window[1]);
        }
    }
}

#[test]
fn a_glorious_sinowealth_mouse_reads_modifies_dpi_steps_and_rate_preserving_lights() {
    let devices = FakeDevices::default();
    let line = FakeSinowealthLine::new(FakeSinowealthState::glorious_model_o());
    let desc = DescriptorSummary::default()
        .with_usage_page(0xff00)
        .with_report_id(sinowealth::REPORT_ID_CONFIG)
        .with_report_id(sinowealth::REPORT_ID_CMD);

    devices.add_raw_node(SysfsNode {
        name: "hidraw0".to_owned(),
        bus: 0x0003,
        vendor: SINOWEALTH_VENDOR_ID,
        product: 0x0036,
        hid_name: "Glorious Model O".to_owned(),
        phys: "usb-0000:00:14.0-1/input0".to_owned(),
        uniq: String::new(),
        major: 240,
        minor: 0,
        descriptor: MOUSE_ONLY_DESCRIPTOR,
    });
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw1".to_owned(),
            bus: 0x0003,
            vendor: SINOWEALTH_VENDOR_ID,
            product: 0x0036,
            hid_name: "Glorious Model O".to_owned(),
            phys: "usb-0000:00:14.0-1/input1".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 1,
            descriptor: desc,
        },
        line.clone(),
    );

    let mice = Mice::new(devices);
    let listed = mice.list();

    assert_eq!(listed.len(), 1);

    let ListedMouse::Supported(glorious) = &listed[0] else {
        panic!("expected supported Glorious Model O");
    };

    assert_eq!(glorious.name, "Glorious Model O/O-");
    assert_eq!(glorious.storage, DpiStorage::DeviceMemoryOnly);
    assert_eq!(glorious.dpi.as_ref().unwrap().current, 800);
    assert_eq!(
        glorious.dpi.as_ref().unwrap().writes_to,
        WriteTarget::DeviceMemory
    );
    assert_eq!(glorious.report_rate.as_ref().unwrap().current_hz, 1000);
    assert_eq!(glorious.battery, None);

    let applied_dpi = mice.set_dpi(&glorious.address, 1200).unwrap();

    assert_eq!(applied_dpi.current, 1200);
    assert_eq!(applied_dpi.writes_to, WriteTarget::DeviceMemory);
    assert_eq!(applied_dpi.confirmation, Confirmation::Confirmed);

    let applied_steps = mice
        .set_steps(&glorious.address, &[400, 800, 1600, 3200, 6400], 3)
        .unwrap();

    assert_eq!(applied_steps.current, 3200);
    assert_eq!(applied_steps.steps, vec![400, 800, 1600, 3200, 6400]);
    assert_eq!(applied_steps.active, 3);
    assert_eq!(applied_steps.confirmation, Confirmation::Confirmed);

    let applied_rate = mice.set_report_rate(&glorious.address, 500).unwrap();

    assert_eq!(applied_rate.current_hz, 500);
    assert_eq!(applied_rate.confirmation, Confirmation::Confirmed);

    {
        let state = line.state.lock();

        assert_eq!(state.config[53], 0x02);
        assert_eq!(state.config[57], 0xaa);
        assert_eq!(state.config[58], 0xbb);
        assert_eq!(state.config[59], 0xcc);
        assert_eq!(state.config[129], 0x01);
    }

    line.state.lock().ignore_config_writes = true;

    assert!(matches!(
        mice.set_dpi(&glorious.address, 2000),
        Err(Error::NotConfirmed {
            asked: 2000,
            read_back: 3200
        })
    ));
}

#[test]
fn sinowealth_faults_unknown_firmware_and_unlisted_pids_are_handled_safely() {
    let desc = DescriptorSummary::default()
        .with_usage_page(0xff00)
        .with_report_id(sinowealth::REPORT_ID_CONFIG)
        .with_report_id(sinowealth::REPORT_ID_CMD);
    let make = |fault: SinowealthFault, firmware: [u8; 4]| {
        let devices = FakeDevices::default();
        let mut state = FakeSinowealthState::glorious_model_o();

        state.fault = fault;
        state.firmware = firmware;

        let line = FakeSinowealthLine::new(state);

        devices.add_custom_node(
            SysfsNode {
                name: "hidraw0".to_owned(),
                bus: 0x0003,
                vendor: SINOWEALTH_VENDOR_ID,
                product: 0x0036,
                hid_name: "Glorious Model O".to_owned(),
                phys: "usb-0000:00:14.0-1/input1".to_owned(),
                uniq: String::new(),
                major: 240,
                minor: 0,
                descriptor: desc,
            },
            line.clone(),
        );

        (Mice::new(devices), line)
    };
    let addr = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };

    assert!(matches!(
        make(SinowealthFault::NoAnswerInTime, *b"V103")
            .0
            .read(&addr),
        Err(Error::NoAnswerInTime)
    ));
    assert!(matches!(
        make(SinowealthFault::BadCommandEcho, *b"V103")
            .0
            .read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(SinowealthFault::UnknownSensor, *b"V103").0.read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(SinowealthFault::TruncatedConfig, *b"V103")
            .0
            .read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(SinowealthFault::GoneAfter(1), *b"V103").0.read(&addr),
        Err(Error::Gone)
    ));
    assert!(matches!(
        make(SinowealthFault::GoneAfter(4), *b"V103")
            .0
            .set_dpi(&addr, 1200),
        Err(Error::Gone)
    ));

    let (unknown_fw_mice, unknown_fw_line) = make(SinowealthFault::None, *b"9999");

    assert!(matches!(
        unknown_fw_mice.set_dpi(&addr, 800),
        Err(Error::NotSupported)
    ));
    assert_eq!(unknown_fw_line.state.lock().config_writes, 0);

    let devices = FakeDevices::default();
    let unlisted_sino = FakeSinowealthLine::new(FakeSinowealthState::glorious_model_o());
    let unlisted_glorious = FakeSinowealthLine::new(FakeSinowealthState::glorious_model_o());

    devices.add_custom_node(
        SysfsNode {
            name: "hidraw8".to_owned(),
            bus: 0x0003,
            vendor: SINOWEALTH_VENDOR_ID,
            product: 0x9999,
            hid_name: "Sinowealth Unknown".to_owned(),
            phys: "usb-0000:00:14.0-8/input1".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 8,
            descriptor: desc,
        },
        unlisted_sino.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw9".to_owned(),
            bus: 0x0003,
            vendor: GLORIOUS_VENDOR_ID,
            product: 0x9999,
            hid_name: "Glorious Unknown".to_owned(),
            phys: "usb-0000:00:14.0-9/input1".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 9,
            descriptor: desc,
        },
        unlisted_glorious.clone(),
    );

    let mice = Mice::new(devices.clone());

    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw8".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotSupported)
    ));
    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw9".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotSupported)
    ));
    assert!(devices.opened_nodes().is_empty());
    assert_eq!(unlisted_sino.state.lock().feature_sends, 0);
    assert_eq!(unlisted_glorious.state.lock().feature_sends, 0);
}

#[test]
fn every_roccat_table_row_has_valid_bounds_unique_ids_and_fitting_steps() {
    let mut seen = BTreeSet::new();

    for model in roccat::MODELS {
        assert_eq!(model.vendor, ROCCAT_VENDOR_ID);
        assert!(
            seen.insert((model.vendor, model.product)),
            "duplicate roccat model {:04x}:{:04x}",
            model.vendor,
            model.product
        );
        assert!(!model.name.is_empty());

        let range = model.dpi_range();

        assert!(range.is_valid());
        assert!((range.max - range.min).is_multiple_of(range.step));
        assert!(model.max_steps >= 1 && usize::from(model.max_steps) <= MOST_STEPS);
        assert!(model.max_steps <= roccat::MAX_STEPS);

        for window in model.report_rates.windows(2) {
            assert!(window[0] < window[1]);
        }
    }
}

#[test]
fn roccat_kone_xtd_pure_and_emp_read_and_write_dpi_steps_and_rate_preserving_lights() {
    let devices = FakeDevices::default();
    let xtd_line = FakeRoccatLine::new(FakeRoccatState::new(roccat::Variant::KoneXtd));
    let pure_line = FakeRoccatLine::new(FakeRoccatState::new(roccat::Variant::KonePure));
    let emp_line = FakeRoccatLine::new(FakeRoccatState::new(roccat::Variant::KoneEmp));
    let desc = DescriptorSummary::default()
        .with_usage_page(0xff00)
        .with_report_id(roccat::REPORT_ID_CONTROL)
        .with_report_id(roccat::REPORT_ID_PROFILE)
        .with_report_id(roccat::REPORT_ID_SETTINGS)
        .with_report_id(roccat::REPORT_ID_KEY_MAPPING);

    devices.add_custom_node(
        SysfsNode {
            name: "hidraw0".to_owned(),
            bus: 0x0003,
            vendor: ROCCAT_VENDOR_ID,
            product: 0x2e22,
            hid_name: "ROCCAT Kone XTD".to_owned(),
            phys: "usb-0000:00:14.0-1/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 0,
            descriptor: desc,
        },
        xtd_line.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw1".to_owned(),
            bus: 0x0003,
            vendor: ROCCAT_VENDOR_ID,
            product: 0x2dc2,
            hid_name: "ROCCAT Kone Pure".to_owned(),
            phys: "usb-0000:00:14.0-2/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 1,
            descriptor: desc,
        },
        pure_line.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw2".to_owned(),
            bus: 0x0003,
            vendor: ROCCAT_VENDOR_ID,
            product: 0x2e24,
            hid_name: "ROCCAT Kone EMP".to_owned(),
            phys: "usb-0000:00:14.0-3/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 2,
            descriptor: desc,
        },
        emp_line.clone(),
    );

    let mice = Mice::new(devices);
    let listed = mice.list();

    assert_eq!(listed.len(), 3);

    let ListedMouse::Supported(xtd) = &listed[0] else {
        panic!("expected Kone XTD");
    };
    let ListedMouse::Supported(pure) = &listed[1] else {
        panic!("expected Kone Pure");
    };
    let ListedMouse::Supported(emp) = &listed[2] else {
        panic!("expected Kone EMP");
    };

    assert_eq!(xtd.storage, DpiStorage::DeviceMemoryOnly);
    assert_eq!(xtd.dpi.as_ref().unwrap().current, 800);
    assert_eq!(pure.dpi.as_ref().unwrap().current, 800);
    assert_eq!(emp.dpi.as_ref().unwrap().current, 800);
    assert_eq!(emp.report_rate.as_ref().unwrap().current_hz, 1000);

    assert_eq!(
        mice.set_dpi(&xtd.address, 1250).unwrap().confirmation,
        Confirmation::Confirmed
    );
    assert_eq!(
        mice.set_dpi(&pure.address, 1600).unwrap().confirmation,
        Confirmation::Confirmed
    );
    assert_eq!(
        mice.set_dpi(&emp.address, 2400).unwrap().confirmation,
        Confirmation::Confirmed
    );

    let emp_steps = mice
        .set_steps(&emp.address, &[400, 800, 1600, 3200], 2)
        .unwrap();

    assert_eq!(emp_steps.current, 1600);
    assert_eq!(emp_steps.steps, vec![400, 800, 1600, 3200]);
    assert_eq!(emp_steps.active, 2);
    assert_eq!(emp_steps.confirmation, Confirmation::Confirmed);

    assert_eq!(
        mice.set_report_rate(&emp.address, 500).unwrap().current_hz,
        500
    );

    assert_eq!(xtd_line.state.lock().settings[24], 0x77);
    assert_eq!(pure_line.state.lock().settings[22], 0x55);
    assert_eq!(emp_line.state.lock().settings[24], 0x11);
    assert_eq!(emp_line.state.lock().settings[25], 0x22);
    assert_eq!(emp_line.state.lock().settings[26], 0x33);

    emp_line.state.lock().ignore_writes = true;

    assert!(matches!(
        mice.set_dpi(&emp.address, 4000),
        Err(Error::NotConfirmed {
            asked: 4000,
            read_back: 1600
        })
    ));
}

#[test]
fn roccat_faults_unlisted_roccat_and_corsair_mice_are_handled_safely() {
    let desc = DescriptorSummary::default()
        .with_usage_page(0xff00)
        .with_report_id(roccat::REPORT_ID_CONTROL)
        .with_report_id(roccat::REPORT_ID_PROFILE)
        .with_report_id(roccat::REPORT_ID_SETTINGS)
        .with_report_id(roccat::REPORT_ID_KEY_MAPPING);
    let make = |fault: RoccatFault| {
        let devices = FakeDevices::default();
        let mut state = FakeRoccatState::new(roccat::Variant::KoneEmp);

        state.fault = fault;
        devices.add_custom_node(
            SysfsNode {
                name: "hidraw0".to_owned(),
                bus: 0x0003,
                vendor: ROCCAT_VENDOR_ID,
                product: 0x2e24,
                hid_name: "ROCCAT Kone EMP".to_owned(),
                phys: "usb-0000:00:14.0-1/input0".to_owned(),
                uniq: String::new(),
                major: 240,
                minor: 0,
                descriptor: desc,
            },
            FakeRoccatLine::new(state),
        );

        Mice::new(devices)
    };
    let addr = MouseAddress {
        node: "hidraw0".to_owned(),
        slot: Slot::Direct,
    };

    assert!(matches!(
        make(RoccatFault::Refused).read(&addr),
        Err(Error::ProtocolError { code: 0x02 })
    ));
    assert!(matches!(
        make(RoccatFault::Busy).read(&addr),
        Err(Error::Busy)
    ));
    assert!(make(RoccatFault::BusyOnce).read(&addr).is_ok());
    assert!(matches!(
        make(RoccatFault::NeverReady).read(&addr),
        Err(Error::NoAnswerInTime)
    ));
    assert!(matches!(
        make(RoccatFault::BadStatus).read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(RoccatFault::BadChecksum).read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(RoccatFault::Truncated).read(&addr),
        Err(Error::BadAnswer)
    ));
    assert!(matches!(
        make(RoccatFault::GoneAfter(0)).read(&addr),
        Err(Error::Gone)
    ));
    assert!(matches!(
        make(RoccatFault::GoneAfter(2)).set_dpi(&addr, 1600),
        Err(Error::Gone)
    ));

    let devices = FakeDevices::default();
    let unlisted_roccat = FakeRoccatLine::new(FakeRoccatState::new(roccat::Variant::KoneEmp));
    let corsair_line = FakeRazerLine::new(FakeRazerState::wired_v1("CORSAIR"));

    devices.add_custom_node(
        SysfsNode {
            name: "hidraw5".to_owned(),
            bus: 0x0003,
            vendor: ROCCAT_VENDOR_ID,
            product: 0x9999,
            hid_name: "ROCCAT Unknown".to_owned(),
            phys: "usb-0000:00:14.0-5/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 5,
            descriptor: desc,
        },
        unlisted_roccat.clone(),
    );
    devices.add_custom_node(
        SysfsNode {
            name: "hidraw6".to_owned(),
            bus: 0x0003,
            vendor: CORSAIR_VENDOR_ID,
            product: 0x1b94,
            hid_name: "Corsair M65 RGB Ultra".to_owned(),
            phys: "usb-0000:00:14.0-6/input0".to_owned(),
            uniq: String::new(),
            major: 240,
            minor: 6,
            descriptor: MOUSE_ONLY_DESCRIPTOR,
        },
        corsair_line.clone(),
    );

    let mice = Mice::new(devices.clone());

    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw5".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotSupported)
    ));
    assert!(matches!(
        mice.read(&MouseAddress {
            node: "hidraw6".to_owned(),
            slot: Slot::Direct,
        }),
        Err(Error::NotSupported)
    ));
    assert!(devices.opened_nodes().is_empty());
    assert_eq!(unlisted_roccat.state.lock().feature_sends, 0);
    assert_eq!(corsair_line.state.lock().send_count, 0);
}
