use std::{sync::Arc, time::Duration};

use vde_fetching::{Address, AskError, Proxies, Request, Requests, Stop, Trust};

use crate::world::{Reply, Site};

fn address_of(site: &Site, path: &str) -> Address {
    Address::read(&format!("http://{}{path}", site.address)).expect("an address")
}

#[test]
fn a_small_answer_is_fetched_with_its_status_and_agent() {
    let body = Arc::new(b"hello sky".to_vec());
    let site = Site::start(move |_| Reply::whole(body.clone()).with("retry-after", "45"));
    let requests = Requests::new(Proxies::None, Trust::System);
    let stop = Stop::new();

    let answer = requests
        .get(
            &Request {
                address: address_of(&site, "/forecast"),
                agent: Some("vde-sky/0.1.0".to_owned()),
                max_bytes: 1024,
                timeout: Duration::from_secs(5),
            },
            &stop,
        )
        .expect("an answer");

    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, b"hello sky");
    assert_eq!(answer.retry_after, Some(Duration::from_secs(45)));

    let asked = site.requests();

    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].fields.get("user-agent").map(String::as_str),
        Some("vde-sky/0.1.0")
    );
}

#[test]
fn an_answer_larger_than_the_limit_is_refused() {
    let body = Arc::new(vec![b'x'; 2048]);
    let site = Site::start(move |_| Reply::whole(body.clone()));
    let requests = Requests::new(Proxies::None, Trust::System);
    let stop = Stop::new();

    let error = requests
        .get(
            &Request {
                address: address_of(&site, "/big"),
                agent: None,
                max_bytes: 512,
                timeout: Duration::from_secs(5),
            },
            &stop,
        )
        .expect_err("too large");

    assert_eq!(error, AskError::TooLarge { limit: 512 });
}

#[test]
fn a_slow_answer_ends_when_its_time_is_up() {
    let body = Arc::new(b"late".to_vec());
    let site = Site::start(move |_| Reply {
        waits: Duration::from_secs(2),
        ..Reply::whole(body.clone())
    });
    let requests = Requests::new(Proxies::None, Trust::System);
    let stop = Stop::new();

    let error = requests
        .get(
            &Request {
                address: address_of(&site, "/slow"),
                agent: None,
                max_bytes: 1024,
                timeout: Duration::from_millis(120),
            },
            &stop,
        )
        .expect_err("timed out");

    assert_eq!(
        error,
        AskError::TimedOut {
            after: Duration::from_millis(120)
        }
    );
}

#[test]
fn a_request_that_is_stopped_ends_at_once() {
    let body = Arc::new(b"never".to_vec());
    let site = Site::start(move |_| Reply {
        waits: Duration::from_secs(2),
        ..Reply::whole(body.clone())
    });
    let requests = Requests::new(Proxies::None, Trust::System);
    let stop = Stop::new();
    let stopper = stop.clone();

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        stopper.stop();
    });

    let error = requests
        .get(
            &Request {
                address: address_of(&site, "/stopped"),
                agent: None,
                max_bytes: 1024,
                timeout: Duration::from_secs(5),
            },
            &stop,
        )
        .expect_err("stopped");

    assert_eq!(error, AskError::Stopped);
}
