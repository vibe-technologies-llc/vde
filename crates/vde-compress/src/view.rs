use std::{
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use vde_core::Picture;
use vde_toolkit::{
    Button, Choice, Dialog, DropDown, Element, FieldEnd, Heading, Keyword, Offer, Offers,
    SecretTyping, Setting, Text, Tone, Typing,
    widgets::{Icon, Number, Size},
};
use vde_words::{common, numbers, sized};
use vde_work::{Format, Level, name_of};

use crate::{
    compress::{Compress, Part, PartSize, Said, Trouble},
    words,
};

pub(crate) const TWO_LINES: f32 = 44.0;
pub(crate) const SMALL_LINE: f32 = 16.0;
const LINE: f32 = 18.0;
const BETWEEN: f32 = 10.0;

#[derive(Clone, Debug, Default)]
pub struct Art {
    pub archive: Option<Picture>,
    pub folder: Option<Picture>,
    pub places: Vec<(PathBuf, Option<Picture>)>,
}

impl Art {
    fn of_the(&self, folder: &Path) -> Option<Picture> {
        self.places
            .iter()
            .find(|(place, _)| place == folder)
            .map_or_else(|| self.folder.clone(), |(_, picture)| picture.clone())
    }
}

impl Compress {
    pub fn heading(&self, art: &Art) -> Heading {
        let about = self.counted.as_ref().map_or_else(
            || words::counting().to_owned(),
            |counted| words::files_and_size(counted.files, sized(counted.bytes)),
        );

        Heading {
            picture: art.archive.clone(),
            about,
        }
    }

    pub fn dialog<M: Clone + 'static>(
        &self,
        art: &Art,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Dialog<M> {
        let title = match self.sources.as_slice() {
            [path] => words::compress_one(name_of(path)),
            several => words::compress_many(several.len() as u64),
        };
        let parts = Part::ALL.map(|part| Choice {
            text: part.name().to_owned(),
            tone: Tone::Plain,
            means: says(Said::Turned(part)),
        });

        let place = Part::ALL.iter().position(|part| *part == self.part);
        let mut shown = match self.part {
            Part::Archive => self.archive(art, says),
            Part::Password if self.format.supports_password() => self.password(says),
            Part::Password => self.no_password(says).into_iter().collect(),
            Part::Files => self.files(says),
        };

        shown.push(Element::Spread);

        let all = vec![
            Element::Switcher(parts.into(), place),
            Element::gap(12.0),
            Element::tab_of(
                "parts of compressing",
                (place.unwrap_or_default(), self.part.name()),
                Element::stacked(shown),
            ),
            Element::gap(12.0),
            self.foot(says),
            Element::gap(16.0),
        ];

        Dialog {
            title,
            icon: Icon::File,
            view: Element::around(0.0, 0.0, Element::stacked(all)),
            wide: 480.0,
            tall: 396.0,
            closed: says(Said::Closes),
        }
    }

    fn archive<M: Clone + 'static>(
        &self,
        art: &Art,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
        const AS_WIDE_AS_A_FOLDER: f32 = 200.0;
        const SAVED_TO: f32 = 34.0;

        let mut all = vec![
            self.named(says),
            Element::gap(BETWEEN),
            Element::label(words::format()).as_tall(SMALL_LINE),
            Element::gap(6.0),
            self.formats(0..Format::ALL.len(), says),
            Element::gap(6.0),
            small(self.hint()),
            Element::gap(BETWEEN),
        ];

        all.extend(self.compression(says));
        all.extend([
            Element::gap(BETWEEN),
            Element::row(vec![
                Element::text(words::save_to()),
                Element::Spread,
                self.saved_to(art, AS_WIDE_AS_A_FOLDER, says),
            ])
            .as_tall(SAVED_TO),
        ]);
        all
    }

    pub(crate) fn named<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        Element::Typing(Typing {
            key: "compress as".to_owned(),
            text: self.name.clone(),
            unless_typed: common::name().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: Some(self.selects),
            typed: Rc::new(move |name| says(Said::Named(name))),
            entered: Some(says(Said::Starts)),
        })
        .ended(FieldEnd::Told(self.format.ending().to_owned()))
    }

    pub(crate) fn formats<M: Clone + 'static>(
        &self,
        shown: Range<usize>,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        let formats = &Format::ALL[shown];
        let choices = formats
            .iter()
            .map(|format| Choice {
                text: format_name(*format).to_owned(),
                tone: Tone::Plain,
                means: says(Said::As(*format)),
            })
            .collect();

        Element::Tiles(
            choices,
            formats.iter().position(|format| *format == self.format),
        )
    }

    pub(crate) fn hint(&self) -> &'static str {
        match self.format {
            Format::Zip => words::format_zip(),
            Format::SevenZip => words::format_seven_zip(),
            Format::TarZstd => words::format_tar_zstd(),
            Format::TarXz => words::format_tar_xz(),
            Format::TarGzip => words::format_tar_gzip(),
            Format::Tar => words::format_tar(),
        }
    }

    pub(crate) fn saved_to<M: Clone + 'static>(
        &self,
        art: &Art,
        wide: f32,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        let folders = self
            .places
            .iter()
            .map(|place| Offer {
                text: folder_name(place),
                picture: art.of_the(place),
                means: says(Said::Into(place.clone())),
            })
            .chain([Offer {
                text: words::other_folder().to_owned(),
                picture: None,
                means: says(Said::ChoosesAnotherFolder),
            }])
            .collect();

        Element::DropDown(DropDown {
            name: words::save_to().to_owned(),
            wide,
            offers: Offers {
                all: folders,
                chosen: self.places.iter().position(|place| *place == self.into),
                unless_chosen: folder_name(&self.into),
            },
        })
    }

    pub(crate) fn compression<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> [Element<M>; 3] {
        let levels = self.format.levels();
        let level = self.level();

        let told = match (levels, level) {
            ([], _) | (_, None) => words::compression_none(),
            ([_], _) => words::compression_only_one(),
            (_, Some(level)) => level_name(level),
        };
        let place = levels
            .iter()
            .position(|one| Some(*one) == level)
            .unwrap_or_default();

        let track = Element::Track(
            Number {
                value: place as f64,
                least: 0.0,
                most: levels.len().saturating_sub(1).max(1) as f64,
                step: 1.0,
                unit: "",
                is_whole: true,
                is_slid: true,
                is_said_at_the_end: false,
            },
            Rc::new(move |at| {
                let place = (at.round().max(0.0) as usize).min(levels.len().saturating_sub(1));

                says(Said::Squeezed(
                    levels.get(place).copied().unwrap_or_default(),
                ))
            }),
        )
        .called(format!("{}, {told}", words::compression()));
        let row = Element::row(vec![
            small(words::fast()),
            Element::around(2.0, 0.0, track),
            small(words::small()),
        ])
        .as_tall(28.0);

        [
            Element::row(vec![
                Element::label(words::compression()).as_tall(SMALL_LINE),
                Element::Spread,
                plain_small(told),
            ]),
            Element::gap(2.0),
            if levels.len() > 1 { row } else { row.off() },
        ]
    }

    fn password<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
        let [first, second] = self.fields_of_the_password(says);

        vec![
            Element::label(words::password()).as_tall(SMALL_LINE),
            Element::gap(6.0),
            first,
            Element::gap(6.0),
            second,
            Element::gap(BETWEEN),
            self.hides(says),
            Element::gap(12.0),
            Element::row(vec![
                Element::Alone(Icon::Info, 16.0),
                small(words::password_forgotten()),
            ]),
        ]
    }

    pub(crate) fn fields_of_the_password<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> [Element<M>; 2] {
        let is_repeated = self.again.reveal() == self.password.reveal();
        let is_begun_well = self.password.reveal().starts_with(self.again.reveal());

        let field = |key: &str, text, unless_typed: &str, takes_the_keys, typed| {
            Element::Secret(SecretTyping {
                key: key.to_owned(),
                text,
                unless_typed: unless_typed.to_owned(),
                icon: None,
                takes_the_keys,
                is_wide: true,
                is_hidden: self.is_hidden,
                typed,
                entered: Some(says(Said::Starts)),
            })
        };
        let first = field(
            "compress with password",
            self.password.clone(),
            words::password(),
            true,
            Rc::new(move |password| says(Said::Typed(password))),
        );
        let second = field(
            "compress with password again",
            self.again.clone(),
            words::password_again(),
            false,
            Rc::new(move |password| says(Said::Again(password))),
        );

        let end = match (self.again.is_empty(), is_repeated, is_begun_well) {
            (true, ..) | (_, false, true) => FieldEnd::Told(String::new()),
            (_, true, _) => FieldEnd::Right,
            _ => FieldEnd::Wrong,
        };
        [
            first.ended(FieldEnd::Shows(says(Said::Shows))),
            second.ended(end),
        ]
    }

    pub(crate) fn hides<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        let hides = |about: String, is_on| {
            Element::setting(
                words::hide_names(),
                about,
                Setting::Switch {
                    is_on,
                    turned: says(Said::HidesNames),
                },
                None,
            )
            .as_tall(TWO_LINES)
        };

        if self.format.hides_names() {
            hides(words::hide_names_about().to_owned(), self.hides_names())
        } else {
            hides(words::hide_names_not(format_name(self.format)), false).off()
        }
    }

    fn no_password<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
        let others = Format::ALL
            .into_iter()
            .filter(|format| format.supports_password())
            .map(|format| {
                Element::button(
                    words::use_format(format_name(format)),
                    says(Said::As(format)),
                )
            })
            .collect();

        vec![
            Element::Spread,
            Element::middle(Element::Alone(Icon::Unlocked, 28.0)),
            Element::gap(11.0),
            Element::middle(
                Element::heading(words::no_password_title(format_name(self.format))).as_tall(LINE),
            ),
            Element::gap(3.0),
            Element::middle(Element::toned(words::no_password_about(), Tone::Faint).as_tall(LINE)),
            Element::gap(15.0),
            Element::middle(Element::Flowing(8.0, others)),
        ]
    }

    fn files<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
        const AS_WIDE_AS_A_SIZE: f32 = 150.0;
        const MOST_OF_THE_NAMES: f32 = 50.0;

        let hidden = self.counted.as_ref().map_or_else(
            || words::counting().to_owned(),
            |counted| match &counted.hidden_name {
                Some(name) if counted.hidden_files > 0 => {
                    words::skip_hidden_about(counted.hidden_files, name.to_string_lossy())
                }

                _ => words::skip_hidden_none().to_owned(),
            },
        );
        let switch = |name: &str, about: &str, is_on, turned| {
            Element::setting(name, about, Setting::Switch { is_on, turned }, None)
                .as_tall(TWO_LINES)
        };

        vec![
            switch(
                words::skip_hidden(),
                &hidden,
                self.skips.hidden,
                says(Said::SkipsHidden),
            ),
            Element::gap(BETWEEN),
            Element::text(words::skip_named()).as_tall(LINE),
            Element::gap(7.0),
            Element::no_taller_than(MOST_OF_THE_NAMES, "skipped names", self.skipped(says)),
            Element::gap(BETWEEN),
            Element::row(vec![
                Element::setting(
                    words::split(),
                    words::split_about(),
                    Setting::Told(String::new()),
                    None,
                )
                .as_tall(TWO_LINES),
                self.sizes(AS_WIDE_AS_A_SIZE, says),
            ])
            .as_tall(TWO_LINES),
            Element::gap(BETWEEN),
            switch(
                words::move_originals(),
                words::move_originals_about(),
                self.bins_the_originals,
                says(Said::BinsTheOriginals),
            ),
        ]
    }

    pub(crate) fn sizes<M: Clone + 'static>(
        &self,
        wide: f32,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        Element::DropDown(DropDown {
            name: words::split().to_owned(),
            wide,
            offers: Offers {
                all: PartSize::ALL
                    .map(|size| Offer {
                        text: size_name(size),
                        picture: None,
                        means: says(Said::Splits(size)),
                    })
                    .into(),
                chosen: PartSize::ALL.iter().position(|size| *size == self.size),
                unless_chosen: String::new(),
            },
        })
    }

    pub(crate) fn skipped<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        const AS_TALL_AS_A_KEYWORD: f32 = 24.0;

        let mut all: Vec<Element<M>> = self
            .skips
            .named
            .iter()
            .enumerate()
            .map(|(place, name)| {
                Element::Keyword(Keyword {
                    text: name.clone(),
                    before: None,
                    after: Some(Icon::Close),
                    is_hollow: false,
                    told: words::skip_remove(name.as_str()),
                    means: says(Said::Skips(place)),
                })
            })
            .collect();

        all.push(match &self.adding {
            Some(adding) => Element::Typing(Typing {
                key: "skip named".to_owned(),
                text: adding.clone(),
                unless_typed: words::skip_hint().to_owned(),
                icon: None,
                takes_the_keys: true,
                is_wide: false,
                selects: None,
                typed: Rc::new(move |text| says(Said::Adding(text))),
                entered: Some(says(Said::Added)),
            })
            .as_tall(AS_TALL_AS_A_KEYWORD),

            None => Element::Keyword(Keyword {
                text: words::skip_add().to_owned(),
                before: Some(Icon::Plus),
                after: None,
                is_hollow: true,
                told: words::skip_add().to_owned(),
                means: says(Said::Adds),
            }),
        });

        Element::Flowing(6.0, all)
    }

    fn foot<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        let trouble = self.trouble();

        let told = match trouble {
            Some(trouble) => trouble_told(trouble).to_owned(),
            None if self.part == Part::Files => self.counted.as_ref().map_or_else(
                || words::counting().to_owned(),
                |counted| words::files_and_size(counted.kept_files, sized(counted.kept_bytes)),
            ),
            None if self.is_locked() => words::with_password(format_name(self.format)),
            None => words::without_password(format_name(self.format)),
        };
        let is_wrong = trouble.is_some_and(|trouble| trouble != Trouble::NotRepeated);

        Element::Flowing(
            8.0,
            vec![
                toned_small(told, if is_wrong { Tone::Danger } else { Tone::Faint }),
                Element::Spread,
                Element::button(common::cancel(), says(Said::Closes)),
                Element::Button(Button {
                    text: words::compress().to_owned(),
                    icon: None,
                    is_main: true,
                    means: trouble.is_none().then(|| says(Said::Starts)),
                }),
            ],
        )
    }
}

pub(crate) fn small<M>(text: impl Into<String>) -> Element<M> {
    toned_small(text, Tone::Faint)
}

fn plain_small<M>(text: impl Into<String>) -> Element<M> {
    toned_small(text, Tone::Plain)
}

pub(crate) fn toned_small<M>(text: impl Into<String>, tone: Tone) -> Element<M> {
    Element::Text(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
    .as_tall(SMALL_LINE)
}

fn folder_name(path: &Path) -> String {
    name_of(path)
}

pub const fn kind_of(format: Format) -> &'static str {
    match format {
        Format::Zip => "application/zip",
        Format::SevenZip => "application/x-7z-compressed",
        Format::TarZstd => "application/x-zstd-compressed-tar",
        Format::TarXz => "application/x-xz-compressed-tar",
        Format::TarGzip => "application/x-compressed-tar",
        Format::Tar => "application/x-tar",
    }
}

pub(crate) const fn format_name(format: Format) -> &'static str {
    match format {
        Format::Zip => "ZIP",
        Format::SevenZip => "7z",
        Format::TarZstd => "tar.zst",
        Format::TarXz => "tar.xz",
        Format::TarGzip => "tar.gz",
        Format::Tar => "tar",
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Fast => words::fast(),
        Level::Normal => words::normal(),
        Level::Small => words::small(),
    }
}

fn size_name(size: PartSize) -> String {
    let told = size.bytes().map(short).unwrap_or_default();

    match size {
        PartSize::Whole => words::split_no().to_owned(),
        PartSize::Hundred => told,
        PartSize::Email => words::split_email(told),
        PartSize::Cd => words::split_cd(told),
        PartSize::Fat => words::split_fat(told),
    }
}

fn short(bytes: u64) -> String {
    const MEGABYTE: u64 = 1_000_000;
    const GIGABYTE: u64 = 1_000_000_000;

    let (amount, unit) = if bytes >= GIGABYTE {
        (bytes / GIGABYTE, common::gigabytes())
    } else {
        (bytes / MEGABYTE, common::megabytes())
    };

    format!("{} {unit}", numbers().whole(amount))
}

pub(crate) fn trouble_told(trouble: Trouble) -> &'static str {
    match trouble {
        Trouble::NoName => words::name_needed(),
        Trouble::NameNotAllowed => words::name_not_allowed(),
        Trouble::NameTooLong => words::name_too_long(),
        Trouble::NotRepeated => words::password_not_repeated(),
        Trouble::Differs => words::passwords_differ(),
        Trouble::NothingLeft | Trouble::NothingAdded => words::nothing_left(),
        Trouble::NoPassword => words::password_needed(),
    }
}
