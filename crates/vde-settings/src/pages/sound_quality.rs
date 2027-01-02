use std::{collections::BTreeSet, path::Path, rc::Rc};

use vde_config::{Codec, Depth, DeviceSound, ProgramSound, Resampling, Settings, Sound};
use vde_connections::sound;
use vde_programs::Entry as Program;
use vde_status::{Jack, Shape, Sounding, Tuned, Tuner, Way, Wireless, is_called};
use vde_toolkit::{
    Area, Drops, Element, Menus, Offer, Offers, Post, Setting, Tone,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};
use vde_words::numbers;

use crate::{
    Message, SettingsApp,
    sheet::{Change, Row, Sheet},
    words,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfolded {
    Device(String),
    Peer(String),
    Player(u32),
    Program(String),
}

#[derive(Default)]
pub struct Quality {
    is_deeper: bool,
    tuner: Option<Tuner>,
    tuned: Option<Tuned>,
    unfolded: Option<Unfolded>,
}

#[derive(Clone)]
struct Apart {
    id: String,
    heard_as: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Deeper(bool),
    Unfold(Option<Unfolded>),
    Add { id: String, heard_as: Vec<String> },
    Heard(Option<Tuned>),
}

impl From<Asked> for Message {
    fn from(asked: Asked) -> Self {
        Self::Quality(asked)
    }
}

impl Asked {
    pub const fn goes_deeper(&self) -> bool {
        matches!(self, Self::Deeper(true))
    }
}

impl Quality {
    pub fn take(&mut self, asked: Asked, post: &Post<Message>) -> Option<Change> {
        match asked {
            Asked::Deeper(is_deeper) => {
                self.is_deeper = is_deeper;
                self.unfolded = None;

                if is_deeper {
                    self.watch(post);
                }
            }

            Asked::Unfold(unfolded) => {
                if unfolded.is_some() {
                    self.watch(post);
                }

                self.unfolded = unfolded;
            }

            Asked::Add { id, heard_as } => {
                self.unfolded = Some(Unfolded::Program(id.clone()));

                return Some(Change::by(move |settings| {
                    apart(settings, &id).heard_as.clone_from(&heard_as);
                }));
            }

            Asked::Heard(tuned) => {
                if self.tuner.is_some() {
                    self.tuned = tuned;
                }
            }
        }

        None
    }

    fn watch(&mut self, post: &Post<Message>) {
        if self.tuner.is_some() {
            return;
        }

        let post = post.clone();
        let watched =
            Tuner::watching(move |tuned| post.send(Message::Quality(Asked::Heard(tuned))));

        self.tuner = watched
            .inspect_err(|error| eprintln!("vde-settings: sound is not watched: {error}"))
            .ok();
    }

    pub const fn is_deeper(&self) -> bool {
        self.is_deeper
    }

    pub fn goes_back(&self) -> Option<Message> {
        if self.is_deeper {
            return Some(Asked::Deeper(false).into());
        }

        self.unfolded.is_some().then(|| Asked::Unfold(None).into())
    }

    pub const fn depth(&self) -> &'static str {
        if self.is_deeper { "audio quality" } else { "" }
    }

    pub const fn tuned(&self) -> Option<&Tuned> {
        self.tuned.as_ref()
    }

    pub fn is_unfolded(&self, what: &Unfolded) -> bool {
        self.unfolded.as_ref() == Some(what)
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    #[cfg(test)]
    pub fn showing(tuned: Tuned, is_deeper: bool, unfolded: Option<Unfolded>) -> Self {
        Self {
            is_deeper,
            tuner: None,
            tuned: Some(tuned),
            unfolded,
        }
    }
}

impl Apart {
    fn within<'a>(&self, settings: &'a mut Settings) -> &'a mut ProgramSound {
        settings
            .sound
            .programs
            .entry(self.id.clone())
            .or_insert_with(|| ProgramSound {
                heard_as: self.heard_as.clone(),
                ..ProgramSound::default()
            })
    }
}

pub fn head() -> Element<Message> {
    in_a_card::back_head(
        Asked::Deeper(false).into(),
        words::network_back(),
        words::quality_for_all(),
        None,
    )
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let Some(tuned) = &app.quality.tuned else {
        let waiting = Element::toned(words::quality_waiting(), Tone::Faint);

        sheet.free("", waiting);
        return;
    };

    for_all_sound(sheet, &app.settings, tuned);
    for_the_cards(sheet, app);
    for_programs(sheet, app, tuned);
}

fn for_the_cards(sheet: &mut Sheet, app: &SettingsApp) {
    let cards = app.connections.sound().map(|sound| &sound.cards);
    let rows: Vec<Row> = cards
        .into_iter()
        .flatten()
        .filter(|card| card.ways.len() > 1)
        .map(|card| {
            let index = card.index;
            let chosen = drop_of_ways(&card.ways, move |way| sound::Asked::Set(index, way));

            Row::of(
                &card.name,
                "",
                Element::setting(&card.name, "", chosen, None),
            )
        })
        .collect();

    if !rows.is_empty() {
        sheet.card(words::sound_cards(), None, in_rows("card", rows));
    }
}

pub fn drop_of_ways(
    ways: &[Way],
    asked: impl Fn(String) -> sound::Asked + 'static,
) -> Setting<Message> {
    let text = ways
        .iter()
        .find(|way| way.is_taken)
        .map_or_else(String::new, |way| way.name.clone());
    let ways = ways.to_vec();

    let menu: Menus<Message> = Rc::new(move || {
        let entry = |way: &Way| Entry {
            means: Message::Sound(asked(way.id.clone())),
            icon: if way.is_taken {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: way.name.clone(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        vec![ways.iter().map(entry).collect()]
    });

    Setting::Drops {
        text,
        drops: Drops::Menu(menu),
    }
}

fn in_rows(of: &str, rows: Vec<Row>) -> Vec<Row> {
    rows.into_iter()
        .enumerate()
        .map(|(place, row)| Row {
            element: Element::from(Area {
                least: CardRow::<Message>::TWO_LINES,
                ..Area::of(format!("{of} {place}"), in_a_card::setting(row.element))
            }),
            ..row
        })
        .collect()
}

fn for_all_sound(sheet: &mut Sheet, settings: &Settings, tuned: &Tuned) {
    let buffer = settings.sound.buffer;
    let crackles = buffer_about(buffer, words::quality_buffer_about());

    let rows = vec![
        rates_row(&settings.sound, tuned),
        sheet.drops(
            words::quality_resampling(),
            words::quality_resampling_about(),
            resampling_options(),
            |settings| &mut settings.sound.resampling,
        ),
        sheet.drops(
            words::quality_buffer(),
            crackles,
            buffer_options(tuned.rate),
            |settings| &mut settings.sound.buffer,
        ),
    ];

    sheet.card("", None, in_rows("for all", rows));
}

fn rates_row(sound: &Sound, tuned: &Tuned) -> Row {
    let chosen = if sound.rates.is_empty() {
        &tuned.usual_rates
    } else {
        &sound.rates
    };
    let offered: BTreeSet<u32> = tuned.rates.iter().chain(&sound.rates).copied().collect();
    let about = if offered.is_empty() {
        words::quality_no_rates()
    } else {
        words::quality_rates_about()
    };

    let options = offered
        .into_iter()
        .map(|rate| {
            let is_chosen = chosen.contains(&rate);
            let next = toggled(chosen, rate);
            let kept = next.unwrap_or_else(|| sound.rates.clone());
            let means = Change::by(move |settings| settings.sound.rates.clone_from(&kept));

            (in_thousands(rate), is_chosen, means.into())
        })
        .collect();
    let undo = (!sound.rates.is_empty())
        .then(|| Change::by(|settings| settings.sound.rates.clear()).into());

    Row::of(
        words::quality_rates(),
        about,
        Element::setting(
            words::quality_rates(),
            about,
            Setting::Several { options },
            undo,
        ),
    )
}

fn toggled(chosen: &[u32], rate: u32) -> Option<Vec<u32>> {
    let mut next = chosen.to_vec();

    if !chosen.contains(&rate) {
        next.push(rate);
        next.sort_unstable();
    } else if chosen.len() > 1 {
        next.retain(|kept| *kept != rate);
    } else {
        return None;
    }

    Some(next)
}

pub fn rows_of_a_jack(sheet: &mut Sheet, settings: &Settings, jack: &Jack) -> Vec<Row> {
    let chosen = chosen_for(settings, &jack.name);
    let mut rows = Vec::new();

    if !jack.depths.is_empty() {
        let mut depths = jack.depths.clone();

        depths.extend(chosen.bits.filter(|bits| !jack.depths.contains(bits)));

        let options = std::iter::once((words::quality_as_usual().to_owned(), None))
            .chain(
                depths
                    .into_iter()
                    .map(|depth| (name_of_a_depth(depth).to_owned(), Some(depth))),
            )
            .collect();
        let name = jack.name.clone();

        rows.push(
            sheet.drops(words::quality_bits(), "", options, move |settings| {
                &mut settings.sound.devices.entry(name.clone()).or_default().bits
            }),
        );
    }

    if !jack.rates.is_empty() {
        let name = jack.name.clone();

        rows.push(sheet.drops(
            words::quality_rate(),
            "",
            rate_options(&jack.rates, chosen.rate),
            move |settings| &mut settings.sound.devices.entry(name.clone()).or_default().rate,
        ));
    }

    rows
}

pub fn told_of_a_jack(settings: &Settings, jack: &Jack) -> Option<String> {
    let chosen = chosen_for(settings, &jack.name);
    let now = jack.now?;
    let told = told(now);

    let waits = chosen.rate.is_some_and(|rate| rate != now.rate)
        || chosen.bits.is_some_and(|bits| now.depth != Some(bits));

    Some(if waits {
        words::quality_now_and_waits(told)
    } else {
        words::quality_now(told)
    })
}

fn chosen_for(settings: &Settings, device: &str) -> DeviceSound {
    settings
        .sound
        .devices
        .get(device)
        .copied()
        .unwrap_or_default()
}

pub fn row_of_the_codec(sheet: &mut Sheet, settings: &Settings, device: &Wireless) -> Row {
    let chosen = chosen_for(settings, &device.name).codec;
    let not_offered = chosen.filter(|chosen| !device.codecs.contains(chosen));

    let as_usual = device.usual.map_or_else(
        || words::quality_as_usual().to_owned(),
        |codec| words::quality_as_usual_codec(name_of_a_codec(codec)),
    );

    let options = std::iter::once((as_usual, None))
        .chain(
            device
                .codecs
                .iter()
                .copied()
                .chain(not_offered)
                .map(|codec| (name_of_a_codec(codec).to_owned(), Some(codec))),
        )
        .collect();
    let name = device.name.clone();

    sheet.drops(words::quality_codec(), "", options, move |settings| {
        &mut settings
            .sound
            .devices
            .entry(name.clone())
            .or_default()
            .codec
    })
}

pub fn told_of_the_codec(device: &Wireless) -> String {
    device.now.map_or_else(
        || words::quality_codec_about().to_owned(),
        |now| words::quality_codec_now(name_of_a_codec(now)),
    )
}

const fn name_of_a_codec(codec: Codec) -> &'static str {
    match codec {
        Codec::Sbc => "SBC",
        Codec::SbcXq => "SBC XQ",
        Codec::Mpeg => "MPEG",
        Codec::Aac => "AAC",
        Codec::AacEld => "AAC ELD",
        Codec::Aptx => "aptX",
        Codec::AptxHd => "aptX HD",
        Codec::Ldac => "LDAC",
        Codec::AptxLl => "aptX LL",
        Codec::AptxLlDuplex => "aptX LL Duplex",
        Codec::Faststream => "FastStream",
        Codec::FaststreamDuplex => "FastStream Duplex",
        Codec::Lc3plusHr => "LC3plus HR",
        Codec::Opus05 => "Opus 05",
        Codec::Opus0551 => "Opus 05 5.1",
        Codec::Opus0571 => "Opus 05 7.1",
        Codec::Opus05Duplex => "Opus 05 Duplex",
        Codec::Opus05Pro => "Opus 05 Pro",
        Codec::OpusG => "Opus G",
        Codec::Cvsd => "CVSD",
        Codec::Msbc => "mSBC",
        Codec::Lc3Swb => "LC3-SWB",
        Codec::Lc3A127 => "LC3-A127",
        Codec::Lc3 => "LC3",
        Codec::G722 => "G.722",
    }
}

fn for_programs(sheet: &mut Sheet, app: &SettingsApp, tuned: &Tuned) {
    let installed = &app.shortcuts.programs;
    let sound = &app.settings.sound;
    let mut rows = Vec::new();

    for (id, program) in &sound.programs {
        rows.extend(rows_of_a_program(sheet, app, tuned, (id, program)));
    }

    let mut shown = BTreeSet::new();
    let mut others: Vec<&Sounding> = tuned
        .sounding
        .iter()
        .filter(|sounding| {
            !sound
                .programs
                .iter()
                .any(|(id, program)| is_called(id, program, &sounding.called))
        })
        .collect();

    others.sort_by_key(|sounding| sounding.is_recording);

    for sounding in others {
        let entry = entry_of(installed, &sounding.called);
        let name = entry.map_or(sounding.program.as_str(), |entry| entry.name.as_str());

        if !shown.insert(name.to_owned()) {
            continue;
        }

        let about = line_of(sounding);
        let control = entry.map_or_else(
            || Setting::Told(String::new()),
            |entry| Setting::Press {
                text: words::quality_set_apart().to_owned(),
                means: Some(added(entry, &sounding.called)),
            },
        );

        rows.push(Row::of(
            name,
            &about,
            app.faces
                .beside(entry, Element::setting(name, &about, control, None)),
        ));
    }

    rows.push(row_to_add(app));
    sheet.card(words::quality_programs(), None, in_rows("app", rows));
}

fn rows_of_a_program(
    sheet: &mut Sheet,
    app: &SettingsApp,
    tuned: &Tuned,
    (id, program): (&String, &ProgramSound),
) -> Vec<Row> {
    let entry = app.shortcuts.programs.iter().find(|entry| entry.id == *id);
    let name = entry.map_or(id.as_str(), |entry| entry.name.as_str());
    let about = tuned
        .sounding
        .iter()
        .filter(|sounding| is_called(id, program, &sounding.called))
        .min_by_key(|sounding| (sounding.now.is_none(), sounding.is_recording))
        .map_or_else(|| words::quality_program_quiet().to_owned(), line_of);
    let itself = Unfolded::Program(id.clone());
    let is_unfolded = app.quality.is_unfolded(&itself);

    let control = Setting::Folds {
        is_open: is_unfolded,
        turned: Asked::Unfold((!is_unfolded).then_some(itself)).into(),
    };

    let head = app
        .faces
        .beside(entry, Element::setting(name, &about, control, None));
    let head = Row::of(name, &about, head);

    if !is_unfolded {
        return vec![head];
    }

    let removed = id.clone();
    let remove = Change::by(move |settings| {
        settings.sound.programs.remove(&removed);
    });
    let remove = Element::setting(
        "",
        "",
        Setting::Press {
            text: words::quality_remove().to_owned(),
            means: Some(remove.into()),
        },
        None,
    );
    let crackles = buffer_about(program.buffer, words::quality_program_buffer_about());
    let of_the_program = rows_of_its_quality(sheet, tuned, (id, &[]), program, crackles);

    [head]
        .into_iter()
        .chain(of_the_program)
        .chain([Row::of("", "", remove)])
        .collect()
}

pub fn rows_of_its_quality(
    sheet: &mut Sheet,
    tuned: &Tuned,
    (id, heard_as): (&str, &[String]),
    program: &ProgramSound,
    buffer_about: &str,
) -> [Row; 3] {
    let itself = Apart {
        id: id.to_owned(),
        heard_as: heard_as.to_vec(),
    };
    let (of_rate, of_resampling) = (itself.clone(), itself.clone());

    [
        sheet.drops(
            words::quality_program_rate(),
            "",
            rate_options(&tuned.rates, program.rate),
            move |settings| &mut of_rate.within(settings).rate,
        ),
        sheet.drops(
            words::quality_resampling(),
            "",
            resampling_options(),
            move |settings| &mut of_resampling.within(settings).resampling,
        ),
        sheet.drops(
            words::quality_program_buffer(),
            buffer_about,
            buffer_options(tuned.rate),
            move |settings| &mut itself.within(settings).buffer,
        ),
    ]
}

fn row_to_add(app: &SettingsApp) -> Row {
    let all = app
        .shortcuts
        .programs
        .iter()
        .filter(|entry| !app.settings.sound.programs.contains_key(&entry.id))
        .map(|entry| Offer {
            text: entry.name.clone(),
            picture: app.faces.of(Some(entry)),
            means: added(entry, &[]),
        })
        .collect();
    let offers = Offers {
        all,
        chosen: None,
        unless_chosen: words::quality_choose_a_program().to_owned(),
    };

    Row::of(
        words::quality_add_a_program(),
        "",
        Element::setting(
            words::quality_add_a_program(),
            "",
            Setting::Offers(offers),
            None,
        ),
    )
}

fn apart<'a>(settings: &'a mut Settings, id: &str) -> &'a mut ProgramSound {
    settings.sound.programs.entry(id.to_owned()).or_default()
}

fn added(entry: &Program, called: &[String]) -> Message {
    Asked::Add {
        id: entry.id.clone(),
        heard_as: heard_as(entry, called),
    }
    .into()
}

pub fn heard_as(entry: &Program, called: &[String]) -> Vec<String> {
    const OF_MANY_PROGRAMS: [&str; 11] = [
        "bash",
        "electron",
        "env",
        "flatpak",
        "gtk-launch",
        "java",
        "python",
        "python3",
        "sh",
        "snap",
        "wine",
    ];

    let in_a_sandbox = entry
        .command
        .split_whitespace()
        .find_map(|word| word.strip_prefix("--command="));
    let command = entry
        .command
        .split_whitespace()
        .map(|word| word.trim_matches('"'))
        .find(|word| !word.contains('=') && *word != "env")
        .and_then(|word| Path::new(word).file_name())
        .and_then(|word| word.to_str());
    let mut heard_as: Vec<String> = Vec::new();

    let own = Some(entry.name.as_str());

    for name in [entry.window.as_deref(), in_a_sandbox, command, own]
        .into_iter()
        .flatten()
        .chain(called.iter().map(String::as_str))
    {
        let is_known = heard_as
            .iter()
            .any(|known| known.eq_ignore_ascii_case(name));

        if !name.is_empty() && !is_known && !OF_MANY_PROGRAMS.contains(&name) {
            heard_as.push(name.to_owned());
        }
    }

    heard_as
}

pub fn entry_of<'a>(installed: &'a [Program], called: &[String]) -> Option<&'a Program> {
    let by_its_id = installed.iter().find(|entry| {
        called
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&entry.id))
    });

    by_its_id.or_else(|| {
        installed.iter().find(|entry| {
            let program = ProgramSound {
                heard_as: heard_as(entry, &[]),
                ..ProgramSound::default()
            };

            is_called(&entry.id, &program, called)
        })
    })
}

pub fn line_of(sounding: &Sounding) -> String {
    let Some(now) = sounding.now else {
        return words::quality_program_quiet().to_owned();
    };
    let form = told(now);

    match (sounding.is_recording, sounding.played_at) {
        (false, Some(rate)) if rate != now.rate => {
            words::quality_plays_resampled(form, kilohertz(rate))
        }

        (false, Some(_)) => words::quality_plays_as_it_is(form),
        (false, None) => form,

        (true, Some(rate)) if rate != now.rate => {
            words::quality_records_resampled(form, kilohertz(rate))
        }

        (true, Some(_)) => words::quality_records_as_it_is(form),
        (true, None) => words::quality_records(form),
    }
}

fn told(shape: Shape) -> String {
    let rate = kilohertz(shape.rate);

    match shape.depth {
        Some(depth) => words::quality_form(name_of_a_depth(depth), rate),
        None => rate,
    }
}

fn in_thousands(rate: u32) -> String {
    numbers().shortest(f64::from(rate) / 1000.0, 1)
}

fn kilohertz(rate: u32) -> String {
    words::kilohertz(in_thousands(rate))
}

fn name_of_a_depth(depth: Depth) -> &'static str {
    match depth {
        Depth::Sixteen => words::quality_bits_16(),
        Depth::TwentyFour => words::quality_bits_24(),
        Depth::ThirtyTwo => words::quality_bits_32(),
        Depth::Float => words::quality_bits_float(),
    }
}

fn rate_options(offered: &[u32], chosen: Option<u32>) -> Vec<(String, Option<u32>)> {
    let not_offered = chosen.filter(|chosen| !offered.contains(chosen));

    std::iter::once((words::quality_as_usual().to_owned(), None))
        .chain(
            offered
                .iter()
                .copied()
                .chain(not_offered)
                .map(|rate| (kilohertz(rate), Some(rate))),
        )
        .collect()
}

fn resampling_options() -> Vec<(String, Option<Resampling>)> {
    [
        (words::quality_as_usual(), None),
        (words::quality_light(), Some(Resampling::Light)),
        (words::quality_fine(), Some(Resampling::Fine)),
        (words::quality_best(), Some(Resampling::Best)),
    ]
    .map(|(name, resampling)| (name.to_owned(), resampling))
    .into()
}

fn buffer_options(rate: u32) -> Vec<(String, Option<u32>)> {
    let lengths = Sound::BUFFERS
        .into_iter()
        .map(|samples| (name_of_a_buffer(samples, rate), Some(samples)));

    std::iter::once((words::quality_as_usual().to_owned(), None))
        .chain(lengths)
        .collect()
}

fn name_of_a_buffer(samples: u32, rate: u32) -> String {
    const WHOLE_FROM: f64 = 10.0;

    let time = f64::from(samples) * 1000.0 / f64::from(rate.max(1));
    let places = usize::from(time < WHOLE_FROM);

    let time = numbers().decimal(time, places);

    match samples {
        ..=64 => words::quality_buffer_shortest(time),
        65..=128 => words::quality_buffer_very_short(time),
        129..=256 => words::quality_buffer_short(time),
        257..=512 => words::quality_buffer_middle(time),
        513..=1024 => words::quality_buffer_long(time),
        _ => words::quality_buffer_very_long(time),
    }
}

fn buffer_about(buffer: Option<u32>, otherwise: &'static str) -> &'static str {
    const LONG_ENOUGH: u32 = 256;

    if buffer.is_some_and(|samples| samples < LONG_ENOUGH) {
        words::quality_buffer_crackles_about()
    } else {
        otherwise
    }
}

#[cfg(test)]
mod tests {
    use vde_config::{Codec, Depth, DeviceSound, ProgramSound, Settings};
    use vde_programs::{Entry, Group, Kind};
    use vde_status::{Jack, Shape, Sounding, Tuned, Wireless};
    use vde_toolkit::{App, Desk, Drops, Element, Setting};

    use super::{
        Asked, Quality, fill, heard_as, rates_row, row_of_the_codec, rows_of_a_jack, toggled,
        told_of_a_jack, told_of_the_codec,
    };
    use crate::{
        Message, SettingsApp,
        sheet::{Body, Row, Sheet},
    };

    fn entry(id: &str, name: &str, command: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            name: name.to_owned(),
            about: String::new(),
            kind: Kind::Other,
            group: Group::default(),
            icon: None,
            window: None,
            command: command.to_owned(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            opens: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn open(settings: Settings, tuned: Tuned) -> SettingsApp {
        let mut app = SettingsApp {
            settings,
            quality: Quality::showing(tuned, true, None),
            ..SettingsApp::default()
        };

        app.shortcuts.programs = vec![entry("org.example.Music", "Music", "music-player %U")];
        app
    }

    fn rows(app: &SettingsApp) -> Vec<(String, Vec<Row>)> {
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, app);
        sheet
            .groups
            .into_iter()
            .map(|group| match group.body {
                Body::Rows(rows) => (group.name, rows),
                Body::Free(_) => panic!("every setting is a row that search finds"),
            })
            .collect()
    }

    fn several(row: &Row) -> Vec<(String, bool, Message)> {
        let Element::Setting {
            control: Setting::Several { options },
            ..
        } = &row.element
        else {
            panic!("rates are chosen several at once");
        };

        options.clone()
    }

    fn heard() -> Tuned {
        Tuned {
            rate: 48_000,
            usual_rates: vec![48_000],
            rates: vec![44_100, 48_000, 96_000],
            jacks: vec![Jack {
                name: "speakers".to_owned(),
                title: "Speakers".to_owned(),
                is_input: false,
                depths: vec![Depth::Sixteen, Depth::TwentyFour],
                rates: vec![44_100, 48_000],
                now: Some(Shape {
                    depth: Some(Depth::ThirtyTwo),
                    rate: 48_000,
                }),
            }],
            wireless: Vec::new(),
            sounding: vec![Sounding {
                id: 9,
                program: "music-player".to_owned(),
                called: vec!["music-player".to_owned()],
                now: Some(Shape {
                    depth: Some(Depth::Sixteen),
                    rate: 44_100,
                }),
                played_at: Some(48_000),
                is_recording: false,
            }],
        }
    }

    #[test]
    fn what_is_set_for_all_devices_stands_first_and_then_every_app() {
        let app = open(Settings::default(), heard());
        let groups = rows(&app);
        let names: Vec<&str> = groups.iter().map(|(name, _)| name.as_str()).collect();

        assert_eq!(names, ["", "App settings"]);

        let playing = &groups[1].1[0];

        assert_eq!(
            (playing.name.as_str(), playing.about.as_str()),
            ("Music", "16-bit, 44.1 kHz, resampled to 48 kHz")
        );
    }

    #[test]
    fn a_bluetooth_device_shows_the_codecs_it_offers_and_the_one_that_was_chosen() {
        let mut tuned = heard();

        tuned.wireless = vec![Wireless {
            name: "bluez_card.00".to_owned(),
            title: "Headphones".to_owned(),
            codecs: vec![Codec::Sbc, Codec::Ldac],
            usual: None,
            now: Some(Codec::Sbc),
        }];

        let mut settings = Settings::default();

        let chosen = DeviceSound {
            codec: Some(Codec::Aac),
            ..DeviceSound::default()
        };

        settings
            .sound
            .devices
            .insert("bluez_card.00".to_owned(), chosen);

        let app = open(settings, tuned.clone());
        let mut sheet = Sheet::of(&app.settings);

        let row = row_of_the_codec(&mut sheet, &app.settings, &tuned.wireless[0]);

        assert_eq!(row.name, "Codec");
        assert_eq!(
            told_of_the_codec(&tuned.wireless[0]),
            "Currently SBC. Changing it interrupts the sound briefly."
        );

        let Element::Setting {
            control:
                Setting::Drops {
                    text,
                    drops: Drops::Menu(menu),
                },
            ..
        } = &row.element
        else {
            panic!("a codec is chosen from a list");
        };

        let entries = menu().concat();
        let shown: Vec<&str> = entries.iter().map(|entry| entry.text.as_str()).collect();

        assert_eq!(text, "AAC");
        assert_eq!(shown, ["Default", "SBC", "LDAC", "AAC"]);

        let Message::Change(change) = &entries[2].means else {
            panic!("choosing a codec changes the settings");
        };
        let mut settings = app.settings.clone();

        change.make(&mut settings);

        assert_eq!(
            settings.sound.devices["bluez_card.00"].codec,
            Some(Codec::Ldac)
        );
    }

    #[test]
    fn a_device_says_in_what_form_it_plays_and_that_a_change_waits_until_it_is_idle() {
        let mut settings = Settings::default();
        let tuned = heard();
        let jack = &tuned.jacks[0];

        assert_eq!(
            told_of_a_jack(&settings, jack).as_deref(),
            Some("Currently 32-bit, 48 kHz")
        );

        settings.sound.devices.insert(
            jack.name.clone(),
            DeviceSound {
                bits: Some(Depth::Sixteen),
                ..DeviceSound::default()
            },
        );

        assert_eq!(
            told_of_a_jack(&settings, jack).as_deref(),
            Some("Currently 32-bit, 48 kHz. Changes take effect once the device is idle.")
        );

        let mut sheet = Sheet::of(&settings);

        let names: Vec<String> = rows_of_a_jack(&mut sheet, &settings, jack)
            .into_iter()
            .map(|row| row.name)
            .collect();

        assert_eq!(names, ["Bit depth", "Sample rate"]);
    }

    #[test]
    fn rates_are_chosen_several_at_once_and_one_always_stays() {
        assert_eq!(toggled(&[48_000], 44_100), Some(vec![44_100, 48_000]));
        assert_eq!(toggled(&[44_100, 48_000], 48_000), Some(vec![44_100]));
        assert_eq!(toggled(&[48_000], 48_000), None);

        let app = open(Settings::default(), heard());
        let options = several(&rates_row(&app.settings.sound, &heard()));
        let shown: Vec<(&str, bool)> = options
            .iter()
            .map(|(name, is_chosen, _)| (name.as_str(), *is_chosen))
            .collect();

        assert_eq!(shown, [("44.1", false), ("48", true), ("96", false)]);

        let mut settings = app.settings.clone();

        for (_, _, means) in [&options[0], &options[1]] {
            let Message::Change(change) = means else {
                panic!("choosing a rate changes the settings");
            };

            change.make(&mut settings);
        }

        assert_eq!(settings.sound.rates, Vec::<u32>::new());

        let Message::Change(change) = &options[0].2 else {
            panic!("choosing a rate changes the settings");
        };

        change.make(&mut settings);

        assert_eq!(settings.sound.rates, [44_100, 48_000]);
    }

    #[test]
    fn a_program_set_apart_keeps_its_row_while_it_is_quiet() {
        let mut settings = Settings::default();

        settings
            .sound
            .programs
            .insert("org.example.Music".to_owned(), ProgramSound::default());

        let mut tuned = heard();

        tuned.sounding.clear();

        let app = open(settings, tuned);
        let groups = rows(&app);
        let program = &groups[1].1[0];

        assert_eq!(
            (program.name.as_str(), program.about.as_str()),
            ("Music", "Not playing or recording")
        );
    }

    #[test]
    fn a_program_that_records_is_told_so_and_one_that_also_plays_has_one_row() {
        let mut tuned = heard();

        let playing = tuned.sounding[0].clone();
        let recording = Sounding {
            id: 10,
            is_recording: true,
            ..playing.clone()
        };

        tuned.sounding = vec![recording.clone()];

        let app = open(Settings::default(), tuned.clone());

        assert_eq!(
            rows(&app)[1].1[0].about,
            "Recording at 16-bit, 44.1 kHz, resampled from 48 kHz"
        );

        tuned.sounding = vec![recording, playing];

        let mut set_apart = Settings::default();

        set_apart.sound.programs.insert(
            "org.example.Music".to_owned(),
            ProgramSound {
                heard_as: vec!["music-player".to_owned()],
                ..ProgramSound::default()
            },
        );

        for settings in [Settings::default(), set_apart] {
            let app = open(settings, tuned.clone());
            let programs = &rows(&app)[1].1;

            assert_eq!(programs.len(), 2);
            assert_eq!(programs[0].about, "16-bit, 44.1 kHz, resampled to 48 kHz");
        }
    }

    #[test]
    fn a_program_that_is_added_is_written_down_and_shows_what_can_be_chosen_for_it() {
        let mut app = open(Settings::default(), heard());
        let mut desk = Desk::default();
        let added = Asked::Add {
            id: "org.example.Music".to_owned(),
            heard_as: vec!["music-player".to_owned()],
        };

        app.update(added.into(), &mut desk);

        assert_eq!(
            app.settings.sound.programs["org.example.Music"].heard_as,
            ["music-player"]
        );

        let groups = rows(&app);
        let names: Vec<&str> = groups[1].1.iter().map(|row| row.name.as_str()).collect();

        assert_eq!(
            names,
            [
                "Music",
                "Sample rate",
                "Resampling quality",
                "Buffer size",
                "",
                "Add app"
            ]
        );
    }

    #[test]
    fn a_program_is_heard_as_its_window_its_command_and_its_name_but_never_as_a_launcher() {
        let player = entry(
            "org.example.Music",
            "Music",
            "env A=1 /usr/bin/music-player %U",
        );
        let launched = entry(
            "com.example.Other",
            "Other",
            "flatpak run --command=other-bin com.example.Other",
        );

        assert_eq!(
            heard_as(&player, &["music".to_owned(), "python3".to_owned()]),
            ["music-player", "Music"]
        );
        assert_eq!(heard_as(&launched, &[]), ["other-bin", "Other"]);
    }
}
