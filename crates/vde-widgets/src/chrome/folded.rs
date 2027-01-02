use vde_core::Rgb;
use vde_words::common;

use super::{
    Chrome, ChromeLook, Part, Placed, Seen, SettingsPlaced, TabSign, beside, draw_closing,
    draw_state,
};
use crate::{
    Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Name, Rect, Sketch, State, Tab, TabId,
    Tabs, Tint, mixed, named,
};

const ABOVE: f32 = 5.0;
const NARROWEST: f32 = 30.0;
const WIDEST: f32 = 168.0;
const CORNER: f32 = 8.0;
const CORNER_WITHIN: f32 = 7.0;
const FOOT: f32 = 8.0;
const CORNER_OF_THE_PAGE: f32 = 10.0;
const SIGN: f32 = 16.0;
const BEFORE_A_SIGN: f32 = 12.0;
const AFTER_A_SIGN: f32 = 9.0;
const CLOSING: f32 = 18.0;
const AROUND_THE_CLOSING: f32 = 8.0;
const ROOM_TO_CLOSE: f32 = 74.0;
const ROOM_FOR_A_NAME: f32 = 62.0;
const UNSAVED: f32 = 8.0;
const FADES_OVER: f32 = 16.0;
const HOVER: f32 = 0.07;
const LANDING: f32 = 0.2;
const WITHIN_ITS_TAB: f32 = 3.0;
const ABOVE_THE_PAGE: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Kept {
    open: f32,
    each: f32,
    end: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folds {
    scrolled: f32,
    most: f32,
    seen: Option<(Option<TabId>, usize)>,
    kept: Option<Kept>,
    awaited: Option<TabId>,
    page_begins: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
struct Widths {
    open: f32,
    each: f32,
}

#[derive(Clone, Copy, Debug)]
struct Face<'a> {
    part: Part,
    closes: Part,
    name: Option<&'a Name>,
    rect: Rect,
    closing: Option<Rect>,
    is_open: bool,
    is_pointed: bool,
    is_unsaved: bool,
    reached: Option<u8>,
}

impl Folds {
    pub fn awaits(&mut self, tab: Option<TabId>) {
        self.awaited = tab;
    }

    pub fn begin_with_the_page(&mut self, at: Option<f32>) -> bool {
        let has_changed = self.page_begins != at;

        self.page_begins = at;
        has_changed
    }

    pub fn keeps(&mut self, chrome: &Chrome, closed: TabId) {
        let widths = || {
            let settings = chrome.settings.iter().map(|settings| settings.rect.width);

            chrome.tabs.iter().map(|tab| tab.rect.width).chain(settings)
        };
        let (Some(open), Some(each)) = (
            widths().max_by(f32::total_cmp),
            widths().min_by(f32::total_cmp),
        ) else {
            return;
        };
        let last = chrome.tabs.last().filter(|_| chrome.settings.is_none());

        self.kept = Some(Kept {
            open,
            each: if widths().count() == 1 {
                f32::MAX
            } else {
                each
            },
            end: last
                .filter(|last| last.id == closed)
                .map(|last| last.rect.right()),
        });
    }

    pub fn lets_go(&mut self) -> bool {
        self.kept.take().is_some()
    }

    pub fn scroll(&mut self, by: f32) -> bool {
        let scrolled = (self.scrolled + by).clamp(0.0, self.most);
        let has_moved = scrolled != self.scrolled;

        self.scrolled = scrolled;
        has_moved
    }

    fn are_too_many(&self, count: usize, room: f32, measure: &Measure) -> bool {
        let Widths { open, each } = self.widths(count, room, measure);

        open + each * count.saturating_sub(1) as f32 > room
    }

    fn widths(&self, count: usize, room: f32, measure: &Measure) -> Widths {
        const OF_THE_ROOM: f32 = 0.42;
        const LEAST_OPEN: f32 = 150.0;
        const MOST_OPEN: f32 = 220.0;

        let folded = count.saturating_sub(1) as f32;
        let narrowest = measure.of(NARROWEST);
        let least = measure.of(LEAST_OPEN);

        let asked = (room * OF_THE_ROOM)
            .clamp(least, measure.of(MOST_OPEN))
            .min(room);
        let open = (room - folded * narrowest)
            .min(asked)
            .max(least.min(asked))
            .round();
        let each = ((room - open) / folded.max(1.0))
            .floor()
            .clamp(narrowest, measure.of(WIDEST));

        self.kept.map_or(Widths { open, each }, |kept| Widths {
            open: kept.open.min(open),
            each: kept.each.min(each),
        })
    }

    fn scrolled_to(
        &mut self,
        open: (Option<TabId>, usize),
        ends: (f32, f32),
        (shown, whole): (f32, f32),
    ) -> f32 {
        self.most = (whole - shown).max(0.0);

        if self.seen.replace(open) != Some(open) {
            let (start, end) = ends;

            self.scrolled = self.scrolled.min(start).max(end - shown);
        }

        self.scrolled = self.scrolled.clamp(0.0, self.most).round();
        self.scrolled
    }
}

pub fn laid_out(
    tabs: &Tabs,
    window: Rect,
    measure: &Measure,
    look: ChromeLook,
    folds: &mut Folds,
) -> Chrome {
    const LEAST_TO_MOVE_BY: f32 = 30.0;
    const BETWEEN_BUTTONS: f32 = 2.0;
    const BEFORE_THE_PLUS: f32 = 4.0;

    let mut chrome = beside::before_its_tabs(window, measure, look);

    if look.hides_the_tabs {
        return chrome;
    }

    begin_where_the_page_does(&mut chrome, folds.page_begins, measure);

    let height = chrome.whole.height;
    let top = measure.of(ABOVE).round();

    let tall = height - top;
    let Rect {
        x: left,
        width: free,
        ..
    } = chrome.strip;

    let button = chrome.part_rect(Part::OpenTab).unwrap_or_default();
    let count = tabs.open().len() + usize::from(look.has_the_settings);
    let between_buttons = measure.of(BETWEEN_BUTTONS);

    let beside = button.width + between_buttons;

    let room =
        |buttons: f32| (free - buttons * beside - measure.of(LEAST_TO_MOVE_BY)).max(button.width);
    let are_too_many = folds.are_too_many(count, room(1.0), measure);

    let room = room(if are_too_many { 2.0 } else { 1.0 });

    let awaited = folds.awaited.and_then(|awaited| tabs.place_of(awaited));
    let place = awaited.unwrap_or_else(|| beside::place_of_what_is_open(tabs, look));
    let mut widths = folds.widths(count, room, measure);

    let start = widths.each * place as f32;

    if let Some(end) = folds.kept.and_then(|kept| kept.end)
        && place + 1 == count
    {
        widths.open =
            (end + folds.scrolled - left - start).clamp(widths.open, room.max(widths.open));
    }

    let whole = widths.open + widths.each * (count - 1) as f32;
    let shown = whole.min(room);
    let open = (tabs.open().get(place).map(|tab| tab.id), count);

    let scrolled = folds.scrolled_to(open, (start, start + widths.open), (shown, whole));

    let mut at = left - scrolled;

    let mut places = (0..count).map(|number| {
        let width = if number == place {
            widths.open
        } else {
            widths.each
        };
        let rect = Rect::new(at, top, width, tall);
        let can_close = width >= measure.of(ROOM_TO_CLOSE);

        at += width;
        (rect, can_close.then(|| closing_in(rect, measure)))
    });

    chrome.tabs = tabs
        .open()
        .iter()
        .zip(places.by_ref())
        .map(|(tab, (rect, closing))| Placed {
            id: tab.id,
            rect,
            closing,
        })
        .collect();
    chrome.settings = places
        .next()
        .map(|(rect, closing)| SettingsPlaced { rect, closing });
    chrome.strip = Rect {
        width: shown,
        ..chrome.strip
    };
    chrome.is_cut = (scrolled > 0.0, scrolled < folds.most);

    let plus = Rect {
        x: left + shown + measure.of(BEFORE_THE_PLUS),
        y: top + ((tall - button.height) / 2.0).round(),
        ..button
    };

    chrome.puts_the_plus(plus);

    if are_too_many {
        chrome.parts.push((Part::AllTabs, plus.moved(beside, 0.0)));
    }

    chrome
}

fn begin_where_the_page_does(chrome: &mut Chrome, page: Option<f32>, measure: &Measure) {
    const LEAST_ROOM: f32 = 120.0;

    let thin = measure.of(1.0).round().max(1.0);
    let corner = measure.of(CORNER_OF_THE_PAGE).round();
    let strip = chrome.strip;
    let least = measure.of(LEAST_ROOM).min(strip.width);

    let begins = page
        .map(|page| page - thin)
        .filter(|begins| *begins >= strip.x && strip.right() - begins >= least);
    let left = begins.unwrap_or_else(|| strip.x.max(corner + measure.of(FOOT)));

    chrome.strip = Rect {
        x: left,
        width: strip.right() - left,
        ..strip
    };
    chrome.has_a_side = page.is_some();
    chrome.corner_of_the_page = Rect::new(
        page.map_or(-thin, |page| page - thin),
        chrome.whole.bottom(),
        corner,
        corner,
    );
}

fn closing_in(tab: Rect, measure: &Measure) -> Rect {
    let side = measure.of(CLOSING);

    Rect::new(
        tab.right() - side - measure.of(AROUND_THE_CLOSING),
        tab.y + ((tab.height - side) / 2.0).round(),
        side,
        side,
    )
}

fn room_for_the_name(rect: Rect, end: f32, measure: &Measure) -> Rect {
    let left = rect.x + before_a_sign(rect.width, measure) + measure.of(SIGN + AFTER_A_SIGN);

    Rect {
        x: left,
        width: (rect.right() - end - left).max(0.0),
        ..rect
    }
}

fn end_of_the_name(has_an_end: bool, measure: &Measure) -> f32 {
    const AT_THE_END: f32 = 6.0;

    measure.of(if has_an_end {
        CLOSING + 2.0 * AROUND_THE_CLOSING
    } else {
        AT_THE_END
    })
}

fn before_a_sign(width: f32, measure: &Measure) -> f32 {
    ((width - measure.of(SIGN)) / 2.0)
        .clamp(0.0, measure.of(BEFORE_A_SIGN))
        .round()
}

pub fn is_cut(tab: &Tab, rect: Rect, measure: &Measure) -> bool {
    rect.width <= measure.of(ROOM_FOR_A_NAME)
        || measure.width_of(&tab.name().what)
            > room_for_the_name(rect, end_of_the_name(false, measure), measure).width
}

pub fn draw(chrome: &Chrome, seen: &Seen<'_>, on: &mut Sketch<'_>) {
    let bar = on.wear.bar;
    let are_all_shown = chrome.is_cut == (false, false);
    let room = if are_all_shown {
        chrome.whole
    } else {
        chrome.strip
    };

    on.fill(chrome.whole, bar, 0.0);
    on.clip_to(Some(room));
    draw_what_parts(chrome, seen, on);

    if !are_all_shown {
        draw_the_quiet_ones(chrome, seen, on);
        fade_the_ends(chrome, on);
    }

    on.clip_to(None);

    if !chrome.has_a_side {
        draw_the_edge_of_the_page(chrome, on);
    }

    let open = chrome
        .placed(seen.tabs)
        .find(|(tab, _)| seen.is_focused(tab));
    let open_settings = chrome
        .settings
        .filter(|_| seen.look.is_in_the_settings);

    let held = open.is_some_and(|(_, placed)| chrome.is_held(placed));
    let lies = open
        .map(|(_, placed)| placed.rect)
        .or(open_settings.map(|at| at.rect))
        .filter(|_| open.is_none_or(|(tab, _)| chrome.awaited != Some(tab.id)));

    if let Some(lies) = lies {
        let foot = on.of(FOOT);

        on.clip_to(Some(Rect {
            x: chrome.strip.x - foot,
            y: chrome.whole.y,
            width: chrome.strip.width + 2.0 * foot,
            height: chrome.whole.height + chrome.corner_of_the_page.height,
        }));
        lay_the_open_tab(chrome, lies, held, seen, on);
    }

    if are_all_shown {
        on.clip_to(Some(room));
        draw_the_quiet_ones(chrome, seen, on);
    } else if lies.is_none() {
        on.clip_to(Some(room));
    }

    if let Some((tab, placed)) = open {
        draw_a_tab(chrome, tab, placed, seen, on);
    }

    if let Some(settings) = open_settings {
        draw_the_settings(settings, seen, on);
    }

    on.clip_to(None);
    chrome.draw_buttons(on.of(CORNER_WITHIN), bar, seen, on);
}

fn draw_the_quiet_ones(chrome: &Chrome, seen: &Seen<'_>, on: &mut Sketch<'_>) {
    for (tab, placed) in chrome.placed(seen.tabs) {
        if !seen.is_focused(tab) {
            draw_a_tab(chrome, tab, placed, seen, on);
        }
    }

    if let Some(settings) = chrome
        .settings
        .filter(|_| !seen.look.is_in_the_settings)
    {
        draw_the_settings(settings, seen, on);
    }
}

fn lay_the_open_tab(
    chrome: &Chrome,
    rect: Rect,
    is_held: bool,
    seen: &Seen<'_>,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;

    on.moving(Moving::OpenTab {
        who: Glider::Lens,
        rect,
        ground: Tint::solid(seen.ground(&wear)),
        behind: Tint::solid(wear.bar),
        line: Tint::solid(wear.line),
        corner: on.of(CORNER),
        foot: on.of(FOOT).round(),
        thin: on.thin(),
        corner_of_the_page: chrome.corner_of_the_page,
        is_held,
    });
}

fn draw_the_edge_of_the_page(chrome: &Chrome, on: &mut Sketch<'_>) {
    let (bar, line) = (on.wear.bar, on.wear.line);
    let thin = on.thin();
    let corner = chrome.corner_of_the_page;
    let round = corner.width;

    let page = Rect {
        width: 3.0 * round,
        height: 3.0 * round,
        ..corner
    };

    let outer = on.clip_within(corner);

    on.border(page.inset(-round), bar, 2.0 * round, round);
    on.border(page, line, round, thin);
    on.clip_to(outer);

    on.fill(
        Rect {
            x: corner.right(),
            width: chrome.whole.right() - corner.right(),
            height: thin,
            ..corner
        },
        line,
        0.0,
    );
}

fn draw_what_parts(chrome: &Chrome, seen: &Seen<'_>, on: &mut Sketch<'_>) {
    const TALL: f32 = 14.0;

    let is_quiet = |tab: &Tab, placed: &Placed| {
        !seen.is_focused(tab)
            && !seen.is_pointed(tab)
            && !chrome.is_held(placed)
            && chrome.awaited != Some(tab.id)
    };
    let quiet: Vec<(bool, Rect)> = chrome
        .placed(seen.tabs)
        .map(|(tab, placed)| (is_quiet(tab, placed), placed.rect))
        .chain(chrome.settings.map(|settings| {
            (
                !seen.look.is_in_the_settings && !seen.is_at_the_settings(),
                settings.rect,
            )
        }))
        .collect();

    for pair in quiet.windows(2) {
        if let [(true, before), (true, _)] = pair
            && chrome.held.is_none()
        {
            let thin = on.thin();
            let middle = before.centered(thin, on.of(TALL));

            on.fill(
                Rect {
                    x: before.right() - thin,
                    ..middle
                },
                on.wear.line,
                0.0,
            );
        }
    }
}

fn draw_a_tab(chrome: &Chrome, tab: &Tab, placed: &Placed, seen: &Seen<'_>, on: &mut Sketch<'_>) {
    let wear = *on.wear;
    let rect = placed.rect;
    let is_open = seen.is_focused(tab);

    chrome.carry(Entrance::Tab(tab.id), placed, on);

    if chrome.awaited == Some(tab.id) {
        fill_as_it_unfolds(rect, mixed(wear.bar, wear.accent, LANDING), on);
        on.entered();
        return;
    }

    if chrome.is_held(placed) && !is_open {
        const REACH: f32 = 14.0;
        const DEEP: f32 = 0.45;

        on.clip_to(None);
        on.shade(rect, on.of(REACH), DEEP);
        on.fill(rect, wear.bar, on.of(CORNER));
    }

    let face = Face {
        part: Part::Tab(tab.id),
        closes: Part::CloseTab(tab.id),
        name: Some(tab.name()),
        rect,
        closing: placed.closing,
        is_open,
        is_pointed: seen.is_pointed(tab),
        is_unsaved: tab.is_unsaved,
        reached: match tab.state() {
            State::Running(percent) => Some(percent),
            _ => None,
        },
    };

    draw_a_face(&face, seen, on, |sign, colour, behind, on| {
        let state = tab.state();

        if matches!(state, State::Idle | State::Working | State::Running(_)) {
            match chrome.sign_of(tab.id) {
                Some(TabSign::Picture(picture)) => on.picture_amid(sign, on.of(SIGN), picture),
                Some(TabSign::Icon(icon)) => on.icon_within(sign, SIGN, *icon, colour, behind),
                None => on.icon_within(sign, SIGN, Icon::File, colour, behind),
            }
        }

        match state {
            State::Idle | State::Running(_) => {}
            State::Working => draw_that_it_takes_long(tab.id, sign, behind, on),
            state => draw_state(state, sign, behind, on),
        }
    });
    on.entered();
}

fn draw_that_it_takes_long(tab: TabId, sign: Rect, behind: Rgb, on: &mut Sketch<'_>) {
    const SECONDS_BEFORE_IT_IS_LONG: f32 = 0.15;

    on.come(Coming {
        waits: SECONDS_BEFORE_IT_IS_LONG,
        ..Coming::from(Entrance::Of(named(("takes long", tab))), (0.0, 0.0)).at((sign.x, sign.y))
    });
    on.fill(sign.centered(on.of(SIGN), on.of(SIGN)), behind, 0.0);
    draw_state(State::Working, sign, behind, on);
    on.entered();
}

fn draw_the_settings(placed: SettingsPlaced, seen: &Seen<'_>, on: &mut Sketch<'_>) {
    let name = Name {
        what: common::settings().to_owned(),
        ..Name::default()
    };
    let rect = placed.rect;

    on.come(
        Coming::from(Entrance::SettingsTab, (0.0, 0.0))
            .at((rect.x, rect.y))
            .unfolding(rect.width),
    );
    draw_a_face(
        &Face {
            part: Part::SettingsTab,
            closes: Part::LeaveSettings,
            name: Some(&name),
            rect,
            closing: placed.closing,
            is_open: seen.look.is_in_the_settings,
            is_pointed: seen.is_at_the_settings(),
            is_unsaved: false,
            reached: None,
        },
        seen,
        on,
        |sign, colour, behind, on| on.icon_within(sign, SIGN, Icon::Settings, colour, behind),
    );
    on.entered();
}

fn draw_a_face(
    face: &Face<'_>,
    seen: &Seen<'_>,
    on: &mut Sketch<'_>,
    draw_the_sign: impl FnOnce(Rect, Rgb, Rgb, &mut Sketch<'_>),
) {
    let wear = *on.wear;
    let Face {
        rect,
        is_open,
        is_pointed,
        ..
    } = *face;

    let over = mixed(wear.bar, wear.text, HOVER);
    let ground = seen.ground(&wear);
    let lit = Rect {
        height: rect.height - on.of(WITHIN_ITS_TAB + ABOVE_THE_PAGE),
        ..rect.inset(on.of(WITHIN_ITS_TAB))
    };

    let (behind, colour) = match (is_open, is_pointed) {
        (true, _) => (ground, wear.text),
        (false, true) => (over, wear.text),
        (false, false) => (wear.bar, wear.faint),
    };

    glow_as_it_unfolds((face.part, "over"), lit, over, is_pointed && !is_open, on);

    let sign = Rect {
        x: rect.x + before_a_sign(rect.width, on.measure),
        width: on.of(SIGN),
        ..rect
    };

    draw_the_sign(sign, colour, behind, on);

    let has_room = face.closing.is_some();
    let closing = face.closing.filter(|_| is_open || is_pointed);
    let is_dotted = face.is_unsaved && has_room && !is_pointed;

    if rect.width > on.of(ROOM_FOR_A_NAME)
        && let Some(name) = face.name
    {
        let has_an_end = is_dotted || closing.is_some();
        let end = end_of_the_name(has_an_end, on.measure)
            .max(draw_how_far_it_is(face, has_an_end, behind, on));
        let within = room_for_the_name(rect, end, on.measure);

        draw_the_name(name, within, is_open, Ink::of(colour, behind), on);
    }

    if is_dotted {
        on.dot(closing_in(rect, on.measure), UNSAVED, wear.accent);
    } else if let Some(closing) = closing {
        draw_closing(face.closes, closing, behind, seen, on);
    }

    if face.is_unsaved && !has_room {
        draw_the_dot_on_the_sign(sign, behind, on);
    }
}

fn draw_how_far_it_is(face: &Face<'_>, has_an_end: bool, behind: Rgb, on: &mut Sketch<'_>) -> f32 {
    const BEFORE_THE_END: f32 = 12.0;
    const BESIDE_THE_NAME: f32 = 8.0;

    let Some(told) = face.reached.map(beside::running_share) else {
        return 0.0;
    };

    let wide = on.measure.width_of(&told);
    let end = if has_an_end {
        end_of_the_name(true, on.measure) - on.of(AROUND_THE_CLOSING / 2.0)
    } else {
        on.of(BEFORE_THE_END)
    };

    let left = face.rect.right() - end - wide;
    let rest = left - face.rect.x - on.of(BEFORE_A_SIGN + SIGN + AFTER_A_SIGN);

    if rest < on.of(BESIDE_THE_NAME) {
        return 0.0;
    }

    on.left(
        Rect {
            x: left,
            width: wide,
            ..face.rect
        },
        &told,
        Ink::of(on.wear.faint, behind),
    );
    end + wide + on.of(BESIDE_THE_NAME)
}

fn draw_the_dot_on_the_sign(sign: Rect, behind: Rgb, on: &mut Sketch<'_>) {
    const DOT: f32 = 6.0;
    const RING: f32 = 9.0;
    const IN_FROM_THE_END: f32 = 5.0;
    const DOWN: f32 = 5.0;

    let accent = on.wear.accent;
    let corner = Rect {
        x: sign.right() - on.of(IN_FROM_THE_END),
        y: sign.y + sign.height / 2.0,
        width: on.of(DOT),
        height: on.of(DOT),
    }
    .moved(0.0, on.of(DOWN) - on.of(DOT) / 2.0);

    on.dot(corner, RING, behind);
    on.dot(corner, DOT, accent);
}

fn draw_the_name(name: &Name, within: Rect, is_open: bool, ink: Ink, on: &mut Sketch<'_>) {
    const BEFORE_A_FOLDER: f32 = 8.0;

    let wide = on.measure.width_of(&name.what);

    if wide > within.width {
        let outer = on.clip_within(within);

        on.left(
            Rect {
                width: wide,
                ..within
            },
            &name.what,
            ink,
        );
        on.clip_to(outer);
        fade_the_end(within, ink.behind, on);
        return;
    }

    on.left(within, &name.what, ink);

    let after = wide + on.of(BEFORE_A_FOLDER);
    let folder = name.folder.as_deref().filter(|folder| {
        is_open && within.width - after >= on.measure.width_as(crate::Size::Small, false, folder)
    });

    if let Some(folder) = folder {
        on.left(
            Rect {
                x: within.x + after,
                width: within.width - after,
                ..within
            },
            folder,
            Ink::of(on.wear.faint, ink.behind).small(),
        );
    }
}

fn fade_the_end(within: Rect, behind: Rgb, on: &mut Sketch<'_>) {
    let over = on.of(FADES_OVER).min(within.width);
    let within_its_line = on.of(WITHIN_ITS_TAB);

    fade(
        Rect {
            x: within.right() - over,
            y: within.y + within_its_line,
            width: over,
            height: within.height - 2.0 * within_its_line,
        },
        behind,
        false,
        on,
    );
}

fn fade_the_ends(chrome: &Chrome, on: &mut Sketch<'_>) {
    const OVER: f32 = 26.0;

    let bar = on.wear.bar;
    let wide = on.of(OVER);
    let (starts_before, ends_after) = chrome.is_cut;

    if starts_before {
        fade(
            Rect {
                width: wide,
                ..chrome.strip
            },
            bar,
            true,
            on,
        );
    }

    if ends_after {
        fade(
            Rect {
                x: chrome.strip.right() - wide,
                width: wide,
                ..chrome.strip
            },
            bar,
            false,
            on,
        );
    }
}

fn fade(over: Rect, behind: Rgb, is_thick_first: bool, on: &mut Sketch<'_>) {
    const STEPS: usize = 12;

    let left = |step: usize| (over.x + over.width * step as f32 / STEPS as f32).round();

    for step in 0..STEPS {
        let share = (step as f32 + 1.0) / STEPS as f32;
        let opacity = if is_thick_first {
            1.0 - share + 1.0 / STEPS as f32
        } else {
            share
        };

        on.faded(
            Rect {
                x: left(step),
                width: left(step + 1) - left(step),
                ..over
            },
            behind,
            opacity,
            0.0,
        );
    }
}

fn fill_as_it_unfolds(rect: Rect, colour: Rgb, on: &mut Sketch<'_>) {
    on.moving(Moving::Unfolding {
        who: None,
        rect,
        tint: Tint::solid(colour),
        radius: on.of(CORNER_WITHIN),
        is_on: true,
    });
}

fn glow_as_it_unfolds(
    who: impl std::hash::Hash,
    rect: Rect,
    colour: Rgb,
    is_on: bool,
    on: &mut Sketch<'_>,
) {
    on.moving(Moving::Unfolding {
        who: Some(named(who)),
        rect,
        tint: Tint::solid(colour),
        radius: on.of(CORNER_WITHIN),
        is_on,
    });
}
