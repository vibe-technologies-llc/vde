use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use parking_lot::Mutex;
use vde_toolkit::{Post, wayland::Awake};

use crate::Message;

pub const BY_THE_PERSON: &str = "vde:by-the-person";
static IS_WANTED: AtomicBool = AtomicBool::new(false);
static HELD: Mutex<Option<Awake>> = Mutex::new(None);

pub fn is_on() -> bool {
    IS_WANTED.load(Ordering::Relaxed)
}

pub fn turn(is_on: bool, post: Post<Message>) {
    IS_WANTED.store(is_on, Ordering::Relaxed);

    thread::spawn(move || {
        let mut held = HELD.lock();

        match (self::is_on(), held.is_some()) {
            (false, _) => *held = None,
            (true, true) => {}

            (true, false) => match Awake::kept(BY_THE_PERSON) {
                Ok(awake) => *held = Some(awake),

                Err(error) => {
                    IS_WANTED.store(false, Ordering::Relaxed);
                    post.send(Message::Failed(error.to_string()));
                }
            },
        }
    });
}
