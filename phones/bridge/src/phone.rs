use std::{io, net::SocketAddr, path::Path, sync::Arc};

use vde_tether::{Code, Event, Listener, Sending, Settings, Store, words};
use zeroize::Zeroizing;

use crate::{
    basket::{Basket, SendAs},
    browse::{BrowseHost, HostedBrowse},
    errors::{CodeError, PhoneError, StartError},
    events::{Attention, PhoneEvent, PhoneListener, PhoneStore, Refusal},
    ids::{ComputerId, PictureId, TransferId},
    landing::{FileTaker, IntoHands},
    people::{Computer, PhoneSettings, Power, together},
    words::Word,
};

#[derive(uniffi::Object)]
pub struct Phone {
    engine: vde_tether::Phone,
}

struct Kept(Arc<dyn PhoneStore>);

struct Tells(Arc<dyn PhoneListener>);

impl Store for Kept {
    fn load(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.load()?.map(Zeroizing::new))
    }

    fn save(&self, bytes: &[u8]) -> io::Result<()> {
        Ok(self.0.save(bytes.to_vec())?)
    }
}

impl Listener for Tells {
    fn happened(&self, event: Event) {
        if let Some(event) = PhoneEvent::of(event) {
            let _ = self.0.happened(event);
        }
    }
}

#[uniffi::export]
impl Phone {
    #[uniffi::constructor]
    pub fn start(
        settings: PhoneSettings,
        store: Arc<dyn PhoneStore>,
        listener: Arc<dyn PhoneListener>,
    ) -> Result<Arc<Self>, StartError> {
        let engine = vde_tether::Phone::start(
            Settings::from(settings),
            Arc::new(Kept(store)),
            Arc::new(Tells(listener)),
        )?;

        Ok(Arc::new(Self { engine }))
    }

    #[uniffi::constructor]
    pub fn on_an_errand(
        settings: PhoneSettings,
        store: Arc<dyn PhoneStore>,
        listener: Arc<dyn PhoneListener>,
    ) -> Result<Arc<Self>, StartError> {
        let engine = vde_tether::Phone::on_an_errand(
            Settings::from(settings),
            Arc::new(Kept(store)),
            Arc::new(Tells(listener)),
        )?;

        Ok(Arc::new(Self { engine }))
    }

    pub fn stop(&self) {
        self.engine.stop();
    }

    pub fn computers(&self) -> Vec<Computer> {
        self.engine.known().iter().map(Into::into).collect()
    }

    pub fn is_near(&self, computer: ComputerId) -> bool {
        self.engine.is_near(&computer.into())
    }

    pub fn pair(&self, code: &str) -> Result<(), CodeError> {
        self.engine.pair(Code::read(code)?);
        Ok(())
    }

    pub fn call_pairing_off(&self) {
        self.engine.call_pairing_off();
    }

    pub fn forget(&self, computer: ComputerId) -> Result<(), PhoneError> {
        Ok(self.engine.forget(&computer.into())?)
    }

    pub fn allow(&self, computer: ComputerId, may: &[Power]) -> Result<(), PhoneError> {
        Ok(self.engine.allow(&computer.into(), together(may))?)
    }

    pub fn rename(&self, name: &str) {
        self.engine.rename(name);
    }

    pub fn attend(&self, attention: Attention) {
        self.engine.attend(attention.into());
    }

    pub fn look_up(&self) {
        self.engine.look_up();
    }

    pub fn reach(&self, computer: ComputerId) -> Result<(), PhoneError> {
        Ok(self.engine.reach(&computer.into())?)
    }

    pub fn found(&self, service: &str, places: &[String]) -> Result<(), PhoneError> {
        let places = places
            .iter()
            .map(|place| place.parse::<SocketAddr>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| PhoneError::NotAnAddress)?;

        self.engine.found(service, places);
        Ok(())
    }

    pub fn lost(&self, service: &str) {
        self.engine.lost(service);
    }

    pub fn add_place(&self, computer: ComputerId, typed: &str) -> Result<(), PhoneError> {
        Ok(self.engine.add_place(&computer.into(), typed)?)
    }

    pub fn tell(&self, computer: ComputerId, word: Word) -> Result<(), PhoneError> {
        let word = words::Word::try_from(word)?;

        Ok(self.engine.tell(&computer.into(), word)?)
    }

    pub fn tell_many(&self, computer: ComputerId, words: Vec<Word>) -> Result<(), PhoneError> {
        let target = computer.into();

        for word in words {
            let word = words::Word::try_from(word)?;

            self.engine.tell(&target, word)?;
        }

        Ok(())
    }

    pub fn send(
        &self,
        computer: ComputerId,
        basket: &Basket,
        sent_as: SendAs,
        again: Option<TransferId>,
    ) -> Result<TransferId, PhoneError> {
        let transfer = match again {
            Some(transfer) => transfer.into(),
            None => vde_tether::TransferId::by_chance().map_err(|_| PhoneError::NoRandomness)?,
        };
        let (items, source) = basket.looked_into();

        self.engine.send(
            &computer.into(),
            Sending {
                transfer,
                offered_as: sent_as.into(),
                items,
                source: Box::new(source),
            },
        )?;
        Ok(transfer.into())
    }

    pub fn accept_into(&self, transfer: TransferId, folder: &str) -> Result<(), PhoneError> {
        Ok(self
            .engine
            .accept_into(transfer.into(), Path::new(folder))?)
    }

    pub fn accept_with(
        &self,
        transfer: TransferId,
        taker: Arc<dyn FileTaker>,
    ) -> Result<(), PhoneError> {
        Ok(self
            .engine
            .accept(transfer.into(), Box::new(IntoHands::new(taker)))?)
    }

    pub fn refuse(&self, transfer: TransferId, why: Refusal) -> Result<(), PhoneError> {
        Ok(self.engine.refuse(transfer.into(), why.into())?)
    }

    pub fn call_off(&self, transfer: TransferId) -> Result<(), PhoneError> {
        Ok(self.engine.call_off(transfer.into())?)
    }

    pub fn keep_picture(&self, bytes: Vec<u8>) -> Result<PictureId, PhoneError> {
        Ok(self.engine.keep_picture(&bytes)?.into())
    }

    pub fn picture(&self, picture: PictureId) -> Option<Vec<u8>> {
        self.engine
            .picture(picture.into())
            .map(|bytes| bytes.to_vec())
    }

    pub fn set_browse_host(&self, host: Option<Arc<dyn BrowseHost>>) {
        self.engine
            .set_browse_provider(host.map(|host| Arc::new(HostedBrowse(host)) as _));
    }
}
