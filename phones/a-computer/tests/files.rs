use std::{
    fs::{self, File, OpenOptions},
    os::{fd::AsRawFd as _, unix::fs::FileExt as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use parking_lot::Mutex;
use vde_bridge::{
    ArrivingFile, Basket, Ended, FileTaker, Hand, HookError, PhoneEvent, SendAs, TransferId,
};

use crate::both::Both;

const A_LOT: u64 = 480 << 20;
const STRETCH: u64 = 1 << 20;

struct Shelf {
    folder: PathBuf,
    whole: Mutex<Vec<String>>,
}

impl FileTaker for Shelf {
    fn begins(&self, file: ArrivingFile, hand: Arc<Hand>) -> Result<(), HookError> {
        let place = self.folder.join(file.path.join("/"));

        if file.is_folder {
            return fs::create_dir(place).map_err(|_| HookError::Failed);
        }

        let open = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(place)
            .map_err(|_| HookError::Failed)?;

        hand.put(open.as_raw_fd()).map_err(|_| HookError::Failed)
    }

    fn is_whole(&self, file: ArrivingFile) -> Result<(), HookError> {
        self.whole.lock().push(file.path.join("/"));
        Ok(())
    }

    fn abandoned(&self) -> Result<(), HookError> {
        Err(HookError::Failed)
    }
}

fn shelf(folder: PathBuf) -> Arc<Shelf> {
    fs::create_dir(&folder).unwrap();

    Arc::new(Shelf {
        folder,
        whole: Mutex::default(),
    })
}

fn photo(place: &Path) -> Vec<u8> {
    let bytes: Vec<u8> = (0..200_000_u32).map(|at| (at % 251) as u8).collect();

    fs::write(place, &bytes).unwrap();
    bytes
}

fn film(place: &Path) {
    let file = File::create(place).unwrap();

    file.set_len(A_LOT).unwrap();

    for at in (0..A_LOT).step_by(STRETCH as usize) {
        file.write_all_at(&at.to_le_bytes(), at).unwrap();
    }
}

fn is_the_same(one: &Path, other: &Path) -> bool {
    let [one, other] = [one, other].map(|place| File::open(place).unwrap());
    let mut stretches = [vec![0; STRETCH as usize], vec![0; STRETCH as usize]];

    let [of_one, of_other] = &mut stretches;

    other.metadata().unwrap().len() == A_LOT
        && (0..A_LOT).step_by(STRETCH as usize).all(|at| {
            one.read_exact_at(of_one, at).unwrap();
            other.read_exact_at(of_other, at).unwrap();
            of_one == of_other
        })
}

fn offered(event: PhoneEvent) -> Option<TransferId> {
    match event {
        PhoneEvent::Offered { offer, .. } => Some(offer.transfer),
        _ => None,
    }
}

fn carried(event: PhoneEvent) -> Option<u64> {
    match event {
        PhoneEvent::Carried { bytes, .. } if bytes > 0 => Some(bytes),
        _ => None,
    }
}

fn ended(event: PhoneEvent) -> Option<Ended> {
    match event {
        PhoneEvent::TransferEnded { how, .. } => Some(how),
        _ => None,
    }
}

#[test]
fn an_open_file_and_a_folder_go_to_the_computer() {
    let both = Both::paired();
    let picture = both.folder.at("photo.jpg");
    let trip = both.folder.at("Trip");
    let basket = Basket::new();

    let bytes = photo(&picture);

    fs::create_dir(&trip).unwrap();
    fs::write(trip.join("notes.txt"), "sea").unwrap();

    let open = File::open(&picture).unwrap();

    basket
        .add_open("IMG 1.jpg", open.as_raw_fd(), Some(1_700_000_000_000))
        .unwrap();
    drop(open);
    basket.add_path(trip.to_str().unwrap()).unwrap();
    both.pocket
        .phone
        .send(both.computer, &basket, SendAs::Files, None)
        .unwrap();

    assert_eq!((basket.count(), basket.bytes()), (3, 200_003));
    assert_eq!(both.pocket.hears("the end", ended), Ended::Sent);
    assert!(both.desk.says("arrived ").ends_with("IMG 1.jpg/Trip"));

    let arrived = both.folder.at("arrived");

    assert_eq!(fs::read(arrived.join("IMG 1.jpg")).unwrap(), bytes);
    assert_eq!(fs::read(arrived.join("Trip/notes.txt")).unwrap(), b"sea");
}

#[test]
fn files_of_the_computer_land_in_what_the_app_opens_for_them() {
    let mut both = Both::paired();

    let trip = both.folder.at("Trip");
    let taker = shelf(both.folder.at("phone"));

    fs::create_dir(&trip).unwrap();

    let bytes = photo(&trip.join("sea.jpg"));

    fs::write(trip.join("zero.txt"), "").unwrap();
    both.desk.asks(&format!("send {}", trip.display()));

    let transfer = both.pocket.hears("the offer", offered);

    both.pocket
        .phone
        .accept_with(transfer, Arc::clone(&taker) as _)
        .unwrap();

    assert_eq!(
        both.pocket.hears("the end", ended),
        Ended::Arrived {
            names: vec!["Trip".to_owned()]
        }
    );
    assert_eq!(
        *taker.whole.lock(),
        ["Trip", "Trip/sea.jpg", "Trip/zero.txt"]
    );
    assert_eq!(fs::read(taker.folder.join("Trip/sea.jpg")).unwrap(), bytes);
}

#[test]
fn a_file_goes_on_after_the_computer_lost_its_power_in_the_middle_of_it() {
    let mut both = Both::paired();

    let reel = both.folder.at("film.mkv");
    let basket = Basket::new();

    film(&reel);

    basket.add_path(reel.to_str().unwrap()).unwrap();
    both.pocket
        .phone
        .send(both.computer, &basket, SendAs::Files, None)
        .unwrap();

    let before = both.pocket.hears("that it is under way", carried);

    both.the_computer_loses_its_power_and_begins_again();
    both.pocket.hears("that the computer is back", |event| {
        matches!(event, PhoneEvent::Near { is_fresh: true, .. }).then_some(())
    });

    assert!(before < A_LOT);
    assert_eq!(both.pocket.hears("the end", ended), Ended::Sent);
    assert!(is_the_same(&reel, &both.folder.at("arrived/film.mkv")));
}

#[test]
fn a_file_from_the_computer_goes_on_in_the_hand_it_was_given() {
    let mut both = Both::paired();

    let reel = both.folder.at("film.mkv");
    let taker = shelf(both.folder.at("phone"));

    film(&reel);

    both.desk.asks(&format!("send {}", reel.display()));

    let sending = both.desk.says("sending ");
    let transfer = both.pocket.hears("the offer", offered);

    both.pocket
        .phone
        .accept_with(transfer, Arc::clone(&taker) as _)
        .unwrap();

    let before = both.pocket.hears("that it is under way", carried);

    both.the_computer_loses_its_power_and_begins_again();

    assert!(before < A_LOT);

    both.desk
        .asks(&format!("send-again {sending} {}", reel.display()));

    assert_eq!(
        both.pocket.hears("the end", ended),
        Ended::Arrived {
            names: vec!["film.mkv".to_owned()]
        }
    );
    assert_eq!(*taker.whole.lock(), ["film.mkv"]);
    assert!(is_the_same(&reel, &taker.folder.join("film.mkv")));
}
