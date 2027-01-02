use std::thread;

use vde_toolkit::wayland::{Unanswering, WhatHangs};
use vde_work::{Asked, Silent};

pub fn is_told_what_hangs(told: impl Fn(Unanswering) + Send + 'static) {
    match WhatHangs::watched() {
        Ok(hangs) => hangs.tell(told),
        Err(error) => eprintln!("vde-panel: nobody is asked about apps that hang: {error}"),
    }
}

pub fn ask_about(unanswering: Unanswering, name: String) {
    let silent = Silent {
        window: unanswering.window.clone(),
        app_id: unanswering.app_id.clone(),
        name,
        is_paused: unanswering.is_paused,
    };

    thread::spawn(move || match silent.put(&Asked::default()) {
        Ok(Some(_)) => unanswering.end(),
        Ok(None) => {}

        Err(error) => {
            eprintln!("vde-panel: nobody could be asked about what does not answer: {error}");
        }
    });
}
