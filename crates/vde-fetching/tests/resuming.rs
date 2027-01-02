use std::{
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use vde_fetching::{Address, Reason, Source, State};

use crate::world::{Reply, Site, World, assert_same, noise};

const MIB: usize = 1024 * 1024;

fn copied(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");

    for entry in std::fs::read_dir(from).expect("a folder").flatten() {
        let target = to.join(entry.file_name());

        if entry.path().is_dir() {
            copied(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("a copy");
        }
    }
}

fn slow_site(body: &Arc<Vec<u8>>, tag: impl Fn() -> String + Send + Sync + 'static) -> Site {
    let body = body.clone();

    Site::start(move |request| Reply {
        by_second: Some(3 * MIB as u64),
        ..Reply::of(request, &body, &tag())
    })
}

fn as_after_a_power_cut(world: &mut World, during: impl FnOnce(&World)) -> PathBuf {
    during(world);

    let kept = world.folder.with_extension("kept");
    let _ = std::fs::remove_dir_all(&kept);

    copied(&world.folder.join("state"), &kept.join("state"));
    copied(&world.got(), &kept.join("got"));
    world.stop();

    for name in ["state", "got"] {
        std::fs::remove_dir_all(world.folder.join(name)).expect("removed");
        copied(&kept.join(name), &world.folder.join(name));
    }

    std::fs::remove_dir_all(&kept).expect("removed");
    world.got().join("x.iso.part")
}

#[test]
fn after_a_power_cut_only_what_is_surely_on_the_disk_is_kept() {
    let body = noise(32 * MIB, 20);
    let site = Site::start({
        let body = body.clone();

        move |request| Reply {
            by_second: Some(MIB as u64),
            ..Reply::of(request, &body, "\"a\"")
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x.iso"));
    let part = as_after_a_power_cut(&mut world, |world| {
        world.until(id, |download| download.done > 4 * MIB as u64);
        std::thread::sleep(Duration::from_millis(4500));
    });
    let journal = world.got().join(".x.iso.part-journal");

    assert!(journal.exists());

    let sent = site.sent.load(Ordering::Relaxed);

    world.start_again();

    let known = world.fetcher().details(id).expect("details").finished_parts;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&part)
        .expect("the part");
    let mut at = 0;

    world.fetcher().pause(&[id]);

    for span in known
        .iter()
        .cloned()
        .chain(std::iter::once(body.len() as u64..body.len() as u64))
    {
        if span.start > at {
            file.write_all_at(&vec![0xee; (span.start - at) as usize], at)
                .expect("lost bytes");
        }

        at = span.end;
    }

    world.until(id, |download| download.state == State::Paused);
    world.fetcher().resume(&[id]);

    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(known.iter().map(|span| span.end - span.start).sum::<u64>() > 8 * MIB as u64);
    assert!(site.sent.load(Ordering::Relaxed) - sent < body.len() as u64);
    assert_eq!(world.names(), ["x.iso"]);
}

#[test]
fn a_download_that_was_stopped_goes_on_where_it_was() {
    let body = noise(24 * MIB, 21);
    let site = slow_site(&body, || "\"a\"".to_owned());
    let mut world = World::new();

    let id = world.add(site.link("/x.iso"));
    let before = world
        .until(id, |download| download.done > 8 * MIB as u64)
        .done;
    let sent = site.sent.load(Ordering::Relaxed);

    world.start_again();

    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(site.sent.load(Ordering::Relaxed) - sent < body.len() as u64 - before + 4 * MIB as u64);
}

#[test]
fn a_file_that_changed_on_the_server_is_begun_anew() {
    let (old, new) = (noise(20 * MIB, 22), noise(20 * MIB, 23));
    let changed = Arc::new(AtomicBool::new(false));
    let site = Site::start({
        let (old, new, changed) = (old.clone(), new.clone(), changed.clone());

        move |request| {
            let is_new = changed.load(Ordering::Relaxed);

            Reply {
                by_second: Some(4 * MIB as u64),
                ..Reply::of(
                    request,
                    if is_new { &new } else { &old },
                    if is_new { "\"new\"" } else { "\"old\"" },
                )
            }
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x.iso"));

    world.until(id, |download| download.done > 6 * MIB as u64);
    world.fetcher().pause(&[id]);
    world.until(id, |download| download.state == State::Paused);
    std::thread::sleep(Duration::from_millis(300));
    changed.store(true, Ordering::Relaxed);
    world.fetcher().resume(&[id]);

    let path = world.finished(id);

    assert_same(&path, &new);
}

#[test]
fn a_file_that_changes_while_it_loads_is_never_mixed() {
    let (old, new) = (noise(12 * MIB, 24), noise(12 * MIB, 25));
    let site = Site::start({
        let (old, new) = (old.clone(), new.clone());

        move |request| {
            let is_new = request.number >= 3;

            Reply {
                by_second: Some(6 * MIB as u64),
                ..Reply::of(
                    request,
                    if is_new { &new } else { &old },
                    if is_new { "\"new\"" } else { "\"old\"" },
                )
            }
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x.iso"));
    let path = world.finished(id);

    assert_same(&path, &new);
}

#[test]
fn a_file_that_changes_at_every_request_is_given_up() {
    let site = Site::start({
        let body = noise(12 * MIB, 26);

        move |request| Reply {
            by_second: Some(6 * MIB as u64),
            ..Reply::of(request, &body, &format!("\"{}\"", request.number))
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x.iso"));

    assert_eq!(world.failed(id), Reason::KeepsChanging);
    assert!(world.names().is_empty());
}

#[test]
fn without_a_tag_the_bytes_before_are_compared() {
    let (old, new) = (noise(16 * MIB, 27), noise(16 * MIB, 28));
    let changed = Arc::new(AtomicBool::new(false));
    let site = Site::start({
        let (old, new, changed) = (old.clone(), new.clone(), changed.clone());

        move |request| {
            let body = if changed.load(Ordering::Relaxed) {
                &new
            } else {
                &old
            };
            let mut reply = Reply {
                by_second: Some(4 * MIB as u64),
                ..Reply::of(request, body, "")
            };

            reply.fields.retain(|(name, _)| name != "etag");
            reply
        }
    });
    let mut world = World::new();

    for (name, expected, changes) in [("/same.iso", &old, false), ("/other.iso", &new, true)] {
        changed.store(false, Ordering::Relaxed);

        let id = world.add(site.link(name));

        world.until(id, |download| download.done > 5 * MIB as u64);
        world.fetcher().pause(&[id]);
        world.until(id, |download| download.state == State::Paused);
        std::thread::sleep(Duration::from_millis(300));
        changed.store(changes, Ordering::Relaxed);
        world.fetcher().resume(&[id]);

        let path = world.finished(id);

        assert_same(&path, expected);
    }
}

#[test]
fn a_file_without_ranges_begins_again_when_the_line_breaks() {
    let body = noise(4 * MIB, 29);
    let asked = Arc::new(AtomicU32::new(0));
    let site = Site::start({
        let (body, asked) = (body.clone(), asked.clone());

        move |_| Reply {
            cut_after: (asked.fetch_add(1, Ordering::Relaxed) == 0).then_some(MIB),
            ..Reply::whole(body.clone())
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/x.iso"));
    let path = world.finished(id);

    assert_same(&path, &body);

    assert_eq!(world.names(), ["x.iso"]);
}

#[test]
fn a_download_cut_off_after_a_wrong_piece_loads_that_piece_again() {
    use sha2::{Digest, Sha256};

    let sha256 = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    let piece = 512 * 1024;
    let body = noise(4 * piece, 35);
    let mut broken = body.to_vec();

    broken[piece + 11] ^= 0xff;

    let broken = Arc::new(broken);
    let fixed = Arc::new(AtomicBool::new(false));
    let retry_started = Arc::new(AtomicBool::new(false));
    let site = Site::start({
        let (body, broken, fixed, retry_started) = (
            body.clone(),
            broken.clone(),
            fixed.clone(),
            retry_started.clone(),
        );

        move |request| {
            let is_retry = request.range() == Some((piece, Some(2 * piece)));

            if is_retry && !fixed.load(Ordering::Relaxed) {
                retry_started.store(true, Ordering::Relaxed);

                return Reply {
                    waits: Duration::from_secs(3),
                    cut_after: Some(0),
                    ..Reply::of(request, &broken, "\"a\"")
                };
            }

            let give = if fixed.load(Ordering::Relaxed) {
                &body
            } else {
                &broken
            };

            Reply::of(request, give, "\"a\"")
        }
    });

    let mut metalink = format!(
        r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="cut.iso"><size>{}</size><hash type="sha-256">{}</hash><pieces length="{piece}" type="sha-256">"#,
        body.len(),
        sha256(&body),
    );

    for chunk in body.chunks(piece) {
        metalink.push_str(&format!("<hash>{}</hash>", sha256(chunk)));
    }

    metalink.push_str(&format!(
        r#"</pieces><url>http://{}/x</url></file></metalink>"#,
        site.address
    ));

    let source = Source::metalink(metalink.as_bytes())
        .expect("a metalink")
        .remove(0);
    let mut world = World::new();

    let id = world.add(source);

    as_after_a_power_cut(&mut world, |world| {
        let until = std::time::Instant::now() + Duration::from_secs(15);

        while !retry_started.load(Ordering::Relaxed)
            || !world.folder.join("state/downloads").exists()
        {
            assert!(
                std::time::Instant::now() < until,
                "the wrong piece was never asked for again"
            );

            std::thread::sleep(Duration::from_millis(10));
        }
    });

    let before_restart = site.requests().len();

    fixed.store(true, Ordering::Relaxed);
    world.start_again();

    let path = world.finished(id);

    assert_same(&path, &body);

    let after_restart: Vec<_> = site.requests().into_iter().skip(before_restart).collect();

    assert!(!after_restart.is_empty());
    assert!(
        after_restart
            .iter()
            .all(|request| request.range() == Some((piece, Some(2 * piece)))),
        "after restart: {after_restart:?}"
    );
}

#[test]
fn a_download_goes_on_at_another_address_once_the_old_one_is_no_longer_given_out() {
    let body = noise(16 * MIB, 77);
    let is_over = Arc::new(AtomicBool::new(false));
    let site = Site::start({
        let (body, is_over) = (body.clone(), is_over.clone());

        move |request| {
            if request.path.starts_with("/old") && is_over.load(Ordering::Relaxed) {
                return Reply::status(403);
            }

            Reply {
                by_second: Some(6 * MIB as u64),
                ..Reply::of(request, &body, "\"a\"")
            }
        }
    });
    let mut world = World::new();

    let id = world.add(site.link("/old.iso?token=1"));

    world.until(id, |download| download.done > 4 * MIB as u64);
    world.fetcher().pause(&[id]);
    world.until(id, |download| download.state == State::Paused);
    is_over.store(true, Ordering::Relaxed);
    world.fetcher().resume(&[id]);

    assert!(matches!(world.failed(id), Reason::NotAllowed { .. }));

    let before = site.sent.load(Ordering::Relaxed);
    let new = Address::read(&format!("http://{}/new.iso?token=2", site.address)).expect("one");

    world.fetcher().lead_to(id, new);
    world.fetcher().resume(&[id]);

    let path = world.finished(id);

    assert_same(&path, &body);

    assert!(path.ends_with("old.iso"));
    assert!(site.sent.load(Ordering::Relaxed) - before < 14 * MIB as u64);
}
