use std::{borrow::Cow, sync::Arc};

use vde_core::{Picture, Rgb, is_read_leftward};
use vde_widgets::{
    Along, Coming, Entrance, Glider, GrowsFrom, Icon, Ink, Measure, Moving, Rect, Size, TextField,
    Tint, Touch, Wear, Wrapping, contrast, draw_field, mixed, named,
};
use vde_words::{common, numbers};

use super::{Deed, Field, MOST_LINES, OVER_THE_MAIN_ONE, Pen, Typed};
use crate::{
    element::{Element, Way},
    heard::Label,
    news::{Act, Caption, Cut, Level, Lies, News, Pile, Weight},
    words,
};

pub const CARD_WIDE: f32 = 344.0;
pub const LEVEL_WIDE: f32 = 248.0;

const LEVEL_TALL: f32 = 60.0;
const LEVEL_TALL_ALONE: f32 = 44.0;
const WAITING_TALL: f32 = 30.0;
const CAPTION_CARD: f32 = 36.0;
const CAPTION_BARE: f32 = 30.0;
const BETWEEN_CARDS: f32 = 8.0;
const CORNER: f32 = 12.0;
const INNER_CORNER: f32 = 7.0;
const BUTTON_CORNER: f32 = 7.0;
const SMALL_CORNER: f32 = 6.0;
const TITLE_LINE: f32 = 18.0;
const BODY_LINE: f32 = 18.0;
const SMALL_LINE: f32 = 17.0;
const BUTTON: f32 = 28.0;
const BETWEEN_BUTTONS: f32 = 8.0;
const CLOSE: f32 = 24.0;
const FIELD: f32 = 34.0;
const LEAD: f32 = 32.0;
const AFTER_THE_LEAD: f32 = 12.0;
const TEXT_OF_WHAT_WAS_MISSED: f32 = 40.0;
const SHARE: f32 = 3.0;
const TRACK: f32 = 4.0;
const SHOWN_WHOLE: usize = 3;
const EDGE: f32 = 7.0;
const EMPTY: f32 = 113.0;
const LIFTED_AWAY: f32 = 0.3;

#[derive(Clone, Copy)]
struct Paper {
    card: Rgb,
    raised: Rgb,
    edge: Rgb,
    line: Rgb,
    hover: Rgb,
    lifted: Rgb,
    field: Rgb,
    soft: Rgb,
    dark: bool,
}

struct Written {
    lines: Arc<[String]>,
    most: usize,
}

struct Laid {
    lead: Option<Rect>,
    words: Rect,
    title: Written,
    body: Written,
    view: Option<Rect>,
    track: Option<Rect>,
    link: Option<Rect>,
    reply: Option<Rect>,
    acts: Vec<Rect>,
    tall: f32,
}

#[derive(Clone, Copy)]
struct Facing {
    card: Rect,
    is_mirrored: bool,
}

impl Paper {
    fn of(wear: &Wear) -> Self {
        const BLACK: Rgb = Rgb::new(0, 0, 0);
        const WHITE: Rgb = Rgb::new(255, 255, 255);

        let tone = |share| mixed(wear.ground, wear.text, share);
        let dark = contrast(WHITE, wear.ground) > contrast(BLACK, wear.ground);

        if dark {
            Self {
                card: wear.bar,
                raised: tone(0.08),
                edge: tone(0.155),
                line: tone(0.13),
                hover: tone(0.095),
                lifted: tone(0.14),
                field: tone(0.08),
                soft: tone(0.85),
                dark,
            }
        } else {
            Self {
                card: wear.bar,
                raised: WHITE,
                edge: tone(0.17),
                line: tone(0.1),
                hover: tone(0.04),
                lifted: tone(0.14),
                field: tone(0.08),
                soft: tone(0.85),
                dark,
            }
        }
    }
}

impl Written {
    fn of(
        measure: &Measure,
        (size, is_bold): (Size, bool),
        text: &str,
        across: f32,
        most: usize,
    ) -> Self {
        let lines = if text.is_empty() || most == 0 {
            Arc::default()
        } else {
            measure.wrapped_as(Wrapping {
                text,
                size,
                is_bold,
                across,
                most: most.saturating_add(1),
            })
        };

        Self { lines, most }
    }

    fn count(&self) -> usize {
        self.lines.len().min(self.most)
    }

    fn is_cut(&self) -> bool {
        self.lines.len() > self.most
    }

    fn shown(&self) -> impl Iterator<Item = Cow<'_, str>> {
        let ends_at = self.is_cut().then(|| self.most - 1);

        self.lines
            .iter()
            .take(self.most)
            .enumerate()
            .map(move |(place, line)| {
                if ends_at == Some(place) {
                    Cow::Owned(format!("{}…", line.trim_end()))
                } else {
                    Cow::Borrowed(line.as_str())
                }
            })
    }
}

impl Facing {
    fn at(self, rect: Rect) -> Rect {
        if self.is_mirrored {
            Rect {
                x: self.card.x + self.card.right() - rect.right(),
                ..rect
            }
        } else {
            rect
        }
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_pile(&mut self, pile: &Pile<M>, rect: Rect, who: u64) {
        let Pile {
            lies,
            grows_from,
            all,
        } = pile;
        let between = self.on.of(BETWEEN_CARDS);
        let mut top = rect.y;

        self.grows_from = *grows_from;
        self.lies_from = rect.y;

        if *grows_from == GrowsFrom::Below {
            let heights: f32 = all
                .iter()
                .map(|element| {
                    let width = width_of_a_card(element, self.on.measure)
                        .unwrap_or(rect.width)
                        .min(rect.width);

                    super::tall(element, width, self.on.measure)
                })
                .sum();
            let gaps = between * all.len().saturating_sub(1) as f32;

            top = rect.bottom() - heights - gaps;
            self.lies_from = rect.bottom();
        }

        for (place, element) in all.iter().enumerate() {
            let width = width_of_a_card(element, self.on.measure)
                .unwrap_or(rect.width)
                .min(rect.width);
            let height = super::tall(element, width, self.on.measure);
            let left = match lies {
                Lies::Start => rect.x,
                Lies::Middle => (rect.x + (rect.width - width) / 2.0).round(),
                Lies::End => rect.right() - width,
            };

            self.draw(
                element,
                Rect::new(left, top, width, height),
                named((who, place)),
            );
            top += height + between;
        }
    }

    pub(super) fn draw_news(&mut self, news: &News<M>, rect: Rect) {
        let who = named(("news", news.key));
        let paper = Paper::of(self.on.wear);
        let edges = edges_of(news, self.on.measure);
        let (aside, presence) = self.swiped(who, rect.width);
        let rect = rect.moved(aside, 0.0);

        let card = Rect {
            y: rect.y + edges,
            height: rect.height - edges,
            ..rect
        };
        let facing = Facing {
            card,
            is_mirrored: (is_leftward(&news.title) || is_leftward(&news.body))
                != vde_words::spoken().is_leftward(),
        };
        let is_hovered = match news.cut {
            Cut::Kept => self.is_pointed(card),
            Cut::Loose | Cut::Row => self.look.hovered == Some(who),
        };

        let from = self.on.shapes.len();

        self.come_as_a_card(who, (rect, aside), news.cut == Cut::Kept);

        if self.is_seen(rect) {
            self.draw_what_lies_under(news, card, &paper);
        }

        let is_out_of_sight = news.cut == Cut::Kept && !self.is_seen(card);
        let behind = if is_out_of_sight {
            self.behind
        } else {
            self.draw_the_ground(news, card, is_hovered, &paper)
        };
        let outer = std::mem::replace(&mut self.behind, behind);

        self.target(
            who,
            card,
            Deed::Card {
                pressed: news.pressed.clone(),
                dismissed: news.dismissed.clone(),
                width: card.width,
                lift: news.lift.clone(),
            },
            news.menu.clone(),
        );
        self.cards.push((who, rect, news.hovered.clone()));
        self.ring(who, card);
        self.outline_if_marked(who, card, self.on.of(CORNER));

        if self.is_seen(card) {
            let laid = laid(news, rect.width, self.on.measure);

            self.draw_the_lead(news, &laid, facing);
            self.draw_the_words(news, &laid, facing, is_hovered, &paper);
            self.draw_the_share(news, &laid, facing, &paper);
            self.draw_the_link(news, &laid, facing, who);
            self.draw_the_reply(news, &laid, facing, &paper);
            self.draw_the_acts(news, &laid, facing, who, &paper);
        }

        self.behind = outer;
        self.on.entered();

        let presence = if self.look.lifted == Some(who) {
            presence.min(LIFTED_AWAY)
        } else {
            presence
        };

        if presence < 1.0 {
            for shape in &mut self.on.shapes[from..] {
                shape.fade(presence);
            }
        }
    }

    fn swiped(&self, who: u64, width: f32) -> (f32, f32) {
        const FADES_BY: f32 = 1.6;

        match self.look.swiped {
            Some((swiped, aside)) if swiped == who => {
                let gone = aside.abs() / width.max(1.0);

                (aside.round(), (1.0 - gone * FADES_BY).max(LIFTED_AWAY))
            }

            _ => (0.0, 1.0),
        }
    }

    fn come_as_a_card(&mut self, who: u64, (rect, aside): (Rect, f32), is_there: bool) {
        const GIVE_WAY_FOR: f32 = 0.11;

        let down = match self.grows_from {
            _ if is_there => 0.0,
            GrowsFrom::Above => rect.y - self.lies_from,
            GrowsFrom::Below => rect.bottom() - self.lies_from,
        };
        let from = if is_there {
            0.0
        } else {
            self.on.of(self.look.slides)
        };

        self.on.come(Coming {
            is_held: self.look.swiped.is_some_and(|(swiped, _)| swiped == who),
            is_there,
            waits: if is_there { 0.0 } else { GIVE_WAY_FOR },
            ..Coming::from(Entrance::Of(who), (from, 0.0)).at((aside, down))
        });
    }

    fn draw_what_lies_under(&mut self, news: &News<M>, card: Rect, paper: &Paper) {
        let thin = self.on.thin();
        let radius = self.on.of(INNER_CORNER + 2.0);
        let tall = self.on.of(EDGE);

        if news.cut == Cut::Kept {
            return;
        }

        for behind in (1..=news.under.min(2)).rev() {
            let aside = self.on.of(16.0 * behind as f32 - 5.0 * (behind - 1) as f32);
            let top = card.y - tall * behind as f32;

            let edge = Rect::new(card.x + aside, top, card.width - 2.0 * aside, tall + radius);
            let clip = self.on.clip_within(Rect {
                height: tall,
                ..edge
            });
            let faded = if behind == 1 { 1.0 } else { 0.8 };

            self.on.faded(edge, paper.raised, faded, radius);
            self.on.border(edge, paper.edge, radius, thin);
            self.on.clip_to(clip);
        }
    }

    fn draw_the_ground(
        &mut self,
        news: &News<M>,
        card: Rect,
        is_hovered: bool,
        paper: &Paper,
    ) -> Rgb {
        if news.cut == Cut::Kept {
            let who = named(("news", news.key));
            let over = mixed(self.behind, self.on.wear.text, 0.07);
            let radius = self.on.of(INNER_CORNER);
            let touch = if is_hovered {
                self.touch_of(who, card)
            } else {
                Touch::Rest
            };

            return self.light_a_part((who, 0), card, (self.behind, over), radius, touch);
        }

        let thin = self.on.thin();
        let radius = self.on.of(CORNER);
        let ground = if is_hovered { paper.hover } else { paper.card };
        let edge = paper.edge;

        self.shadow_of_a_card(card, paper);
        self.on.fill(card, ground, radius);
        self.on.border(card, edge, radius, thin);
        ground
    }

    fn shadow_of_a_card(&mut self, card: Rect, paper: &Paper) {
        let (reach, down, within) = (self.on.of(22.0), self.on.of(9.0), self.on.of(8.0));
        let darkness = if paper.dark { 0.75 } else { 0.3 };

        self.on
            .shade(card.inset(within).moved(0.0, down), reach, darkness);
    }

    fn written(&mut self, facing: Facing, rect: Rect, text: &str, ink: Ink, is_at_the_end: bool) {
        let placed = facing.at(rect);

        if is_at_the_end != facing.is_mirrored {
            self.on.right(placed, text, ink);
        } else {
            self.on.left(placed, text, ink);
        }
    }

    fn draw_the_lead(&mut self, news: &News<M>, laid: &Laid, facing: Facing) {
        const SIGN: f32 = 26.0;
        const SIGN_OF_WHAT_WAS_MISSED: f32 = 18.0;
        const BADGE: f32 = 16.0;
        const PAST_THE_FACE: f32 = 3.0;

        let Some(lead) = laid.lead else {
            return;
        };
        let wear = *self.on.wear;
        let at = facing.at(lead.moved(facing.card.x, facing.card.y));
        let face = news.art.as_ref().filter(|art| !art.is_wide);

        match (news.symbol, face, &news.icon) {
            (Some(symbol), ..) => {
                let side = if news.cut == Cut::Kept {
                    SIGN_OF_WHAT_WAS_MISSED
                } else {
                    SIGN
                };

                self.on
                    .icon_within(at, side, symbol, wear.danger, self.behind);
            }

            (None, Some(face), badge) => {
                self.draw_a_rounded_picture(at, &face.picture);

                if let Some(badge) = badge {
                    let (side, past) = (self.on.of(BADGE), self.on.of(PAST_THE_FACE));

                    let corner = Rect::new(
                        at.right() - side + past,
                        at.bottom() - side + past,
                        side,
                        side,
                    );

                    self.on.picture_amid(corner, side, badge);
                }
            }

            (None, None, Some(picture)) => self.on.picture_amid(at, at.width, picture),

            (None, None, None) => {
                self.on
                    .icon_within(at, SIGN - 4.0, Icon::Bell, wear.faint, self.behind);
            }
        }
    }

    fn draw_a_rounded_picture(&mut self, at: Rect, picture: &Picture) {
        const PAST_THE_CORNERS: f32 = 4.0;

        let (radius, past) = (self.on.of(INNER_CORNER), self.on.of(PAST_THE_CORNERS));
        let behind = self.behind;
        let clip = self.on.clip_within(at);

        self.on.picture(at, picture);
        self.on.border(at.inset(-past), behind, radius + past, past);
        self.on.clip_to(clip);
    }

    fn draw_a_close(&mut self, news: &News<M>, line: Rect, facing: Facing, paper: &Paper) {
        const PAST_THE_WORDS: f32 = 5.0;

        let wear = *self.on.wear;
        let side = self.on.of(CLOSE);
        let past = self.on.of(PAST_THE_WORDS);

        let at = Rect::new(line.right() - side + past, line.y - past, side, side);
        let at = facing.at(at);
        let ground = mixed(self.behind, wear.text, 0.07);
        let outer = std::mem::replace(&mut self.behind, ground);

        self.on.fill(at, ground, self.on.of(SMALL_CORNER));
        self.close_button(
            named(("close", news.key)),
            at,
            news.dismissed.clone(),
            words::clear_it(),
            paper,
        );
        self.behind = outer;
    }

    fn draw_what_unfolds_the_news(
        &mut self,
        news: &News<M>,
        line: Rect,
        facing: Facing,
        paper: &Paper,
    ) {
        const PAST_THE_WORDS: f32 = 5.0;

        let Some(unfolds) = &news.unfolds else {
            return;
        };
        let side = self.on.of(CLOSE);
        let past = self.on.of(PAST_THE_WORDS);

        let at = facing.at(Rect::new(
            line.right() - 2.0 * side + past,
            line.y - past,
            side,
            side,
        ));
        let (icon, told) = if news.is_whole {
            (Icon::Up, words::show_less())
        } else {
            (Icon::Down, words::show_all())
        };
        let who = named(("unfolds", news.key));
        let round = self.on.of(SMALL_CORNER);
        let ink = self.on.wear.faint;

        let behind = self.light(who, at, (self.behind, paper.lifted), round, true);

        self.on.icon_within(at, 14.0, icon, ink, behind);
        self.target(who, at, Deed::Say(unfolds.clone()), None);
        self.ring(who, at);

        if let Some(target) = self.targets.last_mut() {
            target.told = Some(told.to_owned());
        }
    }

    fn close_button(&mut self, who: u64, at: Rect, means: M, told: &str, paper: &Paper) {
        let wear = *self.on.wear;
        let is_pointed = self.is_pointed(at);
        let is_held = is_pointed && self.look.held == Some(who);
        let radius = self.on.of(SMALL_CORNER);

        let ink = if is_pointed { wear.text } else { wear.faint };
        let side = if is_held { 12.0 } else { 14.0 };
        let behind = self.light(who, at, (self.behind, paper.lifted), radius, true);

        self.on.icon_within(at, side, Icon::Close, ink, behind);
        self.target(who, at, Deed::Say(means), None);
        self.ring(who, at);

        if let Some(target) = self.targets.last_mut() {
            target.told = Some(told.to_owned());
        }
    }

    fn draw_the_words(
        &mut self,
        news: &News<M>,
        laid: &Laid,
        facing: Facing,
        is_hovered: bool,
        paper: &Paper,
    ) {
        let wear = *self.on.wear;
        let (x, y) = (facing.card.x, facing.card.y);

        let words = laid.words.moved(x, y);
        let title_tall = tall_of_a_line(Size::Plain, TITLE_LINE, self.on.measure);
        let mut top = words.y;

        for (place, line) in laid.title.shown().enumerate() {
            let mut row = Rect {
                y: top,
                height: title_tall,
                ..words
            };

            if place == 0 {
                let age = wide_of_the_age(news, self.on.measure);

                if is_hovered {
                    self.draw_a_close(news, row, facing, paper);

                    if news.cut == Cut::Kept
                        && (news.holds_more || laid.body.is_cut() || news.is_whole)
                    {
                        self.draw_what_unfolds_the_news(news, row, facing, paper);
                    }
                } else {
                    let at = Rect {
                        x: row.right() - age,
                        width: age,
                        ..row
                    };
                    let ink = Ink::of(wear.faint, self.behind).small();

                    self.written(facing, at, &news.age, ink, true);
                }

                row.width = (row.width - age).max(0.0);
            }

            let ink = Ink::of(wear.text, self.behind).bold();

            self.written(facing, row, &line, ink, false);
            top += title_tall;
        }

        let body_tall = tall_of_a_line(Size::Plain, BODY_LINE, self.on.measure);

        for line in laid.body.shown() {
            let row = Rect {
                y: top,
                height: body_tall,
                ..words
            };
            let ink = Ink::of(paper.soft, self.behind);

            if self.is_seen(row) {
                self.written(facing, row, &line, ink, false);
            }

            top += body_tall;
        }

        if let (Some(view), Some(art)) = (laid.view, &news.art) {
            self.draw_a_rounded_picture(facing.at(view.moved(x, y)), &art.picture);
        }
    }

    fn draw_the_share(&mut self, news: &News<M>, laid: &Laid, facing: Facing, paper: &Paper) {
        let wear = *self.on.wear;

        if let (Some(track), Some(share)) = (laid.track, news.share) {
            let track = facing.at(track.moved(facing.card.x, facing.card.y));
            let full = Rect {
                width: (track.width * share.clamp(0.0, 1.0)).round(),
                ..track
            };
            let radius = track.height / 2.0;

            self.on.fill(track, paper.lifted, radius);

            if share > 0.0 {
                self.on
                    .fill(facing_fill(facing, track, full), wear.accent, radius);
            }
        }
    }

    fn draw_the_link(&mut self, news: &News<M>, laid: &Laid, facing: Facing, who: u64) {
        let wear = *self.on.wear;
        let Some(link) = laid.link else {
            return;
        };

        let (text, icon, means) = match (&news.more, &news.unfolds) {
            (Some(more), _) => (more.as_str(), Icon::Up, news.pressed.clone()),

            (None, Some(unfolds)) if news.is_whole => {
                (words::show_less(), Icon::Up, Some(unfolds.clone()))
            }

            (None, Some(unfolds)) => (words::show_all(), Icon::Down, Some(unfolds.clone())),
            (None, None) => return,
        };

        let link = link.moved(facing.card.x, facing.card.y);
        let wide = self
            .on
            .measure
            .width_as(Size::Small, true, text)
            .min(link.width);
        let chevron = self.on.of(12.0);
        let apart = self.on.of(5.0);

        let words = Rect {
            width: wide,
            ..link
        };
        let sign = Rect {
            x: words.right() + apart,
            width: chevron,
            ..link
        };
        let ink = Ink::of(wear.accent_ink, self.behind).small().bold();

        self.written(facing, words, text, ink, false);
        self.on
            .icon_within(facing.at(sign), 12.0, icon, wear.accent_ink, self.behind);

        if let Some(means) = means {
            let whole = Rect {
                width: wide + apart + chevron,
                ..link
            };

            self.call(named((who, "link")), || Label::named(text));
            self.target(
                named((who, "link")),
                facing.at(whole),
                Deed::Say(means),
                None,
            );
        }
    }

    fn draw_the_reply(&mut self, news: &News<M>, laid: &Laid, facing: Facing, paper: &Paper) {
        let wear = *self.on.wear;
        let (Some(at), Some(reply)) = (laid.reply, &news.reply) else {
            return;
        };

        let at = at.moved(facing.card.x, facing.card.y);
        let typing = &reply.typing;
        let who = named(("typing", &typing.key));
        let is_focused = self.look.focused == Some(who);
        let radius = self.on.of(BUTTON_CORNER);
        let thin = self.on.thin();
        let edge = if is_focused {
            wear.accent_ink
        } else {
            paper.line
        };

        let thick = if is_focused { self.on.of(1.5) } else { thin };

        self.on.fill(at, paper.field, radius);
        self.on.border(at, edge, radius, thick);

        let send = self.on.of(26.0);
        let end = Rect {
            x: at.right() - self.on.of(4.0) - send,
            width: send,
            ..at
        };
        let field = Rect {
            x: at.x + self.on.of(10.0),
            width: (end.x - at.x - self.on.of(18.0)).max(0.0),
            ..at
        };

        let (field, end) = (facing.at(field), facing.at(end).centered(send, send));
        let fallback;
        let written = match self.look.fields.get(&typing.key) {
            Some(Field::Plain(written)) => written,

            _ => {
                fallback = TextField::with(&typing.text);
                &fallback
            }
        };

        let is_empty = written.text.is_empty();
        let island = self.on.island_within(field);

        draw_field(
            written,
            field,
            &typing.unless_typed,
            is_focused,
            paper.field,
            self.on,
        );
        self.on.island_to(island);
        self.call(who, || Label::named(typing.unless_typed.as_str()));
        self.target(
            who,
            facing.at(at),
            Deed::Type {
                key: typing.key.clone(),
                field,
                size: Size::Plain,
                is_bold: false,
                typed: Typed::Plain(typing.typed.clone()),
                entered: typing.entered.clone(),
            },
            None,
        );

        self.begins.push((who, reply.began.clone()));

        let (rest, over, ink) = if is_empty {
            (paper.field, paper.lifted, wear.faint)
        } else {
            (
                wear.accent,
                mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
                wear.on_accent,
            )
        };
        let round = self.on.of(SMALL_CORNER);

        if !is_empty {
            self.on.fill(end, rest, round);
        }

        let behind = self.light(
            named((who, "send")),
            end,
            (rest, over),
            round,
            reply.sent.is_some(),
        );

        if facing.is_mirrored {
            self.on
                .icon_turned_round_within(end, 14.0, Icon::Send, ink, behind);
        } else {
            self.on.icon_within(end, 14.0, Icon::Send, ink, behind);
        }

        if let Some(sent) = &reply.sent {
            let who = named((who, "send"));

            self.target(who, end, Deed::Say(sent.clone()), None);

            if let Some(target) = self.targets.last_mut() {
                target.told = Some(words::send().to_owned());
            }
        }
    }

    fn draw_the_acts(
        &mut self,
        news: &News<M>,
        laid: &Laid,
        facing: Facing,
        who: u64,
        paper: &Paper,
    ) {
        for (place, (act, at)) in news.acts.iter().zip(&laid.acts).enumerate() {
            let at = facing.at(at.moved(facing.card.x, facing.card.y));

            self.draw_an_act(named((who, "act", place)), act, at, paper);
        }
    }

    fn draw_an_act(&mut self, who: u64, act: &Act<M>, at: Rect, paper: &Paper) {
        let wear = *self.on.wear;
        let radius = self.on.of(BUTTON_CORNER);

        let (rest, ink) = match act.weight {
            Weight::Filled => (Some(wear.accent), wear.on_accent),
            Weight::Plain if act.is_the_icon_alone => (Some(paper.lifted), paper.soft),
            Weight::Plain => (Some(paper.lifted), wear.text),
            Weight::Bare => (None, paper.soft),
        };
        let over = match act.weight {
            Weight::Filled => mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
            Weight::Plain => mixed(paper.lifted, wear.text, 0.09),
            Weight::Bare => paper.lifted,
        };

        if let Some(ground) = rest {
            self.on.fill(at, ground, radius);
        }

        let behind = self.light(who, at, (rest.unwrap_or(self.behind), over), radius, true);

        let side = self.on.of(14.0);

        match act.icon {
            Some(icon) if act.is_the_icon_alone => self.on.icon_within(at, 15.0, icon, ink, behind),

            Some(icon) => {
                let apart = self.on.of(6.0);
                let words = self.on.measure.width_of(&act.text);

                let whole = (side + apart + words).min(at.width);
                let left = (at.x + (at.width - whole) / 2.0).round();
                let sign = Rect {
                    x: left,
                    width: side,
                    ..at
                };
                let words = Rect {
                    x: left + side + apart,
                    width: (at.right() - left - side - apart).max(0.0),
                    ..at
                };

                self.on.icon_within(sign, 14.0, icon, ink, behind);
                self.on.left(words, &act.text, Ink::of(ink, behind));
            }

            None => self.on.middle(at, &act.text, Ink::of(ink, behind)),
        }

        self.call(who, || Label::named(act.text.as_str()));
        self.target(who, at, Deed::Say(act.means.clone()), None);
        self.ring(who, at);

        if act.is_the_icon_alone
            && let Some(target) = self.targets.last_mut()
        {
            target.told = Some(act.text.clone());
        }
    }

    pub(super) fn draw_a_level(&mut self, level: &Level<M>, rect: Rect) {
        let wear = *self.on.wear;
        let paper = Paper::of(&wear);
        let who = named(("level", level.key));
        let radius = self.on.of(CORNER);
        let thin = self.on.thin();

        self.come_as_a_card(who, (rect, 0.0), false);
        self.shadow_of_a_card(rect, &paper);
        self.on.fill(rect, paper.card, radius);
        self.on.border(rect, paper.edge, radius, thin);

        let (around, apart) = (self.on.of(14.0), self.on.of(11.0));
        let side = self.on.of(18.0);
        let told = self.on.measure.width_of(&level.told).ceil();
        let (sign_ink, light) = match level.percent {
            Some(_) if level.is_off => (wear.faint, wear.faint),
            _ => (wear.text, wear.accent),
        };

        let row = Rect {
            y: rect.y + self.on.of(12.0),
            height: self.on.of(20.0),
            ..rect
        };
        let sign = Rect {
            x: rect.x + around,
            width: side,
            ..row
        };
        let close = level.stops.as_ref().map_or(0.0, |_| self.on.of(CLOSE));

        let words = Rect {
            x: rect.right() - around - close - told,
            width: told,
            ..row
        };
        let name = Rect {
            x: sign.right() + apart,
            width: (words.x - sign.right() - 2.0 * apart).max(0.0),
            ..row
        };
        let filled = Rect {
            x: rect.x + around,
            y: rect.bottom() - around - self.on.of(TRACK),
            width: rect.width - 2.0 * around,
            height: self.on.of(TRACK),
        };

        self.on
            .icon_within(sign, 18.0, level.icon, sign_ink, paper.card);
        self.on
            .left(name, &level.name, Ink::of(wear.text, paper.card));
        self.on
            .right(words, &level.told, Ink::of(wear.faint, paper.card));

        if let Some(percent) = level.percent {
            self.draw_how_high_it_is((level.key, percent), filled, light);
        }

        if let Some(stops) = &level.stops {
            let at = Rect {
                x: words.right() + around / 2.0,
                width: close,
                ..row
            };

            self.close_button(
                named(("stops", level.key)),
                at.centered(close, close),
                stops.clone(),
                common::stop(),
                &paper,
            );
        }

        self.on.entered();
        self.cards.push((who, rect, None));
    }

    fn draw_how_high_it_is(&mut self, (key, percent): (u64, u8), track: Rect, light: Rgb) {
        let round = track.height / 2.0;
        let share = f32::from(percent.min(100)) / 100.0;

        self.on.fill(track, self.on.wear.lifted, round);

        if percent > 0 {
            self.on.moving(Moving::Gliding {
                who: Glider::Of(named(("how high", key))),
                along: Along::Across,
                rect: Rect {
                    width: (track.width * share).round().max(track.height),
                    ..track
                },
                tint: Tint::solid(light),
                radius: round,
                is_held: false,
            });
        }
    }

    pub(super) fn draw_a_caption(&mut self, caption: &Caption<M>, rect: Rect) {
        let wear = *self.on.wear;
        let paper = Paper::of(&wear);
        let who = named(("caption", caption.key));
        let thin = self.on.thin();
        let behind = if caption.is_a_card {
            paper.card
        } else {
            self.behind
        };
        let outer = std::mem::replace(&mut self.behind, behind);
        let facing = Facing {
            card: rect,
            is_mirrored: is_leftward(&caption.name) != vde_words::spoken().is_leftward(),
        };

        if caption.is_a_card {
            let radius = self.on.of(CORNER - 2.0);

            self.come_as_a_card(who, (rect, 0.0), false);
            self.shadow_of_a_card(rect, &paper);
            self.on.fill(rect, paper.card, radius);
            self.on.border(rect, paper.edge, radius, thin);
            self.cards.push((who, rect, caption.hovered.clone()));
        }

        let (start, end) = if caption.is_a_card {
            (self.on.of(13.0), self.on.of(7.0))
        } else {
            (self.on.of(10.0), self.on.of(5.0))
        };
        let apart = self.on.of(if caption.is_a_card { 7.0 } else { 8.0 });
        let side = self.on.of(if caption.is_a_card { 16.0 } else { 18.0 });
        let after = self.on.of(if caption.is_a_card { 7.0 } else { 12.0 });
        let mut left = rect.x + start;

        if let Some(picture) = &caption.icon {
            let sign = Rect {
                x: left,
                width: side,
                ..rect
            };

            self.on.picture_amid(facing.at(sign), side, picture);
        } else if !caption.is_a_card {
            let sign = Rect {
                x: left,
                width: side,
                ..rect
            };

            self.on
                .icon_within(facing.at(sign), 18.0, Icon::Bell, wear.faint, behind);
        }

        if caption.icon.is_some() || !caption.is_a_card {
            left += side + after;
        }

        let close = self.on.of(CLOSE);
        let mut right = rect.right() - end - close;

        let at = Rect {
            x: right,
            width: close,
            ..rect
        };

        let clears = named(("close", caption.key, "all"));
        let is_near =
            caption.is_a_card || self.is_pointed(rect) || self.look.focused == Some(clears);

        if is_near {
            self.close_button(
                clears,
                facing.at(at).centered(close, close),
                caption.cleared.clone(),
                &caption.told,
                &paper,
            );
        } else {
            self.target(
                clears,
                facing.at(at).centered(close, close),
                Deed::Say(caption.cleared.clone()),
                None,
            );
            self.call(clears, || Label::named(caption.told.as_str()));
        }

        right -= apart;

        if let Some((text, icon, means)) = &caption.turn {
            let wide = self.on.measure.width_as(Size::Small, true, text);
            let chevron = icon.map_or(0.0, |_| self.on.of(16.0));
            let around = self.on.of(if caption.is_a_card { 12.0 } else { 4.0 });

            let whole = wide + chevron + 2.0 * around;

            right -= whole;

            let button = Rect {
                x: right,
                width: whole,
                ..rect
            }
            .centered(
                whole,
                self.on.of(if caption.is_a_card { BUTTON } else { CLOSE }),
            );
            let button = facing.at(Rect { x: right, ..button });
            let turns = named(("turn", caption.key));
            let is_pointed = self.is_pointed(button);
            let round = self.on.of(SMALL_CORNER);

            let ground = self.light(turns, button, (behind, paper.lifted), round, true);

            let ink = Ink::of(if is_pointed { wear.text } else { wear.faint }, ground)
                .small()
                .bold_if(caption.is_a_card);

            let words = Rect {
                x: button.x + around,
                width: wide.ceil(),
                ..button
            };

            self.on.left(words, text, ink);

            if let Some(icon) = icon {
                let sign = Rect {
                    x: words.right() + self.on.of(4.0),
                    width: self.on.of(12.0),
                    ..button
                };

                self.on.icon_within(sign, 12.0, *icon, ink.colour, ground);
            }

            self.call(turns, || Label::named(text.as_str()));
            self.target(turns, button, Deed::Say(means.clone()), None);
            self.ring(turns, button);
        }

        if caption.is_silenced {
            let word = words::silenced();
            let wide = self.on.measure.width_in(Size::Small, word).ceil();
            let sign = self.on.of(13.0);

            right -= wide;

            let words = Rect {
                x: right,
                width: wide,
                ..rect
            };

            self.written(
                facing,
                words,
                word,
                Ink::of(wear.faint, behind).small(),
                false,
            );
            right -= sign + self.on.of(5.0);

            let at = Rect {
                x: right,
                width: sign,
                ..rect
            };

            self.on
                .icon_within(facing.at(at), 13.0, Icon::Hushed, wear.faint, behind);
            right -= apart;
        }

        let count = (caption.count > 0).then(|| numbers().whole(caption.count as u64));
        let taken = count.as_ref().map_or(0.0, |count| {
            self.on.measure.width_in(Size::Small, count).ceil() + apart
        });
        let ink = Ink::of(wear.text, behind).bold();
        let ink = if caption.is_a_card {
            ink
        } else {
            Ink::of(wear.faint, behind).small().bold()
        };

        let name_wide = self
            .on
            .measure
            .width_as(ink.size, true, &caption.name)
            .ceil()
            .min((right - left - taken).max(0.0));
        let name = Rect {
            x: left,
            width: name_wide,
            ..rect
        };

        self.written(facing, name, &caption.name, ink, false);

        if let Some(count) = count {
            let at = Rect {
                x: name.right() + apart,
                width: taken,
                ..rect
            };

            self.written(
                facing,
                at,
                &count,
                Ink::of(wear.faint, behind).small(),
                false,
            );
        }

        if caption.is_a_card {
            self.on.entered();
        }

        self.behind = outer;
    }

    pub(super) fn draw_what_waits(&mut self, key: u64, text: &str, rect: Rect) {
        let wear = *self.on.wear;
        let paper = Paper::of(&wear);
        let who = named(("waiting", key));
        let radius = self.on.of(CORNER - 3.0);
        let thin = self.on.thin();

        self.come_as_a_card(who, (rect, 0.0), false);
        self.shadow_of_a_card(rect, &paper);
        self.on.fill(rect, paper.card, radius);
        self.on.border(rect, paper.edge, radius, thin);

        let sign = Rect {
            x: rect.x + self.on.of(12.0),
            width: self.on.of(15.0),
            ..rect
        };
        let words = Rect {
            x: sign.right() + self.on.of(8.0),
            width: (rect.right() - sign.right() - self.on.of(8.0)).max(0.0),
            ..rect
        };

        self.on
            .icon_within(sign, 15.0, Icon::Bell, wear.faint, paper.card);
        self.on.left(words, text, Ink::of(wear.text, paper.card));
        self.on.entered();
        self.cards.push((who, rect, None));
    }

    pub(super) fn draw_nothing(&mut self, icon: Icon, title: &str, about: &str, rect: Rect) {
        let wear = *self.on.wear;
        let side = self.on.of(30.0);
        let sign = Rect {
            y: rect.y + self.on.of(14.0),
            height: side,
            ..rect
        };
        let title_line = Rect {
            y: sign.bottom() + self.on.of(8.0),
            height: tall_of_a_line(Size::Plain, TITLE_LINE, self.on.measure),
            ..rect
        };
        let about_line = Rect {
            y: title_line.bottom() + self.on.of(4.0),
            height: tall_of_a_line(Size::Small, SMALL_LINE, self.on.measure),
            ..rect
        };

        self.on
            .icon_within(sign, 30.0, icon, wear.faint, self.behind);
        self.on
            .middle(title_line, title, Ink::of(wear.text, self.behind).bold());

        const LINES: usize = 3;

        let lines = Written::of(
            self.on.measure,
            (Size::Small, false),
            about,
            about_line.width,
            LINES,
        );

        for (place, line) in lines.shown().enumerate() {
            let below = about_line.height * place as f32;
            let at = Rect {
                y: about_line.y + below,
                ..about_line
            };

            self.on
                .middle(at, &line, Ink::of(wear.faint, self.behind).small());
        }
    }
}

pub fn ground_of_cards(wear: &Wear) -> Rgb {
    Paper::of(wear).card
}

pub(super) fn width_of_a_card<M>(element: &Element<M>, measure: &Measure) -> Option<f32> {
    match element.bare() {
        Element::News(news) if news.cut != Cut::Kept => Some(measure.of(CARD_WIDE)),
        Element::Caption(caption) if caption.is_a_card => Some(measure.of(CARD_WIDE)),
        Element::Level(_) => Some(measure.of(LEVEL_WIDE)),

        Element::Several(Way::Flush, all) => all
            .iter()
            .filter_map(|one| width_of_a_card(one, measure))
            .reduce(f32::max),

        Element::Waiting(_, text) => {
            Some(measure.of(12.0 + 15.0 + 8.0 + 12.0) + measure.width_of(text).ceil())
        }

        _ => None,
    }
}

pub(super) fn tall_of_news<M>(news: &News<M>, width: f32, measure: &Measure) -> f32 {
    laid(news, width, measure).tall
}

pub(super) fn tall_of_a_level<M>(level: &Level<M>, measure: &Measure) -> f32 {
    measure.of(if level.percent.is_some() {
        LEVEL_TALL
    } else {
        LEVEL_TALL_ALONE
    })
}

pub(super) fn tall_of_a_caption<M>(caption: &Caption<M>, measure: &Measure) -> f32 {
    measure.of(if caption.is_a_card {
        CAPTION_CARD
    } else {
        CAPTION_BARE
    })
}

pub(super) fn tall_of_what_waits(measure: &Measure) -> f32 {
    measure.of(WAITING_TALL)
}

pub(super) fn tall_of_nothing(measure: &Measure) -> f32 {
    const LINES: f32 = 2.0;

    let grown = |size, least| tall_of_a_line(size, least, measure) - measure.of(least);

    measure.of(EMPTY) + grown(Size::Plain, TITLE_LINE) + LINES * grown(Size::Small, SMALL_LINE)
}

fn tall_of_a_line(size: Size, least: f32, measure: &Measure) -> f32 {
    const BETWEEN_LINES: f32 = 1.0;

    measure
        .of(least)
        .max(measure.letters(size).height + measure.of(BETWEEN_LINES))
}

fn is_leftward(text: &str) -> bool {
    is_read_leftward(text) == Some(true)
}

fn facing_fill(facing: Facing, track: Rect, full: Rect) -> Rect {
    if facing.is_mirrored {
        Rect {
            x: track.right() - full.width,
            ..full
        }
    } else {
        full
    }
}

fn wide_of_the_age<M>(news: &News<M>, measure: &Measure) -> f32 {
    const BEFORE_THE_AGE: f32 = 8.0;
    const PAST_THE_WORDS: f32 = 5.0;

    let age = measure.width_in(Size::Small, &news.age).ceil();
    let buttons = if news.cut == Cut::Kept { 2.0 } else { 1.0 };

    age.max(measure.of(CLOSE * buttons - PAST_THE_WORDS)) + measure.of(BEFORE_THE_AGE)
}

fn width_of_an_act<M>(act: &Act<M>, measure: &Measure) -> f32 {
    if act.is_the_icon_alone {
        return measure.of(BUTTON);
    }

    let icon = act.icon.map_or(0.0, |_| measure.of(14.0 + 6.0));

    measure.width_of(&act.text).ceil() + icon + measure.of(26.0)
}

fn laid_acts<M>(acts: &[Act<M>], left: f32, top: f32, width: f32, measure: &Measure) -> Vec<Rect> {
    let (tall, apart) = (measure.of(BUTTON), measure.of(BETWEEN_BUTTONS));
    let has_words = acts.iter().any(|act| !act.is_the_icon_alone);
    let mut x = left;
    let mut y = top;
    let mut laid: Vec<Rect> = Vec::with_capacity(acts.len());

    for act in acts {
        let wide = width_of_an_act(act, measure).min(width);

        if x > left && x + wide > left + width {
            x = left;
            y += tall + apart;
        }

        laid.push(Rect::new(x, y, wide, tall));
        x += wide + apart;
    }

    if has_words {
        let mut end = left + width;

        for (act, at) in acts.iter().zip(&mut laid).rev() {
            if !act.is_the_icon_alone {
                break;
            }

            end -= at.width;
            at.x = at.x.max(end);
            end -= apart;
        }
    }

    laid
}

fn edges_of<M>(news: &News<M>, measure: &Measure) -> f32 {
    if news.cut == Cut::Kept {
        0.0
    } else {
        measure.of(EDGE) * news.under.min(2) as f32
    }
}

fn laid<M>(news: &News<M>, width: f32, measure: &Measure) -> Laid {
    let of = |length: f32| measure.of(length);
    let (aside, above, end, after) = match news.cut {
        Cut::Loose | Cut::Row => (of(12.0), of(12.0), of(14.0), of(13.0)),
        Cut::Kept => (of(10.0), of(3.0), of(10.0), of(6.0)),
    };
    let side = of(LEAD);
    let has_a_lead = match news.cut {
        Cut::Loose => true,
        Cut::Row => news.icon.is_some() || news.art.is_some() || news.symbol.is_some(),
        Cut::Kept => news.symbol.is_some(),
    };

    let side = match news.cut {
        Cut::Kept => of(TITLE_LINE),
        Cut::Loose | Cut::Row => side,
    };
    let lead = has_a_lead.then(|| Rect::new(aside, above, side, side));

    let left = match news.cut {
        Cut::Kept => of(TEXT_OF_WHAT_WAS_MISSED),
        Cut::Loose | Cut::Row => aside + lead.map_or(0.0, |_| side + of(AFTER_THE_LEAD)),
    };
    let inner = (width - left - end).max(1.0);
    let mut y = above;
    let is_beside = news.cut == Cut::Loose
        && news.share.is_none()
        && !news.acts.is_empty()
        && news.acts.iter().all(|act| act.is_the_icon_alone);
    let beside = if is_beside {
        news.acts.len() as f32 * (of(BUTTON) + of(2.0)) + of(8.0)
    } else {
        0.0
    };

    let column = (inner - beside).max(1.0);
    let title_line = tall_of_a_line(Size::Plain, TITLE_LINE, measure);
    let body_line = tall_of_a_line(Size::Plain, BODY_LINE, measure);
    let small_line = tall_of_a_line(Size::Small, SMALL_LINE, measure);

    let (titles, bodies) = match news.cut {
        _ if news.is_whole => (MOST_LINES, MOST_LINES),
        Cut::Loose => (2, SHOWN_WHOLE),
        Cut::Row | Cut::Kept => (1, 1),
    };
    let for_the_title = (column - wide_of_the_age(news, measure)).max(1.0);

    let title = Written::of(
        measure,
        (Size::Plain, true),
        &news.title,
        for_the_title,
        titles,
    );
    let body = Written::of(measure, (Size::Plain, false), &news.body, column, bodies);

    let words_tall = title.count() as f32 * title_line + body.count() as f32 * body_line;
    let row_tall = words_tall
        .max(lead.map_or(0.0, |lead| lead.height))
        .max(if is_beside { of(BUTTON) } else { 0.0 });

    let words = Rect::new(
        left,
        y + ((row_tall - words_tall) / 2.0).floor(),
        column,
        words_tall,
    );

    let mut acts = Vec::new();

    if is_beside {
        let mut x = left + inner - beside + of(8.0);

        for _ in &news.acts {
            acts.push(Rect::new(
                x,
                (y + (row_tall - of(BUTTON)) / 2.0).round(),
                of(BUTTON),
                of(BUTTON),
            ));
            x += of(BUTTON) + of(2.0);
        }
    }

    y += row_tall;

    let view = news
        .art
        .as_ref()
        .filter(|art| art.is_wide && (news.cut == Cut::Loose || news.is_whole))
        .map(|art| {
            let size = art.picture.size;
            let tall = (inner * size.height.max(1) as f32 / size.width.max(1) as f32).round();

            y += of(10.0);

            let view = Rect::new(left, y, inner, tall);

            y += tall;
            view
        });

    let track = news.share.map(|_| {
        y += of(10.0);

        let track = Rect::new(left, y, inner, of(SHARE));

        y += track.height;
        track
    });

    let has_a_link = news.more.is_some()
        || news.cut == Cut::Loose && news.unfolds.is_some() && (body.is_cut() || news.is_whole);
    let link = has_a_link.then(|| {
        y += of(if news.more.is_some() { 8.0 } else { 6.0 });

        let link = Rect::new(left, y, inner, small_line);

        y += link.height;
        link
    });

    if !is_beside && !news.acts.is_empty() {
        y += of(10.0);

        acts = laid_acts(&news.acts, left, y, inner, measure);
        y = acts.last().map_or(y, Rect::bottom);
    }

    let reply = news.reply.as_ref().map(|_| {
        y += of(10.0);

        let reply = Rect::new(left, y, inner, of(FIELD));

        y += reply.height;
        reply
    });

    y += after;

    Laid {
        lead,
        words,
        title,
        body,
        view,
        track,
        link,
        reply,
        acts,
        tall: edges_of(news, measure) + y,
    }
}

#[cfg(test)]
mod tests {
    use vde_widgets::{Measure, Size};

    use super::laid;
    use crate::news::{Cut, News};

    fn news(cut: Cut, share: Option<f32>) -> News<()> {
        News {
            key: 1,
            cut,
            from: "Mail".to_owned(),
            icon: None,
            symbol: None,
            is_urgent: false,
            age: "2 min".to_owned(),
            title: "Ada".to_owned(),
            body: "Lunch at one".to_owned(),
            is_whole: false,
            holds_more: false,
            art: None,
            share,
            acts: Vec::new(),
            reply: None,
            under: 0,
            more: None,
            pressed: None,
            unfolds: None,
            dismissed: (),
            hovered: None,
            menu: None,
            lift: None,
        }
    }

    #[test]
    fn no_line_of_a_notification_runs_into_the_next_at_any_size_of_text() {
        for (wide, tall) in [(8.0, 17.0), (12.0, 26.0)] {
            let measure = Measure::like(1.0, wide, tall);

            for cut in [Cut::Loose, Cut::Row, Cut::Kept] {
                let laid = laid(&news(cut, None), 380.0, &measure);
                let lines = (laid.title.count() + laid.body.count()) as f32;

                assert_eq!(lines, 2.0);
                assert!(laid.words.height >= lines * measure.letters(Size::Plain).height);
                assert!(laid.tall >= laid.words.bottom());
            }

            let copying = laid(&news(Cut::Loose, Some(0.4)), 380.0, &measure);
            let track = copying.track.expect("how far it is, is not shown");

            assert!(track.y >= copying.words.bottom());
            assert!(copying.tall >= track.bottom());
        }
    }
}
