use std::sync::Arc;

use parking_lot::Mutex;
use vde_bridge::{
    Basket, CodeError, HookError, Kind, Phone, PhoneError, PhoneEvent, PhoneListener,
    PhoneSettings, PhoneStore, SendAs, StartError, StoreError, Word, read_code,
};

#[derive(Default)]
struct Kept(Mutex<Option<Vec<u8>>>);

struct Broken(StoreError);

struct Deaf;

impl PhoneStore for Kept {
    fn load(&self) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.0.lock().clone())
    }

    fn save(&self, bytes: Vec<u8>) -> Result<(), StoreError> {
        *self.0.lock() = Some(bytes);
        Ok(())
    }
}

impl PhoneStore for Broken {
    fn load(&self) -> Result<Option<Vec<u8>>, StoreError> {
        Err(self.0)
    }

    fn save(&self, _: Vec<u8>) -> Result<(), StoreError> {
        Err(self.0)
    }
}

impl PhoneListener for Deaf {
    fn happened(&self, _: PhoneEvent) -> Result<(), HookError> {
        Err(HookError::Failed)
    }
}

fn settings() -> PhoneSettings {
    PhoneSettings {
        name: "Pocket".to_owned(),
        kind: Kind::Phone,
        system: "A test".to_owned(),
        app_version: "1".to_owned(),
        can: Vec::new(),
        may_at_first: Vec::new(),
        searches_by_itself: false,
    }
}

fn starts(store: impl PhoneStore + 'static) -> Result<Arc<Phone>, StartError> {
    Phone::start(settings(), Arc::new(store), Arc::new(Deaf))
}

#[test]
fn a_phone_whose_store_cannot_be_read_does_not_begin_as_somebody_new() {
    for why in [StoreError::NotNow, StoreError::Failed] {
        assert_eq!(starts(Broken(why)).err(), Some(StartError::StoreFailed));
    }

    assert_eq!(
        starts(Kept(Mutex::new(Some(vec![1, 255, 255, 9])))).err(),
        Some(StartError::KeptIsSpoilt)
    );
}

#[test]
fn an_errand_of_a_phone_that_never_began_is_refused() {
    let store = Arc::new(Kept::default());
    let refused = Phone::on_an_errand(settings(), Arc::clone(&store) as _, Arc::new(Deaf));

    assert_eq!(refused.err(), Some(StartError::NothingKept));
    assert!(store.0.lock().is_none());
}

#[test]
fn a_code_of_something_else_is_told_from_a_spoilt_one() {
    assert_eq!(
        read_code("https://example.org"),
        Err(CodeError::SomethingElse)
    );
    assert_eq!(read_code("vde-phone:nonsense"), Err(CodeError::Spoilt));
}

#[test]
fn what_cannot_be_done_is_answered_at_once() {
    let phone = starts(Kept::default()).unwrap();
    let nobody = vde_bridge::ComputerId::from(vde_tether::PublicKey::new([7; 32]));

    assert_eq!(
        phone.tell(nobody, Word::Ring { rings: true }),
        Err(PhoneError::Unknown)
    );
    assert_eq!(
        phone.send(nobody, &Basket::new(), SendAs::Files, None),
        Err(PhoneError::Unknown)
    );
    assert_eq!(
        phone.found("A computer", &["nowhere".to_owned()]),
        Err(PhoneError::NotAnAddress)
    );

    phone.stop();
    phone.stop();
}
