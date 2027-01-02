use std::{
    collections::BTreeMap,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode,
    SynchronizationCode, UinputAbsSetup, uinput::VirtualDevice,
};
use parking_lot::Mutex;
use vde_config::{AxisRange, Gamepad, GamepadButton, StickSettings};
use vde_pads::{
    AbsSetter, FactoryAbsCache, LinuxAbsSetter, LiveOptions, LivePad, PadState, VENDOR_MICROSOFT,
    apply_kernel_abs, discover,
};

#[test]
#[ignore]
fn real_uinput_gamepad_is_discovered_read_live_and_calibrated_via_eviocsabs() {
    let mut keys = AttributeSet::<KeyCode>::new();

    keys.insert(KeyCode::BTN_SOUTH);
    keys.insert(KeyCode::BTN_EAST);
    keys.insert(KeyCode::BTN_NORTH);
    keys.insert(KeyCode::BTN_WEST);
    keys.insert(KeyCode::BTN_TL);
    keys.insert(KeyCode::BTN_TR);
    keys.insert(KeyCode::BTN_SELECT);
    keys.insert(KeyCode::BTN_START);

    let stick = AbsInfo::new(0, -32768, 32767, 16, 128, 0);
    let trigger = AbsInfo::new(0, 0, 255, 0, 0, 0);

    let mut virtual_pad = VirtualDevice::builder()
        .unwrap()
        .name("VDE Virtual Test Gamepad")
        .input_id(InputId::new(
            BusType::BUS_USB,
            VENDOR_MICROSOFT,
            0x0b12,
            0x050f,
        ))
        .with_keys(&keys)
        .unwrap()
        .with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_X, stick))
        .unwrap()
        .with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_Y, stick))
        .unwrap()
        .with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_Z, trigger))
        .unwrap()
        .build()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(3);
    let pad = loop {
        if let Some(found) = discover()
            .into_iter()
            .find(|pad| pad.name == "VDE Virtual Test Gamepad")
        {
            break found;
        }

        assert!(Instant::now() < deadline, "virtual gamepad never appeared");

        thread::sleep(Duration::from_millis(25));
    };

    let setter = LinuxAbsSetter::open(&pad.node).unwrap();
    let mut cache = FactoryAbsCache::default();
    let settings = Gamepad {
        left_stick: StickSettings {
            inner_dead_zone: 0.2,
            range_x: Some(AxisRange {
                min: -30000,
                center: 0,
                max: 30000,
            }),
            ..StickSettings::default()
        },
        buttons: BTreeMap::from([(GamepadButton::South, GamepadButton::East)]),
        ..Gamepad::default()
    };

    assert!(apply_kernel_abs(&pad, &settings, &setter, &mut cache).unwrap());

    let after = setter.get_abs(AbsoluteAxisCode::ABS_X).unwrap();

    assert_eq!((after.min, after.max), (-30000, 30000));
    assert_eq!(after.flat, 6000);

    let seen = Arc::new(Mutex::new(Vec::<PadState>::new()));
    let seen_cb = Arc::clone(&seen);
    let live = LivePad::open(
        &pad,
        settings,
        LiveOptions {
            coalesce: Duration::from_millis(5),
            ..LiveOptions::default()
        },
        move |state| seen_cb.lock().push(state),
    )
    .unwrap();

    virtual_pad
        .emit(&[
            InputEvent::new(EventType::KEY.0, KeyCode::BTN_SOUTH.0, 1),
            InputEvent::new(EventType::ABSOLUTE.0, AbsoluteAxisCode::ABS_X.0, 30000),
            InputEvent::new(
                EventType::SYNCHRONIZATION.0,
                SynchronizationCode::SYN_REPORT.0,
                0,
            ),
        ])
        .unwrap();

    let wait_until = Instant::now() + Duration::from_secs(2);

    while Instant::now() < wait_until {
        if live.state().buttons.contains(&GamepadButton::East) {
            break;
        }

        thread::sleep(Duration::from_millis(10));
    }

    let state = live.state();

    assert!(state.raw_buttons.contains(&GamepadButton::South));
    assert!(state.buttons.contains(&GamepadButton::East));
    assert!((state.left_stick.calibrated.x - 1.0).abs() < 0.01);

    drop(live);
    drop(virtual_pad);
}
