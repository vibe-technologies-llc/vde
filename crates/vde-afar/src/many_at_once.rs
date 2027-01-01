use std::{
    fs,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_shares::Computer;

use crate::{
    mount::{is_fuse_here, mounted},
    stand_in::{Folder, Server, tree_of},
};

const FILES: usize = 40;

fn takes_to_copy(from: &Path, into: &Path, hands: usize) -> Duration {
    let begun = Instant::now();

    fs::create_dir(into).unwrap();
    thread::scope(|scope| {
        for hand in 0..hands {
            scope.spawn(move || {
                for number in (hand..FILES).step_by(hands) {
                    let name = number.to_string();

                    fs::copy(from.join(&name), into.join(&name)).unwrap();
                }
            });
        }
    });
    begun.elapsed()
}

#[test]
fn many_small_files_go_far_away_and_come_back_sooner_several_at_once() {
    const EACH_WAY: Duration = Duration::from_millis(3);
    const SEVERAL: usize = 8;

    if !is_fuse_here() {
        eprintln!("nothing can be mounted here");
        return;
    }

    let (there, here, at) = (
        Folder::new("many-there"),
        Folder::new("many-here"),
        Folder::new("many-at"),
    );
    let many = here.path().join("many");

    fs::create_dir(&many).unwrap();

    for number in 0..FILES {
        fs::write(
            many.join(number.to_string()),
            vec![number as u8; 100 * number],
        )
        .unwrap();
    }

    let (_server, sftp) = Server::far_away(EACH_WAY);
    let tree = Arc::new(tree_of(sftp, there.path()));
    let _session = mounted(&tree, &Computer::read("sftp://box").unwrap(), at.path())
        .and_then(|session| session.spawn())
        .unwrap();

    for (from, into) in [(many.as_path(), at.path()), (at.path(), here.path())] {
        let from = |which: &str| {
            if from == many {
                from.to_path_buf()
            } else {
                from.join(which)
            }
        };
        let one = takes_to_copy(&from("one"), &into.join("one"), 1);
        let several = takes_to_copy(&from("several"), &into.join("several"), SEVERAL);

        assert!(several * 3 < one * 2, "{several:?} against {one:?}");
    }

    for which in ["one", "several"] {
        for number in 0..FILES {
            let held = fs::read(here.path().join(which).join(number.to_string())).unwrap();

            assert_eq!(held, vec![number as u8; 100 * number]);
        }
    }
}
