use vde_render::Place;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Images {
    shown: Place,
    comes: Option<Place>,
    ahead: Option<Place>,
}

impl Images {
    pub const fn new() -> Self {
        Self {
            shown: Place::First,
            comes: None,
            ahead: None,
        }
    }

    pub fn free(&self) -> Place {
        [Place::First, Place::Second]
            .into_iter()
            .find(|place| !self.is_used(*place))
            .unwrap_or(Place::Third)
    }

    pub fn is_used(&self, place: Place) -> bool {
        self.shown == place || self.comes == Some(place) || self.ahead == Some(place)
    }

    pub const fn waits(&self) -> Option<Place> {
        match self.comes {
            None => self.ahead,
            Some(_) => None,
        }
    }

    pub const fn is_drawn_ahead(&mut self, place: Place) {
        self.ahead = Some(place);
    }

    pub fn was_taken(&mut self, place: Place) {
        self.ahead.take_if(|ahead| *ahead == place);
        self.comes = Some(place);
    }

    pub fn was_shown(&mut self) {
        if let Some(comes) = self.comes.take() {
            self.shown = comes;
        }
    }

    pub const fn was_refused(&mut self) {
        self.ahead = None;
    }

    pub const fn was_taken_away(&mut self) {
        self.comes = None;
        self.ahead = None;
    }
}

#[cfg(test)]
mod tests {
    use vde_render::Place;

    use super::Images;

    #[test]
    fn frames_that_wait_for_the_flip_go_to_and_fro_between_two_images() {
        let mut images = Images::new();

        let drawn = [(); 4].map(|()| {
            let place = images.free();

            images.was_taken(place);
            images.was_shown();
            place
        });

        assert_eq!(
            drawn,
            [Place::Second, Place::First, Place::Second, Place::First]
        );
    }

    #[test]
    fn what_is_drawn_ahead_never_goes_where_something_is_shown_or_comes() {
        let mut images = Images::new();
        let mut shown = Place::First;
        let mut comes = images.free();

        images.was_taken(comes);

        for _ in 0..10 {
            let ahead = images.free();

            assert!(ahead != shown && ahead != comes);
            assert_eq!(images.waits(), None);

            images.is_drawn_ahead(ahead);

            assert_eq!(images.waits(), None);

            images.was_shown();

            assert_eq!(images.waits(), Some(ahead));

            images.was_taken(ahead);

            assert_eq!(images.waits(), None);

            (shown, comes) = (comes, ahead);
        }
    }

    #[test]
    fn a_waiting_image_that_is_refused_or_taken_away_is_free_again() {
        for ends in [Images::was_refused, Images::was_taken_away] {
            let mut images = Images::new();

            images.was_taken(Place::Second);
            images.is_drawn_ahead(Place::Third);
            images.was_shown();
            ends(&mut images);

            assert_eq!(images.waits(), None);
            assert!(!images.is_used(Place::Third));
            assert_eq!(images.free(), Place::First);
        }
    }
}
