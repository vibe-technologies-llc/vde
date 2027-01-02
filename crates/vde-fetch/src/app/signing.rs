use vde_core::Secret;

use super::FetchApp;
use crate::fetches::{Number, SignIn, Stand, Wish};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    Download(Number),
    Link(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signing {
    pub of: Of,
    pub host: String,
    pub browser: Option<String>,
    pub user: String,
    pub password: Secret,
    pub shows: bool,
    pub is_remembered: bool,
    pub is_wrong: bool,
}

impl Signing {
    pub fn in_at(of: Of, host: String) -> Self {
        Self {
            of,
            host,
            browser: None,
            user: String::new(),
            password: Secret::default(),
            shows: false,
            is_remembered: true,
            is_wrong: false,
        }
    }

    pub fn is_filled(&self) -> bool {
        self.browser.is_some() || !self.user.trim().is_empty()
    }

    fn done(self) -> SignIn {
        match self.browser {
            Some(browser) => SignIn::CookiesOf(browser),
            None => SignIn::Password {
                user: self.user.trim().to_owned(),
                password: self.password,
                is_remembered: self.is_remembered,
            },
        }
    }
}

impl FetchApp {
    pub(super) fn asks_to_sign_in(&mut self) {
        if let Some(download) = self.only_chosen()
            && let Stand::NeedsSignIn { host } = &download.stand
        {
            let of = Of::Download(download.number);

            self.signing = Some(Signing::in_at(of, host.clone()));
        }
    }

    pub(super) fn signs_in_by(&mut self, browser: Option<String>) {
        if let Some(signing) = &mut self.signing {
            signing.browser = browser;
        }
    }

    pub(super) fn user_typed(&mut self, user: String) {
        if let Some(signing) = &mut self.signing {
            signing.user = user;
            signing.is_wrong = false;
        }
    }

    pub(super) fn password_typed(&mut self, password: Secret) {
        if let Some(signing) = &mut self.signing {
            signing.password = password;
            signing.is_wrong = false;
        }
    }

    pub(super) fn toggles_the_password(&mut self) {
        if let Some(signing) = &mut self.signing {
            signing.shows = !signing.shows;
        }
    }

    pub(super) fn toggles_remember(&mut self) {
        if let Some(signing) = &mut self.signing {
            signing.is_remembered = !signing.is_remembered;
        }
    }

    pub(super) fn signs_in_now(&mut self) {
        let Some(signing) = self.signing.take_if(|signing| signing.is_filled()) else {
            return;
        };

        match signing.of.clone() {
            Of::Download(number) => self.behind.wishes(Wish::SignIn(number, signing.done())),
            Of::Link(link) => self.looks_again_with(&link, signing.done()),
        }
    }
}
