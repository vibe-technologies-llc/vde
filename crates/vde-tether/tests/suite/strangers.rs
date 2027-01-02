use std::{
    io::{Read as _, Write as _},
    net::{Ipv4Addr, TcpStream},
    time::{Duration, Instant},
};

use crate::{
    between::Between,
    sides::{computer_behind, pair, phone},
};

fn strangers(port: u16, count: usize) -> Vec<TcpStream> {
    (0..count)
        .map(|_| {
            let stranger = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();

            stranger
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            stranger
        })
        .collect()
}

fn is_hung_up_on(stranger: &mut TcpStream) -> bool {
    matches!(stranger.read(&mut [0; 64]), Ok(0) | Err(_))
}

#[test]
fn who_says_nothing_is_hung_up_on_and_keeps_nobody_out() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let phone = phone("Pocket");
    let mut silent = strangers(computer.engine.port(), 40);

    pair(&phone, &computer);

    let begun = Instant::now();

    for stranger in &mut silent {
        assert!(is_hung_up_on(stranger));
    }

    assert!(begun.elapsed() < Duration::from_secs(6));
}

#[test]
fn who_says_nonsense_is_hung_up_on_without_a_word() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let knock = |kind: u8, length: u16, message: &[u8]| {
        [&b"VDE"[..], &[1, kind], &length.to_be_bytes(), message].concat()
    };

    for said in [
        b"GET / HTTP/1.1\r\n\r\n".to_vec(),
        vec![0xff; 4096],
        knock(1, 48, &[7; 48]),
        knock(2, 48, &[7; 48]),
        knock(2, 32, &[0; 32]),
        knock(9, 48, &[7; 48]),
        knock(1, 65535, &[7; 2000]),
        knock(1, 0, &[]),
    ] {
        let mut stranger = strangers(computer.engine.port(), 1).remove(0);
        let begun = Instant::now();

        let _ = stranger.write_all(&said);

        assert!(is_hung_up_on(&mut stranger), "{:?}", &said[..6]);
        assert!(begun.elapsed() < Duration::from_secs(1));
    }
}
