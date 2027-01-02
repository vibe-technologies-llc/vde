use std::{
    os::unix::net::UnixListener,
    time::{Duration, Instant},
};

use vde_printing::{Bound, Error, Garbled, Printer, Printing};

use crate::world::{
    Asked, Cups, FINE, Folder, Step, encoded, field, fine, http, message, recorded,
};

const SHORT: Duration = Duration::from_millis(300);

fn sending(make: impl Fn(&Asked) -> Vec<u8> + Send + Sync + 'static) -> Cups {
    Cups::raw(move |asked| vec![Step::Send(make(asked))])
}

fn told(make: impl Fn(&Asked) -> Vec<u8> + Send + Sync + 'static) -> Result<Vec<Printer>, Error> {
    sending(make).printing().printers()
}

fn hurried(cups: &Cups) -> Printing {
    let mut place = cups.folder.place();

    place.patience = SHORT;

    Printing::at(place)
}

fn body(asked: &Asked, groups: &[u8]) -> Vec<u8> {
    let mut whole = message(asked, FINE, "");

    whole.pop();
    whole.extend_from_slice(groups);
    whole
}

fn nested(depth: usize, is_closed: bool) -> Vec<u8> {
    let mut all = vec![4];

    all.extend(field(0x34, "media-col-default", b""));

    for _ in 1..depth {
        all.extend(field(0x4a, "", b"x"));
        all.extend(field(0x34, "", b""));
    }

    if is_closed {
        for _ in 0..depth {
            all.extend(field(0x37, "", b""));
        }

        all.push(3);
    }

    all
}

struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 16).unwrap()
    }
}

#[test]
fn an_answer_cut_at_any_length_is_an_error() {
    let text = "[printer]\nprinter-name name One\nmedia-col-default begin\nmedia-source keyword \
                main\nend\nmarker-levels integer 1 | 2";

    let cups = Cups::answering(move |_| (FINE, text.to_owned()));

    cups.printing().printers().unwrap();

    let whole = message(&cups.asked.lock()[0], FINE, text).len();

    for length in 0..whole {
        let outcome = told(move |asked| fine(&message(asked, FINE, text)[..length]));

        assert!(
            matches!(outcome, Err(Error::CutOff)),
            "{length}: {outcome:?}"
        );
    }

    for length in (0..90).chain([whole - 1]) {
        let outcome = told(move |asked| {
            let all = fine(&message(asked, FINE, text));
            let head = all.len() - whole;

            all[..length.min(head + whole - 1)].to_vec()
        });

        assert!(
            matches!(outcome, Err(Error::CutOff)),
            "{length}: {outcome:?}"
        );
    }
}

#[test]
fn what_cups_sent_scribbled_over_never_brings_the_reader_down() {
    let cups = Cups::raw({
        let numbers = parking_lot::Mutex::new(Numbers(0x9e37_79b9_7f4a_7c15));

        move |asked| {
            let mut numbers = numbers.lock();
            let mut all = recorded(asked, "printers-all");

            for _ in 0..1 + numbers.next() % 8 {
                let at = 300 + numbers.next() % (all.len() - 300);

                all[at] = u8::try_from(numbers.next() % 256).unwrap();
            }

            vec![Step::Send(all)]
        }
    });
    let printing = cups.printing();

    for _ in 0..3000 {
        let _ = printing.printers();
    }

    assert_eq!(cups.asked.lock().len(), 3000);
}

#[test]
fn lengths_that_lie_are_found_out() {
    let outcome = told(|asked| {
        let mut groups = vec![4, 0x42];

        groups.extend_from_slice(&[0xff, 0xff]);
        groups.extend_from_slice(b"printer-name");
        fine(&body(asked, &groups))
    });

    assert!(matches!(outcome, Err(Error::CutOff)), "{outcome:?}");

    for length in ["99999999999999999999999", "-1", "0x10", "1, 2", ""] {
        let outcome = told(move |_| {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\nx").into_bytes()
        });

        assert!(
            matches!(outcome, Err(Error::NotUnderstood(Garbled::Length))),
            "{length}: {outcome:?}"
        );
    }

    let outcome = told(|_| b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\nx".to_vec());

    assert!(matches!(outcome, Err(Error::TooMuch(Bound::Body))));

    let outcome =
        told(|_| b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nx".to_vec());

    assert!(matches!(
        outcome,
        Err(Error::NotUnderstood(Garbled::Length))
    ));
}

#[test]
fn collections_nested_thousands_deep_are_refused() {
    for depth in [17, 5_000, 400_000] {
        for is_closed in [true, false] {
            let outcome = told(move |asked| fine(&body(asked, &nested(depth, is_closed))));

            assert!(
                matches!(outcome, Err(Error::TooMuch(Bound::Depth))),
                "{depth}: {outcome:?}"
            );
        }
    }

    assert!(told(|asked| fine(&body(asked, &nested(16, true)))).is_ok());
}

#[test]
fn more_values_than_any_printer_has_are_refused() {
    let outcome = told(|asked| {
        let mut groups = vec![4];

        groups.extend(field(0x21, "marker-levels", &[0, 0, 0, 1]));
        groups.extend(field(0x21, "", &[0, 0, 0, 1]).repeat(300_000));
        groups.push(3);
        fine(&body(asked, &groups))
    });

    assert!(matches!(outcome, Err(Error::TooMuch(Bound::Values))));

    let outcome = told(|asked| fine(&body(asked, &[4; 300_000])));

    assert!(matches!(outcome, Err(Error::TooMuch(Bound::Values))));
}

#[test]
fn a_stream_without_an_end_is_left() {
    for (begin, more, bound) in [
        ("HTTP/1.1 200 OK\r\n\r\n", vec![4; 65_536], Bound::Body),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            [&b"10000\r\n"[..], &[4; 65_536], b"\r\n"].concat(),
            Bound::Body,
        ),
        (
            "HTTP/1.1 200 OK\r\n",
            b"X: y\r\n".repeat(50),
            Bound::HeadLines,
        ),
        ("HTTP/1.1 200 OK\r\nX: ", vec![b'y'; 4096], Bound::HeadLine),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;",
            vec![b'y'; 4096],
            Bound::ChunkLine,
        ),
    ] {
        let cups = Cups::raw(move |_| {
            vec![
                Step::Send(begin.as_bytes().to_vec()),
                Step::SendForEver(more.clone()),
            ]
        });
        let outcome = cups.printing().printers();

        assert!(
            matches!(&outcome, Err(Error::TooMuch(one)) if *one == bound),
            "{bound:?}: {outcome:?}"
        );
    }
}

#[test]
fn a_service_that_says_nothing_or_too_slowly_is_given_up_in_time() {
    let drop_by_drop: Vec<Step> = (0..100)
        .flat_map(|_| {
            [
                Step::Send(b"H".to_vec()),
                Step::Wait(Duration::from_millis(50)),
            ]
        })
        .collect();

    for steps in [vec![Step::Hang], drop_by_drop] {
        let cups = Cups::raw(move |_| steps.clone());
        let begun = Instant::now();
        let outcome = hurried(&cups).printers();

        assert!(matches!(outcome, Err(Error::TooSlow)), "{outcome:?}");
        assert!(begun.elapsed() < SHORT * 5);
    }
}

#[test]
fn a_door_nobody_opens_is_given_up_in_time() {
    let folder = Folder::new();
    let _listener = UnixListener::bind(folder.path().join("s")).unwrap();
    let mut place = folder.place();

    place.patience = SHORT;

    let printing = Printing::at(place);
    let waiting: Vec<_> = (0..400)
        .map_while(|_| {
            use rustix::net::{
                AddressFamily, SocketAddrUnix, SocketFlags, SocketType, connect, socket_with,
            };

            let one = socket_with(
                AddressFamily::UNIX,
                SocketType::STREAM,
                SocketFlags::NONBLOCK,
                None,
            )
            .unwrap();

            connect(&one, &SocketAddrUnix::new(folder.path().join("s")).unwrap())
                .ok()
                .map(|()| one)
        })
        .collect();
    let begun = Instant::now();

    assert!(matches!(printing.printers(), Err(Error::TooSlow)));
    assert!(begun.elapsed() < SHORT * 5);

    drop(waiting);
}

#[test]
fn what_is_no_answer_of_cups_is_told_apart() {
    for (answer, expected) in [
        (&b"SSH-2.0-OpenSSH\r\n"[..], "NotUnderstood(StatusLine)"),
        (b"HTTP/1.1 2x0 OK\r\n\r\n", "NotUnderstood(StatusLine)"),
        (
            b"HTTP/1.1 200 OK\r\nno colon\r\n\r\n",
            "NotUnderstood(Header)",
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
            "NotUnderstood(Chunk)",
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nabc\r\n",
            "NotUnderstood(Chunk)",
        ),
        (
            b"HTTP/1.1 500 Oops\r\n\r\n",
            "NoAnswerOfIpp { status: 500 }",
        ),
        (
            b"HTTP/1.1 426 Upgrade\r\n\r\n",
            "NoAnswerOfIpp { status: 426 }",
        ),
        (b"", "CutOff"),
    ] {
        let error = told(move |_| answer.to_vec()).unwrap_err();

        assert_eq!(format!("{error:?}"), expected);
    }

    let error = told(|_| fine(b"<HTML><BODY>Hello</BODY></HTML>")).unwrap_err();

    assert!(matches!(error, Error::NotUnderstood(Garbled::Version)));

    let error = told(|asked| {
        let mut whole = message(asked, FINE, "");

        whole[7] ^= 1;
        fine(&whole)
    })
    .unwrap_err();

    assert!(matches!(
        error,
        Error::NotUnderstood(Garbled::AnotherAnswer)
    ));
}

#[test]
fn groups_and_collections_out_of_place_are_refused() {
    for groups in [
        [&[4][..], &field(0x37, "", b""), &[3]].concat(),
        [&[4][..], &field(0x4a, "", b"x"), &[3]].concat(),
        [&[4][..], &field(0x21, "", &[0, 0, 0, 1]), &[3]].concat(),
        [
            &[4][..],
            &field(0x34, "a", b""),
            &field(0x21, "", &[0; 4]),
            &[3],
        ]
        .concat(),
        [&[4][..], &field(0x34, "a", b""), &[3]].concat(),
    ] {
        let outcome = told(move |asked| fine(&body(asked, &groups)));

        assert!(
            matches!(outcome, Err(Error::NotUnderstood(Garbled::Structure))),
            "{outcome:?}"
        );
    }
}

#[test]
fn a_value_of_the_wrong_kind_costs_only_itself() {
    let all = told(|asked| {
        let mut groups = encoded("[printer]\nprinter-name name One\nprinter-info integer 3");

        groups.extend(field(0x23, "printer-state", b"abc"));
        groups.extend(field(0x22, "printer-is-accepting-jobs", b""));
        groups.extend(field(0x35, "printer-location", &[0, 9, b'e']));
        groups.extend(field(0x41, "printer-make-and-model", b"\xff\xfe ok"));
        groups.extend(field(0x7f, "media-supported", b"\0\0\0\x44odd"));
        groups.push(3);
        fine(&body(asked, &groups))
    })
    .unwrap();

    assert_eq!(all[0].called, "One");
    assert_eq!(all[0].place, None);
    assert!(all[0].takes_jobs);
    assert_eq!(all[0].model.as_deref(), Some("\u{fffd}\u{fffd} ok"));
}

#[test]
fn an_answer_in_pieces_and_after_a_word_of_patience_is_one_answer() {
    let cups = Cups::raw(|asked| {
        let whole = message(asked, FINE, "[printer]\nprinter-name name One");
        let mut steps = vec![Step::Send(
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"
                .to_vec(),
        )];

        for piece in whole.chunks(7) {
            steps.push(Step::Send(
                format!("{:X};x=y\r\n", piece.len()).into_bytes(),
            ));
            steps.push(Step::Send([piece, b"\r\n"].concat()));
        }

        steps.push(Step::Send(b"0\r\nTrailer: 1\r\n\r\n".to_vec()));
        steps.push(Step::Hang);
        steps
    });

    assert_eq!(cups.printing().printers().unwrap()[0].name, "One");
}

#[test]
fn a_long_word_is_cut_short() {
    let all = told(|asked| {
        let mut groups = encoded("[printer]\nprinter-name name One");

        groups.extend(field(0x41, "printer-info", "ż".repeat(16_000).as_bytes()));
        groups.push(3);
        fine(&body(asked, &groups))
    })
    .unwrap();

    assert_eq!(all[0].called.len(), 1024);
}

#[test]
fn a_page_of_hypertext_beside_a_refusal_is_not_waited_for() {
    let cups = Cups::raw(|_| {
        vec![
            Step::Send(
                [
                    &b"HTTP/1.1 403 Forbidden\r\nContent-Length: 90000\r\n\r\n"[..],
                    b"<HTML>",
                ]
                .concat(),
            ),
            Step::Hang,
        ]
    });
    let begun = Instant::now();

    assert!(matches!(
        cups.printing().printers(),
        Err(Error::SignInNeeded)
    ));
    assert!(begun.elapsed() < Duration::from_secs(2));

    let unauthorised = sending(|_| http(401, "", b"")).printing().printers();

    assert!(matches!(unauthorised, Err(Error::SignInNeeded)));
}
