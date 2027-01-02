use std::{
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_toolkit::{Chosen, Desk};
use vde_work::{Going, Weight};

use crate::files::{Files, Message};

#[derive(Default)]
pub struct Weighing {
    number: u64,
    chosen: Chosen,
    order: Arc<Vec<usize>>,
    folders: Vec<PathBuf>,
    going: Option<Arc<Going>>,
    bytes: Option<u64>,
}

impl Weighing {
    pub const fn of_the_folders(&self) -> Option<u64> {
        self.bytes
    }

    fn stops(&mut self) {
        if let Some(going) = self.going.take() {
            going.stop();
        }
    }
}

impl Files {
    pub fn weighs_what_is_chosen(&mut self, desk: &Desk<Message>) {
        let listing = &self.shown().listing;
        let is_as_before = self.weighing.chosen == *listing.chosen
            && Arc::ptr_eq(&self.weighing.order, &listing.order);

        if is_as_before {
            return;
        }

        let (chosen, order) = ((*listing.chosen).clone(), Arc::clone(&listing.order));
        let is_out_of_reach = listing.folder.is_far_away || listing.folder.bin.is_some();

        let folders = if is_out_of_reach {
            Vec::new()
        } else {
            listing.chosen_folders()
        };
        let has_others = folders != self.weighing.folders;

        self.weighing.stops();
        self.weighing.number += 1;
        self.weighing.chosen = chosen;
        self.weighing.order = order;

        if has_others {
            self.weighing.bytes = None;
            self.weighing.folders.clone_from(&folders);
        }

        if !folders.is_empty() {
            self.weighing.going = Some(weigh(folders, self.weighing.number, desk));
        }
    }

    pub fn learns_the_weight(&mut self, number: u64, bytes: u64) {
        if number == self.weighing.number {
            self.weighing.bytes = Some(bytes);
        }
    }
}

fn weigh(folders: Vec<PathBuf>, number: u64, desk: &Desk<Message>) -> Arc<Going> {
    const UNTIL_THE_CHOICE_STANDS: Duration = Duration::from_millis(120);
    const EVERY: Duration = Duration::from_millis(150);

    let going = Arc::new(Going::new(|_| {}));
    let (post, still) = (desk.post(), Arc::clone(&going));

    thread::spawn(move || {
        thread::sleep(UNTIL_THE_CHOICE_STANDS);

        let mut whole = 0;
        let mut said_at = Instant::now();

        for folder in folders {
            if still.is_stopped() {
                return;
            }

            let weight = Weight::of(&folder, &still, &mut |so_far| {
                if said_at.elapsed() > EVERY {
                    said_at = Instant::now();
                    post.send(Message::Weighed(number, whole + so_far.bytes));
                }
            });

            whole += weight.bytes;
        }

        if !still.is_stopped() {
            post.send(Message::Weighed(number, whole));
        }
    });

    going
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, time::Duration};

    use vde_toolkit::Pick;

    use crate::{
        files::Message,
        moving::tests::{Scratch, Window},
    };

    const PATIENCE: Duration = Duration::from_secs(10);

    fn place_of(window: &Window, name: &str) -> usize {
        window
            .names()
            .iter()
            .position(|shown| shown == name)
            .unwrap()
    }

    fn fills(folder: &Path) {
        fs::create_dir_all(folder.join("old")).unwrap();
        fs::write(folder.join("old/one"), [0; 700]).unwrap();
        fs::write(folder.join("two"), [0; 299]).unwrap();
    }

    #[test]
    fn chosen_folders_are_weighed_with_all_they_hold_and_forgotten_when_others_are_chosen() {
        let scratch = Scratch::new("weighed");

        fills(&scratch.0.join("inner"));

        let mut window = Window::at(scratch.0.clone());

        let (folder, file) = (place_of(&window, "inner"), place_of(&window, "a"));

        window.say(Message::Picked(Pick::Only(folder)));

        assert_eq!(window.files.weighing.of_the_folders(), None);

        let weighed = loop {
            let message = window.desk.next_posted(PATIENCE).expect("a weight");

            if let Message::Weighed(number, bytes) = message {
                break (number, bytes);
            }

            window.say(message);
        };

        assert_eq!(weighed.1, 1000);

        window.say(Message::Weighed(weighed.0, weighed.1));

        assert_eq!(window.files.weighing.of_the_folders(), Some(1000));

        window.say(Message::Picked(Pick::Only(file)));
        window.say(Message::Weighed(weighed.0, weighed.1));

        assert_eq!(window.files.weighing.of_the_folders(), None);
    }
}
