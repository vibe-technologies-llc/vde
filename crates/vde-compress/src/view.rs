use std::{path::Path, rc::Rc};

use vde_core::Picture;
use vde_toolkit::{
    Answer, Answered, Area, Choice, Dialog, Element, Emblem, FieldEnd, Keyword, OnTheFoot, Room,
    SecretTyping, Setting, Text, Tone, Typing,
    sheet::value_of,
    widgets::{Icon, Size},
};
use vde_words::{common, numbers, sized};
use vde_work::{Format, Level, name_of};

use crate::{
    compress::{Compress, Part, PartSize, Said, Trouble},
    words,
};

const SMALL_LINE: f32 = 16.0;
const LINE: f32 = 18.0;
const BETWEEN: f32 = 10.0;

impl Compress {
    pub fn dialog<M: Clone + 'static>(
        &self,
        archive: Option<Picture>,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Dialog<M> {
        const WIDE: f32 = 480.0;
        const AS_TALL_AS_THE_ARCHIVE: f32 = 174.0;

        let title = match self.sources.as_slice() {
            [path] => words::compress_one(name_of(path)),
            several => words::compress_many(several.len() as u64),
        };
        let emblem = archive.map_or(Emblem::Sign(Icon::File), Emblem::Picture);
        let parts = Part::ALL.map(|part| Choice {
            text: part.name().to_owned(),
            tone: Tone::Plain,
            means: says(Said::Turned(part)),
        });

        let place = Part::ALL.iter().position(|part| *part == self.part);
        let shown = match self.part {
            Part::Archive => vec![
                self.named(says),
                Element::gap(BETWEEN),
                Element::Rows(self.rows_of_the_archive(says)),
            ],
            Part::Password if self.format.supports_password() => self.password(says),
            Part::Password => self.no_password(says).into_iter().collect(),
            Part::Files => vec![Element::Rows(self.rows_of_the_files(says))],
        };
        let shown = Area {
            least: AS_TALL_AS_THE_ARCHIVE,
            is_from_the_top: true,
            ..Area::of("part of compressing", Element::stacked(shown))
        };

        let body = Element::stacked(vec![
            Element::asked(emblem, title.clone(), vec![self.counted_files()]),
            Element::gap(BETWEEN),
            Element::Switcher(parts.into(), place),
            Element::gap(14.0),
            Element::tab_of(
                "parts of compressing",
                (place.unwrap_or_default(), self.part.name()),
                shown.into(),
            ),
        ]);

        Dialog {
            title,
            icon: Icon::File,
            view: Answered::asking(
                body,
                vec![
                    Answer::quiet(common::cancel(), says(Said::Closes)),
                    Answer::main(
                        words::compress(),
                        self.trouble().is_none().then(|| says(Said::Starts)),
                    ),
                ],
            )
            .with_aside(Some(OnTheFoot::Said(self.summed_up())))
            .into(),
            wide: WIDE,
            tall: 0.0,
            closed: says(Said::Closes),
        }
    }

    pub fn counted_files(&self) -> String {
        self.counted.as_ref().map_or_else(
            || words::counting().to_owned(),
            |counted| words::files_and_size(counted.files, sized(counted.bytes)),
        )
    }

    fn summed_up(&self) -> String {
        match self.trouble() {
            Some(trouble) => trouble_told(trouble).to_owned(),
            None if self.part == Part::Files => self.counted.as_ref().map_or_else(
                || words::counting().to_owned(),
                |counted| words::files_and_size(counted.kept_files, sized(counted.kept_bytes)),
            ),
            None if self.is_locked() => words::with_password(format_name(self.format)),
            None => words::without_password(format_name(self.format)),
        }
    }

    pub(crate) fn rows_of_the_archive<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
        vec![
            Element::setting(words::format(), self.hint(), self.formats(says), None),
            self.compression(says),
            Element::setting(words::save_to(), "", self.saved_to(says), None),
        ]
    }

    pub(crate) fn rows_of_the_files<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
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
        };

        vec![
            switch(
                words::skip_hidden(),
                &hidden,
                self.skips.hidden,
                says(Said::SkipsHidden),
            ),
            Element::with_room(
                Room {
                    above: 9.0,
                    below: 11.0,
                    ..Room::default()
                },
                Element::stacked(vec![
                    Element::text(words::skip_named()).as_tall(LINE),
                    Element::gap(8.0),
                    self.skipped(says),
                ]),
            ),
            Element::setting(words::split(), words::split_about(), self.sizes(says), None),
            switch(
                words::move_originals(),
                words::move_originals_about(),
                self.bins_the_originals,
                says(Said::BinsTheOriginals),
            ),
        ]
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

    fn formats<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Setting<M> {
        value_of(
            Format::ALL
                .iter()
                .map(|format| (format_name(*format).to_owned(), says(Said::As(*format))))
                .collect(),
            Format::ALL.iter().position(|format| *format == self.format),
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

    fn saved_to<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Setting<M> {
        let folders = self
            .places
            .iter()
            .map(|place| (folder_name(place), says(Said::Into(place.clone()))))
            .chain([(
                words::other_folder().to_owned(),
                says(Said::ChoosesAnotherFolder),
            )])
            .collect();
        let chosen = self.places.iter().position(|place| *place == self.into);

        match value_of(folders, chosen) {
            Setting::Drops { drops, .. } => Setting::Drops {
                text: folder_name(&self.into),
                drops,
            },
            other => other,
        }
    }

    fn compression<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Element<M> {
        let levels = self.format.levels();
        let level = self.level();
        let told = match levels {
            [] => words::compression_none(),
            [_] => words::compression_only_one(),
            _ => "",
        };

        let options = levels
            .iter()
            .map(|level| (level_name(*level).to_owned(), says(Said::Squeezed(*level))))
            .collect();
        let chosen = levels.iter().position(|one| Some(*one) == level);
        let row = |control| Element::setting(words::compression(), told, control, None);

        if levels.len() > 1 {
            row(value_of(options, chosen))
        } else {
            row(Setting::Told(
                level.map(level_name).unwrap_or_default().to_owned(),
            ))
            .off()
        }
    }

    fn password<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Vec<Element<M>> {
        let [first, second] = self.fields_of_the_password(says);

        vec![
            first,
            Element::gap(8.0),
            second,
            Element::gap(BETWEEN),
            Element::Rows(vec![self.hides(says)]),
            Element::gap(BETWEEN),
            small(words::password_forgotten()),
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

    fn sizes<M: Clone + 'static>(
        &self,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) -> Setting<M> {
        value_of(
            PartSize::ALL
                .iter()
                .map(|size| (size_name(*size), says(Said::Splits(*size))))
                .collect(),
            PartSize::ALL.iter().position(|size| *size == self.size),
        )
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
}

pub(crate) fn small<M>(text: impl Into<String>) -> Element<M> {
    toned_small(text, Tone::Faint)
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
