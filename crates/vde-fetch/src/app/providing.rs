use std::{path::Path, rc::Rc};

use vde_services::{Asked, Services};
use vde_toolkit::Desk;

use super::{Adding, FetchApp, LookedUp, Message};
use crate::{
    fetches::{Held, Through, is_a_torrent_file, name_in},
    providers::{Provider, Taken},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum With {
    #[default]
    AsUsual,
    Direct,
    Provider(String),
}

#[derive(Clone, Debug)]
pub struct KnownProvider {
    pub id: String,
    pub provider: Provider,
}

impl KnownProvider {
    fn takes(&self, link: &str) -> bool {
        Taken::of(link).is_some_and(|taken| self.provider.way_for(taken).is_some())
    }
}

impl FetchApp {
    pub fn providers_for(&self, adding: &Adding) -> Vec<&KnownProvider> {
        self.providers
            .iter()
            .filter(|known| adding.looked.iter().any(|looked| known.takes(&looked.link)))
            .collect()
    }

    pub fn provider_chosen(&self, adding: &Adding) -> Option<&KnownProvider> {
        let wanted = match &adding.with {
            With::Direct => return None,
            With::AsUsual => self.prefs.usual_provider.as_ref()?,
            With::Provider(id) => id,
        };

        self.providers_for(adding)
            .into_iter()
            .find(|known| known.id == *wanted)
    }

    pub(super) fn through(&self, adding: &Adding, at: usize) -> Option<Through> {
        let known = self.provider_chosen(adding)?;
        let looked = adding.looked.get(at).filter(|looked| looked.is_taken)?;

        let name = match &looked.stand {
            LookedUp::Found(found) => found.name.clone(),

            _ if is_a_torrent_file(&looked.link) => Path::new(&looked.link)
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),

            _ => name_in(&looked.link),
        };

        Some(Through {
            provider: known.id.clone(),
            name,
            unwanted: looked
                .files
                .iter()
                .filter(|file| !file.is_wanted && !file.is_padding)
                .map(last_name_and_size)
                .collect(),
        })
    }

    pub(super) fn looks_who_takes_them(&mut self) {
        let Some(adding) = &self.adding else {
            return;
        };
        let known = self.provider_chosen(adding).cloned();
        let taken: Vec<bool> = adding
            .looked
            .iter()
            .map(|looked| {
                known
                    .as_ref()
                    .is_some_and(|known| known.takes(&looked.link))
            })
            .collect();

        let is_the_same = adding
            .looked
            .iter()
            .zip(&taken)
            .all(|(looked, is_taken)| looked.is_taken == *is_taken);

        if let Some(adding) = self.adding.as_mut().filter(|_| !is_the_same) {
            for (looked, is_taken) in Rc::make_mut(&mut adding.looked).iter_mut().zip(taken) {
                looked.is_taken = is_taken;
            }
        }
    }

    pub(super) fn downloads_with(&mut self, with: With) {
        if let Some(adding) = &mut self.adding {
            adding.with = with;
        }

        self.looks_who_takes_them();
    }

    pub(super) fn takes_of_the_services(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        let is_the_list = matches!(asked, Asked::Listed(_) | Asked::Turn(..));

        if let Some(services) = &mut self.services {
            services.take(asked, desk);
        }

        if is_the_list {
            self.learns_the_providers();
        }
    }

    pub(super) fn learns_the_providers(&mut self) {
        self.providers = self
            .services
            .iter()
            .flat_map(Services::usable)
            .filter_map(|listed| {
                Some(KnownProvider {
                    id: listed.id.clone(),
                    provider: Provider::read(&listed.text).ok()?,
                })
            })
            .collect();
        self.looks_who_takes_them();
    }
}

fn last_name_and_size(file: &Held) -> (String, u64) {
    let name = file
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    (name, file.size)
}
