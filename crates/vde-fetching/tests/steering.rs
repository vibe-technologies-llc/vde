use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use vde_fetching::{DownloadLimits, Event, Hour, Leftover, Limits, Start, State, Waiting, Week};

use crate::world::{Reply, Site, World, assert_same, noise};

const MIB: usize = 1024 * 1024;

fn site(rate: u64) -> Site {
    let body = noise(4 * MIB, 40);

    Site::start(move |request| Reply {
        by_second: Some(rate),
        ..Reply::of(request, &body, "\"a\"")
    })
}

#[test]
fn only_so_many_load_at_once_and_in_the_order_of_the_list() {
    let site = site(MIB as u64);
    let mut world = World::with(
        Limits {
            downloads_at_once: 1,
            ..Limits::default()
        },
        |_| {},
    );

    let ids: Vec<_> = ["/a", "/b", "/c"]
        .iter()
        .map(|name| world.add(site.link(name)))
        .collect();

    world.until(ids[0], |download| download.state == State::Downloading);
    world.fetcher().move_to_top(&[ids[2]]);
    world.finished(ids[0]);

    let order: Vec<_> = world
        .fetcher()
        .snapshot()
        .downloads
        .iter()
        .map(|download| download.id)
        .collect();

    assert_eq!(order, [ids[2], ids[0], ids[1]]);

    world.until(ids[2], |download| download.state == State::Downloading);

    assert_eq!(
        world.state(ids[1]),
        Some(State::Waiting(Waiting::ForItsTurn))
    );

    world.finished(ids[2]);
    world.finished(ids[1]);
}

#[test]
fn a_paused_download_stops_sending_and_goes_on_later() {
    let site = site(MIB as u64);
    let mut world = World::new();

    let id = world.add(site.link("/a"));

    world.until(id, |download| download.done > MIB as u64);
    world.fetcher().pause(&[id]);
    world.until(id, |download| download.state == State::Paused);
    std::thread::sleep(Duration::from_millis(400));

    let sent = site.sent.load(Ordering::Relaxed);

    std::thread::sleep(Duration::from_millis(400));

    assert_eq!(site.sent.load(Ordering::Relaxed), sent);

    world.fetcher().resume(&[id]);

    let path = world.finished(id);

    assert_same(&path, &noise(4 * MIB, 40));
}

#[test]
fn speeds_stay_under_their_limits_for_one_and_for_all() {
    let site = site(100 * MIB as u64);
    let limit = 2 * MIB as u64;

    for for_all in [true, false] {
        let mut world = World::with(
            Limits {
                down: for_all.then_some(limit),
                ..Limits::default()
            },
            |_| {},
        );

        let mut order = world.order(site.link("/a"));

        order.limits = DownloadLimits {
            down: (!for_all).then_some(limit),
            up: None,
        };

        let began = Instant::now();
        let id = world.fetcher().add(order).expect("an order");

        world.finished(id);

        let took = began.elapsed().as_secs_f64();

        assert!((1.6..3.0).contains(&took), "{took} s");
    }
}

#[test]
fn a_schedule_holds_everything_back_in_its_hours() {
    let site = site(100 * MIB as u64);
    let scheduled = |hour| Limits {
        schedule: Some(Week::all(hour)),
        down: Some(1000),
        ..Limits::default()
    };
    let mut world = World::with(scheduled(Hour::Paused), |_| {});

    let id = world.add(site.link("/a"));

    world.until(id, |download| {
        download.state == State::Waiting(Waiting::ForTheSchedule)
    });
    std::thread::sleep(Duration::from_millis(200));

    assert!(site.requests().is_empty());

    world.fetcher().set_limits(scheduled(Hour::Unlimited));
    world.finished(id);
}

#[test]
fn removed_downloads_leave_nothing_unfinished_behind() {
    let site = site(MIB as u64);
    let mut world = World::new();

    let (loading, kept, deleted) = (
        world.add(site.link("/loading")),
        world.add(site.link("/kept")),
        world.add(site.link("/deleted")),
    );

    world.until(loading, |download| download.done > 0);
    world.fetcher().remove(&[loading], Leftover::Keep);
    world.finished(kept);
    world.finished(deleted);
    world.fetcher().remove(&[kept], Leftover::Keep);
    world.fetcher().remove(&[deleted], Leftover::Delete);

    let until = Instant::now() + Duration::from_secs(5);

    while !world.fetcher().snapshot().downloads.is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(world.names(), ["kept"]);
    assert_eq!(world.fetcher().details(kept), None);
}

#[test]
fn the_list_is_there_again_after_a_restart() {
    let site = site(100 * MIB as u64);
    let mut world = World::new();

    let finished = world.add(site.link("/finished"));

    world.finished(finished);

    let mut order = world.order(site.link("/paused"));

    order.start = Start::Paused;

    let paused = world.fetcher().add(order).expect("an order");

    world.until(paused, |download| download.state == State::Paused);
    world.start_again();

    assert!(matches!(
        world.state(finished),
        Some(State::Finished { .. })
    ));
    assert_eq!(world.state(paused), Some(State::Paused));

    let next = world.add(site.link("/next"));

    assert!(next > paused);

    world.finished(next);
    world.fetcher().resume(&[paused]);
    world.finished(paused);

    assert_eq!(world.names(), ["finished", "next", "paused"]);
}

#[test]
fn rows_that_do_not_change_stay_the_same_in_memory() {
    let site = site(100 * MIB as u64);
    let mut world = World::new();

    let first = world.add(site.link("/first"));

    world.finished(first);

    let before = world
        .fetcher()
        .snapshot()
        .get(first)
        .cloned()
        .expect("a row");
    let second = world.add(site.link("/second"));

    world.finished(second);

    let after = world
        .fetcher()
        .snapshot()
        .get(first)
        .cloned()
        .expect("a row");

    assert!(std::sync::Arc::ptr_eq(&before, &after));
}

#[test]
fn a_failed_download_is_tried_again_when_asked() {
    let site = Site::start(|request| {
        if request.number == 0 {
            Reply::status(404)
        } else {
            Reply::of(request, &noise(10, 1), "\"a\"")
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/a"));

    world.failed(id);
    world.fetcher().retry(&[id]);
    world.finished(id);

    assert!(
        !world
            .seen
            .iter()
            .any(|event| matches!(event, Event::Failed { .. }))
    );
}
