use std::{thread, time::Duration};

use vde_config::Page;
use vde_core::Key;
use vde_phones_client::{CodeEnd, DeviceKey, Power, Powers, Request, State};

use super::{
    Asked,
    stage::{Stage, Window, World, laptop_device, pc_device, phone_device, sample_code},
};
use crate::Message;

#[test]
fn the_search_finds_the_page_by_what_people_type() {
    let stage = Stage::with(World::running(State::default()));
    let mut window = Window::open(stage.door());

    window.until("loaded", |page| page.has_read());

    for sought in [
        "phone", "android", "iphone", "pair", "windows", "pc", "laptop",
    ] {
        window.shown.says(Message::Seek(sought.to_owned()));

        assert!(window.shown.app().0.finds(Page::Phones), "{sought}");
    }
}

#[test]
fn a_service_that_cannot_be_watched_is_not_asked_again_and_again() {
    const A_WHILE: Duration = Duration::from_millis(100);

    let stage = Stage::with(World::running(State::default()));
    let mut window = Window::open(stage.door());

    window.until("loaded", |page| page.has_read());

    thread::sleep(A_WHILE);
    window.shown.hears_what_is_posted();
    thread::sleep(A_WHILE);

    let asked = stage.world.lock().reads;

    window.shown.hears_what_is_posted();
    thread::sleep(A_WHILE);

    assert_eq!(stage.world.lock().reads, asked);
}

#[test]
fn empty_state_shows_add_device_and_code_copies_as_secret_and_clears_when_ended() {
    let stage = Stage::with(World::running(State::default()));
    let mut window = Window::open(stage.door());

    window.until("loaded", |page| page.has_read());

    let read = window.reads();

    assert!(read.contains("No devices paired"), "{read}");
    assert!(read.contains("Add device"), "{read}");
    assert!(read.contains("23833"), "{read}");

    window.is_walked_through();

    window.presses("Add device");
    window.rests();

    assert!(
        stage
            .requests()
            .iter()
            .any(|request| matches!(request, Request::ShowCode))
    );

    let read = window.reads();

    assert!(read.contains("Copy code"), "{read}");
    assert!(read.contains("Cancel"), "{read}");
    assert!(read.contains("5 minutes"), "{read}");

    window.is_walked_through();

    window.presses("Copy code");

    assert!(window.page().has_copied_code());

    window.presses("Cancel");
    window.rests();

    assert!(!window.page().has_copied_code());
    assert!(
        stage
            .requests()
            .iter()
            .any(|request| matches!(request, Request::EndCode))
    );

    let read = window.reads();

    assert!(read.contains("Pairing was cancelled"), "{read}");
}

#[test]
fn ended_code_reasons_and_damaged_store_are_told_plainly() {
    for (reason, expected) in [
        (CodeEnd::Used, "Device paired"),
        (CodeEnd::TooOld, "expired"),
        (CodeEnd::WrongTry, "wrong attempt"),
        (CodeEnd::TakenBack, "cancelled"),
    ] {
        let stage = Stage::with(World::running(State {
            last_code_ended: Some(reason),
            store_damaged: true,
            ..State::default()
        }));
        let mut window = Window::open(stage.door());

        window.until("loaded", |page| page.has_read());

        let read = window.reads();

        assert!(read.contains(expected), "{reason:?}: {read}");
        assert!(read.contains("damaged"), "{read}");
    }
}

#[test]
fn list_handles_phone_pc_laptop_long_and_rtl_names_and_hides_missing_ring_and_battery() {
    let long_name = "A".repeat(200);
    let rtl_name = "هاتف شخصي للعمل والمنزل";
    let phone = phone_device(1, &long_name, true);
    let pc = pc_device(2, "Studio PC", false);
    let laptop = laptop_device(3, rtl_name, true);

    let stage = Stage::with(World::running(State {
        devices: vec![phone.clone(), pc.clone(), laptop.clone()],
        ..State::default()
    }));
    let mut window = Window::open(stage.door());

    window.until("loaded", |page| page.has_read());

    let read = window.reads();

    assert!(read.contains("Studio PC"), "{read}");
    assert!(read.contains("Away"), "{read}");
    assert!(read.contains("78 %"), "{read}");
    assert!(read.contains(rtl_name), "{read}");

    window.is_walked_through();

    window.says(Asked::Open(pc.key));

    let pc_read = window.reads();

    assert!(pc_read.contains("Send file"), "{pc_read}");
    assert!(!pc_read.contains("Ring"), "{pc_read}");
    assert!(!pc_read.contains("Show battery"), "{pc_read}");
    assert!(!pc_read.contains("Show notifications"), "{pc_read}");
    assert!(
        !pc_read.contains("Reply and dismiss notifications"),
        "{pc_read}"
    );
    assert!(!pc_read.contains("Control this computer"), "{pc_read}");

    window.is_walked_through();

    window.types(Key::Escape);
    window.says(Asked::Open(laptop.key));

    let laptop_read = window.reads();

    assert!(
        !laptop_read.contains("Control this computer"),
        "{laptop_read}"
    );

    window.types(Key::Escape);
    window.says(Asked::Open(phone.key));

    let phone_read = window.reads();

    assert!(phone_read.contains("Ring"), "{phone_read}");
    assert!(phone_read.contains("Show battery"), "{phone_read}");
    assert!(phone_read.contains("Receive files"), "{phone_read}");
    assert!(phone_read.contains("Receive links"), "{phone_read}");
    assert!(phone_read.contains("Copy to this computer"), "{phone_read}");
    assert!(phone_read.contains("Send your clipboard"), "{phone_read}");
    assert!(phone_read.contains("Show notifications"), "{phone_read}");
    assert!(
        phone_read.contains("Reply and dismiss notifications"),
        "{phone_read}"
    );
    assert!(phone_read.contains("Control this computer"), "{phone_read}");
    assert!(!phone_read.contains("Media"), "{phone_read}");

    window.is_walked_through();
}

#[test]
fn every_press_on_a_device_page_sends_its_request_and_remove_asks_first() {
    let phone = phone_device(4, "Pixel", true);
    let stage = Stage::with(World::running(State {
        devices: vec![phone.clone()],
        ..State::default()
    }));
    let mut window = Window::open(stage.door());

    window.until("loaded", |page| page.has_read());
    window.says(Asked::Open(phone.key));

    window.presses("Ring");
    window.rests();

    assert!(
        stage
            .requests()
            .contains(&Request::Ring { device: phone.key })
    );

    window.presses("Send file");
    window.until("files sent", |_| {
        stage.requests().iter().any(
            |request| matches!(request, Request::SendFiles { device, .. } if *device == phone.key),
        )
    });
    window.rests();

    window.presses("Copy to this computer");
    window.rests();

    assert!(stage.requests().contains(&Request::SetPowers {
        device: phone.key,
        may: Powers::DEFAULT_MAY.with(Power::SetClipboard, true),
        sends_clipboard: false,
    }));

    window.presses("Send your clipboard");
    window.rests();

    assert!(stage.requests().contains(&Request::SetPowers {
        device: phone.key,
        may: Powers::DEFAULT_MAY.with(Power::SetClipboard, true),
        sends_clipboard: true,
    }));

    window.presses("Show notifications");
    window.rests();

    assert!(
        stage.requests().contains(&Request::SetPowers {
            device: phone.key,
            may: Powers::DEFAULT_MAY
                .with(Power::SetClipboard, true)
                .with(Power::ShowNotices, false),
            sends_clipboard: true,
        })
    );

    window.presses("Reply and dismiss notifications");
    window.rests();

    assert!(
        stage.requests().contains(&Request::SetPowers {
            device: phone.key,
            may: Powers::DEFAULT_MAY
                .with(Power::SetClipboard, true)
                .with(Power::ShowNotices, false)
                .with(Power::ActOnNotices, false),
            sends_clipboard: true,
        })
    );

    window.presses("Pause media during calls");
    window.rests();

    assert!(
        stage.requests().contains(&Request::SetPowers {
            device: phone.key,
            may: Powers::DEFAULT_MAY
                .with(Power::SetClipboard, true)
                .with(Power::ShowNotices, false)
                .with(Power::ActOnNotices, false)
                .with(Power::PauseForCalls, false),
            sends_clipboard: true,
        })
    );

    window.presses("Control this computer");
    window.rests();

    assert!(
        stage.requests().contains(&Request::SetPowers {
            device: phone.key,
            may: Powers::DEFAULT_MAY
                .with(Power::SetClipboard, true)
                .with(Power::ShowNotices, false)
                .with(Power::ActOnNotices, false)
                .with(Power::PauseForCalls, false)
                .with(Power::Steer, true),
            sends_clipboard: true,
        })
    );

    window.says(Asked::TypeName("Daily Phone".to_owned()));
    window.presses("Save");
    window.rests();

    assert!(stage.requests().contains(&Request::Rename {
        device: phone.key,
        name: "Daily Phone".to_owned(),
    }));

    window.presses("Remove");

    assert!(
        !stage
            .requests()
            .contains(&Request::Forget { device: phone.key })
    );

    window.says(Asked::Do(Box::new(super::Deed::Forget(phone.key))));
    window.rests();

    assert!(
        stage
            .requests()
            .contains(&Request::Forget { device: phone.key })
    );
    assert_eq!(window.page().depth(), "");
}

#[test]
fn not_running_state_and_active_code_with_existing_devices_are_reached_by_keys() {
    let down = Stage::with(World::not_running());
    let mut window = Window::open(down.door());

    window.until("loaded", |page| page.has_read());

    assert!(window.reads().contains("not running"));

    window.is_walked_through();

    let stage = Stage::with(World::running(State {
        devices: vec![
            phone_device(1, "Work Phone", true),
            pc_device(2, "Windows PC", true),
        ],
        code: Some(sample_code()),
        ..State::default()
    }));
    let mut window = Window::open(stage.door());

    window.until("loaded", |page| page.has_read());

    let read = window.reads();

    assert!(read.contains("Work Phone"), "{read}");
    assert!(read.contains("Windows PC"), "{read}");
    assert!(read.contains("Copy code"), "{read}");

    window.is_walked_through();

    let _ = DeviceKey([0; 32]);
}
