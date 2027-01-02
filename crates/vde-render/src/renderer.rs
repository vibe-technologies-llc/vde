use std::{rc::Rc, sync::Arc, thread, time::Duration};

use vde_color::Display;
use vde_core::{DeviceNumber, DmaBuf, Layout, Size};
use vde_vk::{
    Adapter, Depth, Device, Instance, Kind, Onto, Original, Paper, Parcel, Pipelines, Priority,
    Reader, Standing,
};

use crate::{
    canvas::Canvas,
    error::{Error, Result},
    letters::Letters,
    meter::Meter,
    picture::Picture,
    pictures::Pictures,
};

pub struct Renderer {
    adapter: Adapter,
    device: Device,
    letters: Rc<Letters>,
    pictures: Rc<Pictures>,
    pipelines: Rc<Pipelines>,
}

impl Renderer {
    pub fn open(card: Option<DeviceNumber>) -> Result<Self> {
        Self::open_at(card, Priority::Ordinary)
    }

    pub fn open_at(card: Option<DeviceNumber>, priority: Priority) -> Result<Self> {
        let instance = Instance::open()?;
        let adapters = instance.adapters()?;
        let found = adapters.len();

        let adapter = preferred(adapters, card).ok_or(Error::NoAdapter { found })?;
        let device = instance.device(&adapter, priority)?;

        Self::of(adapter, device)
    }

    pub fn open_to_draw() -> Result<Self> {
        let instance = Instance::open()?;
        let adapters = instance.adapters()?;
        let found = adapters.len();

        let adapter = preferred_to_draw(adapters).ok_or(Error::NoAdapter { found })?;
        let device = instance.device_to_draw(&adapter)?;

        Self::of(adapter, device)
    }

    fn of(adapter: Adapter, device: Device) -> Result<Self> {
        let pipelines = Pipelines::new(&device)?;

        Ok(Self {
            pictures: Rc::new(Pictures::new(Rc::clone(&pipelines))),
            letters: Rc::new(Letters::new(Rc::clone(&pipelines))),
            pipelines,
            adapter,
            device,
        })
    }

    pub fn opened_anew(&self, card: Option<DeviceNumber>) -> Result<Self> {
        const TRIES: u32 = 25;
        const BETWEEN_TRIES: Duration = Duration::from_millis(200);

        for _ in 1..TRIES {
            if let Ok(Some(opened)) = self.opened_anew_by_its_own(card) {
                return Ok(opened);
            }

            thread::sleep(BETWEEN_TRIES);
        }

        self.opened_anew_by_any(card)
    }

    pub fn opened_anew_by_its_own(&self, card: Option<DeviceNumber>) -> Result<Option<Self>> {
        let opened = self.opened_anew_by_any(card)?;

        Ok(is_of(&opened.adapter, card).then_some(opened))
    }

    pub fn opened_anew_by_any(&self, card: Option<DeviceNumber>) -> Result<Self> {
        let opened = Self::open_at(card, self.standing().asked())?;
        let letters = Letters::of(
            Arc::clone(self.letters.fonts()),
            Rc::clone(&opened.pipelines),
        );

        Ok(Self {
            letters: Rc::new(letters),
            ..opened
        })
    }

    pub const fn adapter(&self) -> &Adapter {
        &self.adapter
    }

    pub fn standing(&self) -> Standing {
        self.device.standing()
    }

    pub fn modifiers(&self, size: Size) -> Result<Vec<u64>> {
        self.modifiers_in(size, Depth::Eight)
    }

    pub fn modifiers_in(&self, size: Size, depth: Depth) -> Result<Vec<u64>> {
        Ok(self.device.modifiers(size, depth)?)
    }

    pub fn lets_go_of_what_it_can_spare(&self) {
        self.pictures.keeps_only_what_is_drawn();
    }

    pub fn letters(&self) -> &Letters {
        &self.letters
    }

    pub fn picture(&self, size: Size, has_alpha: bool) -> Result<Picture> {
        Picture::new(&self.pipelines, size, has_alpha)
    }

    pub fn picture_in(&self, size: Size, depth: Depth, has_alpha: bool) -> Result<Picture> {
        Picture::in_depth(&self.pipelines, size, depth, has_alpha)
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub fn has_no_memory_left(&self, is_full: bool) {
        self.device.has_no_memory_left(is_full);
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub fn picture_in_yuv(&self, size: Size, format: u32, planes: [&[u8]; 2]) -> Result<Picture> {
        Picture::in_yuv(&self.pipelines, size, format, planes)
    }

    pub fn layouts(&self) -> Vec<Layout> {
        self.device.layouts()
    }

    pub fn imported(&self, memory: &DmaBuf) -> Result<Picture> {
        Picture::over(&self.pipelines, memory)
    }

    pub fn picture_to_fill_in(&self, size: Size, format: u32) -> Result<Picture> {
        Picture::to_fill_in(&self.pipelines, size, format)
    }

    pub fn original(&self, memory: &DmaBuf) -> Result<Rc<Original>> {
        Ok(Original::over(&self.device, memory)?)
    }

    pub fn parcel(&self, size: Size, format: u32, reader: Reader) -> Result<Parcel> {
        Ok(Parcel::new(&self.device, size, format, reader)?)
    }

    pub fn layouts_to_draw_on(&self) -> Vec<Layout> {
        self.device.layouts_to_draw_on()
    }

    pub fn paper(&self, memory: &DmaBuf) -> Result<Rc<Paper>> {
        Ok(Paper::over(&self.pipelines, memory)?)
    }

    pub fn meter(&self) -> Result<Meter> {
        Meter::new(&self.pipelines)
    }

    pub fn canvas(&self, size: Size, modifiers: &[u64], display: &Display) -> Result<Canvas> {
        self.canvas_onto(Onto::plain(size), modifiers, display)
    }

    pub fn canvas_onto(&self, onto: Onto, modifiers: &[u64], display: &Display) -> Result<Canvas> {
        Canvas::new(
            &self.pipelines,
            &self.letters,
            &self.pictures,
            onto,
            modifiers,
            display,
        )
    }

    pub fn canvas_to_read(&self, onto: Onto, display: &Display) -> Result<Canvas> {
        Canvas::to_read(
            &self.pipelines,
            &self.letters,
            &self.pictures,
            onto,
            display,
        )
    }

    pub fn canvas_for_papers(&self, onto: Onto, display: &Display) -> Result<Canvas> {
        Canvas::onto_papers(
            &self.pipelines,
            &self.letters,
            &self.pictures,
            onto,
            display,
        )
    }
}

pub fn preferred(adapters: Vec<Adapter>, card: Option<DeviceNumber>) -> Option<Adapter> {
    adapters
        .into_iter()
        .filter(Adapter::can_draw_the_desktop)
        .min_by_key(|adapter| (!is_of(adapter, card), woken_last(adapter.kind)))
}

pub fn preferred_to_draw(adapters: Vec<Adapter>) -> Option<Adapter> {
    adapters
        .into_iter()
        .filter(Adapter::can_draw)
        .min_by_key(|adapter| (woken_last(adapter.kind), !adapter.can_draw_the_desktop()))
}

fn is_of(adapter: &Adapter, card: Option<DeviceNumber>) -> bool {
    card.is_none() || adapter.card == card || adapter.render == card
}

const fn woken_last(kind: Kind) -> u8 {
    match kind {
        Kind::Integrated => 0,
        Kind::Virtual => 1,
        Kind::Other => 2,
        Kind::Discrete => 3,
        Kind::Software => 4,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::DeviceNumber;
    use vde_vk::{Adapter, BASELINE, Extension, Kind};

    use super::{preferred, preferred_to_draw};

    fn adapter(kind: Kind, missing: Vec<Extension>) -> Adapter {
        Adapter {
            name: format!("{kind:?}"),
            kind,
            version: BASELINE,
            missing,
            uuid: [0; 16],
            card: None,
            render: None,
            driver: String::new(),
        }
    }

    #[test]
    fn the_adapter_that_wakes_least_is_preferred_among_those_that_can_draw() {
        let discrete = adapter(Kind::Discrete, Vec::new());
        let integrated = adapter(Kind::Integrated, Vec::new());
        let lacking = adapter(Kind::Integrated, vec![Extension::DmaBuf]);
        let software = adapter(
            Kind::Software,
            vec![Extension::DrmModifiers, Extension::DrmNode],
        );

        assert_eq!(
            preferred(vec![discrete.clone(), integrated.clone()], None),
            Some(integrated)
        );
        assert_eq!(
            preferred(vec![lacking.clone(), discrete.clone()], None),
            Some(discrete.clone())
        );
        assert_eq!(preferred(vec![lacking, software.clone()], None), None);
        assert_eq!(
            preferred_to_draw(vec![software.clone(), discrete.clone()]),
            Some(discrete)
        );
        assert_eq!(preferred_to_draw(vec![software.clone()]), Some(software));
    }

    #[test]
    fn the_desktop_refuses_an_adapter_without_modifiers() {
        let without_modifiers = adapter(Kind::Integrated, vec![Extension::DrmModifiers]);

        assert!(without_modifiers.can_draw());
        assert!(!without_modifiers.can_draw_the_desktop());
        assert_eq!(preferred(vec![without_modifiers.clone()], None), None);
        assert_eq!(
            preferred_to_draw(vec![without_modifiers.clone()]),
            Some(without_modifiers)
        );
    }

    #[test]
    fn a_card_is_drawn_for_by_its_own_gpu_when_it_can() {
        let card = Some(DeviceNumber {
            major: 226,
            minor: 1,
        });
        let integrated = adapter(Kind::Integrated, Vec::new());
        let beside_the_screen = Adapter {
            card,
            ..adapter(Kind::Discrete, Vec::new())
        };
        let lacking = Adapter {
            missing: vec![Extension::DmaBuf],
            ..beside_the_screen.clone()
        };

        assert_eq!(
            preferred(vec![integrated.clone(), beside_the_screen.clone()], card),
            Some(beside_the_screen)
        );
        assert_eq!(
            preferred(vec![integrated.clone(), lacking], card),
            Some(integrated)
        );
    }
}
