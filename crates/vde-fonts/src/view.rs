mod duplicates;
mod install;
mod letters;
mod list;
mod opened;
mod side;

use std::{cell::RefCell, rc::Rc, sync::Arc};

use vde_core::{FontFile, Rgb};
use vde_faces::{Family, Kind};
use vde_toolkit::{
    Afloat, Area, Drawn, Element, Ground, Room as Padding, Text, Tone, Way, Wide,
    page_head::PageHead,
    render::{Family as RenderFamily, Fonts, Voice},
    widgets::{Icon, Rect, Sample, Shape, SharedText, Size, Sketch, Tint},
};
use vde_words::common;

pub use crate::view::install::dialog as install_dialog;
use crate::{
    app::{FontsApp, Message},
    filter::SidePage,
    kept::Tab,
    words,
};

pub type View = Element<Message>;

pub const TABS: &str = "opened-tabs";
const PAD_WIDE: f32 = 24.0;
const PAD_NARROW: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub is_narrow: bool,
}

impl Room {
    pub const fn pad(self) -> f32 {
        if self.is_narrow { PAD_NARROW } else { PAD_WIDE }
    }
}

#[derive(Clone, Debug)]
pub struct Lettering {
    pub family: Arc<str>,
    pub file: Option<FontFile>,
    pub pixels: f32,
    pub weight: u16,
    pub is_slanted: bool,
    pub axes: Arc<[([u8; 4], f32)]>,
    pub features: Arc<[([u8; 4], u16)]>,
}

impl Lettering {
    pub fn of(family: &Family, pixels: f32) -> Self {
        Self {
            family: Arc::from(family.name.as_str()),
            file: family_file_for_drawing(family),
            pixels,
            weight: 400,
            is_slanted: false,
            axes: Arc::default(),
            features: Arc::default(),
        }
    }

    pub fn write(
        &self,
        text: impl Into<SharedText>,
        rect: Rect,
        (ink, behind): (Rgb, Rgb),
        on: &mut Sketch<'_>,
    ) {
        let outer = on.clip;
        let within = outer.map_or(rect, |clip| clip.shared_with(&rect));

        on.clip_to(Some(within));
        on.shapes.push(Shape::Sample(Box::new(Sample {
            rect,
            text: text.into(),
            family: Arc::clone(&self.family),
            pixels: self.pixels,
            weight: self.weight,
            is_slanted: self.is_slanted,
            axes: Arc::clone(&self.axes),
            features: Arc::clone(&self.features),
            file: self.file.clone(),
            tint: Tint::solid(ink),
            behind,
            centred: false,
        })));
        on.clip_to(outer);
    }

    pub fn write_with_boxes(
        &self,
        pieces: &[SamplePiece],
        rect: Rect,
        (ink, behind): (Rgb, Rgb),
        shaper: &RefCell<Option<Fonts>>,
        on: &mut Sketch<'_>,
    ) {
        let voice = Voice {
            weight: self.weight,
            ..Voice::of(RenderFamily::Named(Arc::clone(&self.family)), self.pixels)
                .slanted_if(self.is_slanted)
                .with_axes(Arc::clone(&self.axes))
                .with_features(Arc::clone(&self.features))
                .from_file(self.file.clone())
        };
        let wide = on.of(self.pixels * 0.5).round();
        let tall = on.of(self.pixels * 0.72).round();
        let aside = on.of(self.pixels * 0.06).round();
        let top = rect.y.round() + ((rect.height - tall) / 2.0).round();

        let mut shaper = shaper.borrow_mut();

        let fonts = shaper.get_or_insert_with(Fonts::default);
        let mut left = rect.x;

        for piece in pieces {
            if left >= rect.right() {
                break;
            }

            match piece {
                SamplePiece::Run(text) => {
                    let room = Rect::new(left, rect.y, rect.right() - left, rect.height);

                    self.write(text.as_str(), room, (ink, behind), on);
                    left += on.of(fonts.line(text, &voice).width);
                }

                SamplePiece::Missing => {
                    let place = Rect::new(left + aside, top, wide, tall);

                    on.border(place, on.wear.warning, on.of(2.0), on.of(1.25));
                    left += wide + aside * 2.0;
                }
            }
        }
    }
}

pub fn window(app: &FontsApp) -> View {
    let is_narrow = app.is_narrow();

    if is_narrow && app.is_unfolded {
        return side::full(app, None);
    }

    let side = if is_narrow {
        side::rail(app)
    } else {
        side::full(app, Some(app.grown(side::SIDE)))
    };
    let room = Room { is_narrow };

    let mut page = if app.own.is_in_front() {
        settings_page(app)
    } else {
        let pages = app.visible_side_pages();
        let page_index = pages
            .iter()
            .position(|page| *page == app.filters.page)
            .unwrap_or(0);
        let inner = match app.filters.page {
            SidePage::Duplicates => duplicates::page(app, room),
            _ => list::page(app, room),
        };

        Element::entry_of("fonts-pages", (page_index, app.filters.page.key()), inner)
    };

    if app.kept.opened.is_some()
        && app.kept.tab == Tab::Letters
        && let Some(hint) = letters::hover_hint(app)
    {
        page = Element::Afloat(Box::new(page), vec![hint]);
    }

    if let Some(undo) = undo_banner(app) {
        page = Element::Afloat(Box::new(page), vec![undo]);
    }

    Element::Several(
        Way::Joined,
        vec![side, Area::of("page-ground", page).into()],
    )
}

pub fn card_of(family: &str) -> String {
    format!("opened-card-{family}")
}

pub fn frame_head(room: Room, head: PageHead<Message>) -> View {
    let extra = if room.is_narrow { 0.0 } else { 8.0 };

    Element::with_room(
        Padding {
            before: extra,
            after: extra,
            above: 4.0,
            below: 2.0,
        },
        head.element(),
    )
}

pub fn in_the_middle(parts: Vec<View>) -> View {
    const ABOVE_THE_MIDDLE: f32 = 40.0;

    let parts = [Element::Spread]
        .into_iter()
        .chain(parts)
        .chain([Element::gap(ABOVE_THE_MIDDLE), Element::Spread])
        .collect();

    Element::scrolled("empty-room", Element::stacked(parts))
}

pub fn page_title(page: SidePage) -> &'static str {
    match page {
        SidePage::All => words::all_fonts(),
        SidePage::InstalledByYou => words::installed_by_you(),
        SidePage::TurnedOff => words::turned_off(),
        SidePage::Duplicates => words::duplicates(),
        SidePage::Kind(kind) => kind.label(),
    }
}

pub fn effective_sample(app: &FontsApp) -> String {
    if app.kept.sample.trim().is_empty() {
        words::default_sample().to_owned()
    } else {
        app.kept.sample.clone()
    }
}

pub fn style_count_label(family: &Family) -> String {
    if family.is_variable {
        words::variable().to_owned()
    } else {
        words::style_count(family.style_count().max(1) as u64)
    }
}

pub fn family_file_for_drawing(family: &Family) -> Option<FontFile> {
    family
        .styles
        .first()
        .filter(|style| style.path.is_file())
        .map(|style| FontFile {
            path: Arc::from(style.path.as_path()),
            index: style.index,
            size: style.file_size,
            modified_sec: style.modified_sec,
        })
}

pub fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::SansSerif => Icon::Letters,
        Kind::Serif => Icon::Font,
        Kind::Monospace => Icon::Code,
        Kind::Display => Icon::Bold,
        Kind::Handwriting => Icon::Pencil,
        Kind::Symbols => Icon::Smiley,
        Kind::Other => Icon::Font,
    }
}

pub fn drawn(tall: f32, draw: impl Fn(Rect, &mut Sketch<'_>) + 'static) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(draw),
    })
}

pub enum SamplePiece {
    Run(String),
    Missing,
}

pub fn split_missing_pieces(family: &Family, text: &str) -> Vec<SamplePiece> {
    let mut pieces = Vec::new();
    let mut run = String::new();

    for ch in text.chars() {
        if !ch.is_whitespace() && !family.codepoints.contains(ch) {
            if !run.is_empty() {
                pieces.push(SamplePiece::Run(std::mem::take(&mut run)));
            }

            pieces.push(SamplePiece::Missing);
        } else {
            run.push(ch);
        }
    }

    if !run.is_empty() {
        pieces.push(SamplePiece::Run(run));
    }

    pieces
}

fn undo_banner(app: &FontsApp) -> Option<Afloat<Message>> {
    let undo = app.undo_trash.as_ref()?;
    let label = words::removed_notice(undo.family.clone());

    let inner = Element::from(Area {
        key: "undo-trash-bar".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Snug,
        least: 32.0,
        around: (8.0, 2.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(Message::DismissUndo),
        menu: None,
        told: None,
        inner: Element::apart(
            10,
            vec![
                Element::Text(Text {
                    text: label,
                    size: Size::Plain,
                    tone: Tone::Plain,
                    is_bold: false,
                }),
                Element::button(common::undo(), Message::UndoTrash),
            ],
        ),
    });

    Some(Afloat {
        inner,
        place: Rc::new(|over, size, measure| {
            let x = over.x + (over.width - size.0) / 2.0;
            let y = over.bottom() - size.1 - measure.of(14.0);

            (x, y)
        }),
    })
}

fn settings_page(app: &FontsApp) -> View {
    app.own.page(|rows| {
        let text = vec![rows.font(), rows.text_size()];

        rows.sheet.card(words::text_heading(), None, text);
    })
}
