use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::Serialize;
use toml_edit::{
    Array, ArrayOfTables, DocumentMut, Item, Table, Value,
    ser::{ValueSerializer, to_document},
};
use vde_core::{Edge, Turn};
use vde_theme::Appearance;

use crate::{
    Codec, DeviceSound, Does, Hearing, Magnifier, Numbered, Numbers, OwnText, Panel, Part, Power,
    Rule, Settings, SideBySide, VERSION,
    error::{Error, Result},
    gamepads::{AxisRange, StickSettings, TriggerRange, TriggerSettings},
    lock::Lock,
    macros::{MAX_MACROS, Macro, MacroRepeat, MacroStep, MacroTrigger},
    screens::{ColourRange, Screen, Varies, turning},
    settings::place,
    tablets::DrawingTablet,
    understood::{keep_what_was_skipped, understood},
    weather::{Deep, Degrees, Fast, Weather, WeatherPlace},
};

impl Settings {
    pub fn change(change: impl FnOnce(&mut Self)) -> Result<Self> {
        Self::change_at(&place()?, change)
    }

    pub fn change_at(path: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        Lock::on(path)?.change(change)
    }

    pub(crate) fn write(&self, path: &Path) -> Result<()> {
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let before = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(source) if source.kind() == io::ErrorKind::NotFound => String::new(),
            Err(source) => return Err(Error::Read { path, source }),
        };

        let after = self.edited(&path, &before)?;

        if after == before {
            return Ok(());
        }

        replaced(&path, &after).map_err(|source| Error::Write { path, source })
    }

    pub(crate) fn edited(&self, path: &Path, text: &str) -> Result<String> {
        let written: DocumentMut = text.parse().map_err(|source| Error::Edit {
            path: path.to_path_buf(),
            source: Box::new(source),
        })?;
        let mut changed = self.put_into(written.clone());

        if let Ok((before, skipped)) = understood::<Self>(text)
            && !skipped.is_empty()
        {
            let untouched = before.put_into(written.clone());

            keep_what_was_skipped(&skipped, &written, &untouched, &mut changed);
        }

        Ok(changed.to_string())
    }

    fn put_into(&self, mut file: DocumentMut) -> DocumentMut {
        let usual = Self::default();
        let of_its_look = SideBySide::of(self.side_by_side.look);
        let keyboard = &self.keyboard;
        let said = |text: &str| (!text.is_empty()).then(|| Value::from(text));

        let told = [
            (
                ["", "appearance"],
                (self.appearance != usual.appearance)
                    .then(|| Value::from(name_of_a_look(self.appearance))),
            ),
            (["", "accent"], unless_usual(&self.accent, &usual.accent)),
            (["", "satin"], unless_usual(&self.is_satin, &usual.is_satin)),
            (
                ["", "language"],
                self.language.map(|language| language.code().into()),
            ),
            (
                ["", "task-manager"],
                self.task_manager.as_deref().and_then(said),
            ),
            (
                ["", "colours-for-all"],
                unless_usual(&self.dresses_others, &usual.dresses_others),
            ),
            (
                ["wallpaper", "accent"],
                self.wallpaper
                    .accent
                    .map(|accent| accent.to_string().into()),
            ),
            (
                ["keyboard", "layout"],
                keyboard.layout.as_deref().and_then(said),
            ),
            (["keyboard", "variant"], said(&keyboard.variant)),
            (
                ["keyboard", "options"],
                (!keyboard.options.is_empty())
                    .then(|| Value::Array(Array::from_iter(&keyboard.options))),
            ),
            (
                ["windows", "title-bars"],
                unless_usual(&self.windows.title_bars, &usual.windows.title_bars),
            ),
            (
                ["windows", "icons"],
                unless_usual(&self.windows.shows_icons, &usual.windows.shows_icons),
            ),
            (
                ["windows", "buttons"],
                unless_usual(&self.windows.buttons, &usual.windows.buttons),
            ),
            (
                ["windows", "double-click"],
                unless_usual(&self.windows.double_click, &usual.windows.double_click),
            ),
            (
                ["windows", "middle-click"],
                unless_usual(&self.windows.middle_click, &usual.windows.middle_click),
            ),
            (
                ["windows", "right-click"],
                unless_usual(&self.windows.right_click, &usual.windows.right_click),
            ),
            (
                ["windows", "switcher"],
                unless_usual(&self.windows.switcher, &usual.windows.switcher),
            ),
            (
                ["windows", "x11-scale"],
                unless_usual(&self.windows.x11_scale, &usual.windows.x11_scale),
            ),
            (
                ["windows", "typing"],
                unless_usual(&self.windows.typing, &usual.windows.typing),
            ),
            (
                ["windows", "typing-after"],
                unless_usual(&self.windows.typing_after, &usual.windows.typing_after),
            ),
            (
                ["windows", "comes-forward"],
                unless_usual(&self.windows.comes_forward, &usual.windows.comes_forward),
            ),
            (
                ["session", "without"],
                unless_usual(&self.session.without, &usual.session.without),
            ),
            (
                ["session", "closes-an-app-for-memory"],
                unless_usual(
                    &self.session.closes_an_app_for_memory,
                    &usual.session.closes_an_app_for_memory,
                ),
            ),
            (
                ["windows", "come-back"],
                unless_usual(&self.windows.come_back, &usual.windows.come_back),
            ),
            (
                ["windows", "open-on-the-main-screen"],
                unless_usual(
                    &self.windows.open_on_the_main_screen,
                    &usual.windows.open_on_the_main_screen,
                ),
            ),
            (
                ["windows", "arranged"],
                unless_usual(&self.windows.are_arranged, &usual.windows.are_arranged),
            ),
            (
                ["side-by-side", "look"],
                unless_usual(&self.side_by_side.look, &usual.side_by_side.look),
            ),
            (
                ["side-by-side", "gap"],
                unless_usual(&self.side_by_side.gap, &of_its_look.gap),
            ),
            (
                ["side-by-side", "corners"],
                unless_usual(&self.side_by_side.corners, &of_its_look.corners),
            ),
            (
                ["side-by-side", "marked"],
                unless_usual(
                    &self.side_by_side.marks_the_used,
                    &of_its_look.marks_the_used,
                ),
            ),
            (
                ["side-by-side", "paler"],
                unless_usual(
                    &self.side_by_side.others_are_paler_by,
                    &of_its_look.others_are_paler_by,
                ),
            ),
            (
                ["side-by-side", "title-bars"],
                unless_usual(
                    &self.side_by_side.has_title_bars,
                    &of_its_look.has_title_bars,
                ),
            ),
            (
                ["windows", "darkens-unused"],
                unless_usual(&self.windows.darkens_unused, &usual.windows.darkens_unused),
            ),
            (
                ["corners", "top-left"],
                unless_usual(&self.corners.top_left, &usual.corners.top_left),
            ),
            (
                ["corners", "top-right"],
                unless_usual(&self.corners.top_right, &usual.corners.top_right),
            ),
            (
                ["corners", "bottom-left"],
                unless_usual(&self.corners.bottom_left, &usual.corners.bottom_left),
            ),
            (
                ["corners", "bottom-right"],
                unless_usual(&self.corners.bottom_right, &usual.corners.bottom_right),
            ),
            (
                ["panel", "edge"],
                (self.panel.edge != usual.panel.edge)
                    .then(|| Value::from(name_of_an_edge(self.panel.edge))),
            ),
            (
                ["panel", "screen"],
                unless_usual(&self.panel.screen, &usual.panel.screen),
            ),
            (
                ["panel", "everywhere"],
                unless_usual(&self.panel.is_everywhere, &usual.panel.is_everywhere),
            ),
            (
                ["panel", "own-windows"],
                unless_usual(
                    &self.panel.shows_only_its_windows,
                    &usual.panel.shows_only_its_windows,
                ),
            ),
            (
                ["panel", "thickness"],
                unless_usual(&self.panel.thickness, &usual.panel.thickness),
            ),
            (
                ["panel", "floating"],
                unless_usual(&self.panel.floats, &usual.panel.floats),
            ),
            (
                ["panel", "makes-way"],
                unless_usual(&self.panel.makes_way, &usual.panel.makes_way),
            ),
            (
                ["panel", "hiding"],
                unless_usual(&self.panel.hides, &usual.panel.hides),
            ),
            (
                ["panel", "buttons"],
                unless_usual(&self.panel.buttons, &usual.panel.buttons),
            ),
            (
                ["panel", "stacked"],
                unless_usual(&self.panel.is_stacked, &usual.panel.is_stacked),
            ),
            (
                ["panel", "previews"],
                unless_usual(&self.panel.shows_previews, &usual.panel.shows_previews),
            ),
            (
                ["panel", "pinned"],
                unless_usual(&self.panel.pinned, &usual.panel.pinned),
            ),
            (
                ["panel", "put-away"],
                unless_usual(&self.panel.put_away, &usual.panel.put_away),
            ),
            (
                ["panel", "never-shown"],
                unless_usual(&self.panel.never_shown, &usual.panel.never_shown),
            ),
            (
                ["panel", "icon-order"],
                unless_usual(&self.panel.icon_order, &usual.panel.icon_order),
            ),
            (
                ["panel", "parts"],
                unless_usual(&self.panel.parts, &usual.panel.parts),
            ),
            (
                ["panel", "removed"],
                self.panel
                    .removed
                    .as_ref()
                    .map(|removed| names_of_the_items(removed)),
            ),
            (
                ["panel", "desktops-as"],
                unless_usual(&self.panel.desks_look, &usual.panel.desks_look),
            ),
            (
                ["panel", "progress-as"],
                unless_usual(&self.panel.progress_look, &usual.panel.progress_look),
            ),
            (
                ["panel", "locked"],
                unless_usual(&self.panel.is_locked, &usual.panel.is_locked),
            ),
            (
                ["desktops", "count"],
                unless_usual(&self.desks.count, &usual.desks.count),
            ),
            (
                ["desktops", "names"],
                unless_usual(&self.desks.names, &usual.desks.names),
            ),
            (
                ["desktops", "each-screen-its-own"],
                unless_usual(&self.desks.are_apart, &usual.desks.are_apart),
            ),
            (
                ["desktops", "follow-the-window"],
                unless_usual(
                    &self.desks.follows_the_window,
                    &usual.desks.follows_the_window,
                ),
            ),
            (
                ["start", "opens"],
                unless_usual(&self.start.opens, &usual.start.opens),
            ),
            (["start", "lists"], None),
            (["start", "most-used"], None),
            (
                ["start", "opens-with"],
                unless_usual(&self.start.opens_with, &usual.start.opens_with),
            ),
            (
                ["start", "pages"],
                unless_usual(&self.start.pages, &usual.start.pages),
            ),
            (
                ["start", "parts"],
                unless_usual(&self.start.parts, &usual.start.parts),
            ),
            (
                ["start", "sidebar"],
                unless_usual(&self.start.has_a_sidebar, &usual.start.has_a_sidebar),
            ),
            (
                ["start", "position"],
                unless_usual(&self.start.stands, &usual.start.stands),
            ),
            (
                ["start", "places"],
                unless_usual(&self.start.places, &usual.start.places),
            ),
            (
                ["start", "buttons"],
                unless_usual(&self.start.buttons, &usual.start.buttons),
            ),
            (
                ["quick-menu", "parts"],
                unless_usual(&self.quick_menu.parts, &usual.quick_menu.parts),
            ),
            (
                ["quick-menu", "tiles"],
                unless_usual(&self.quick_menu.tiles, &usual.quick_menu.tiles),
            ),
            (
                ["quick-menu", "small"],
                unless_usual(&self.quick_menu.small, &usual.quick_menu.small),
            ),
            (
                ["quick-menu", "large"],
                unless_usual(&self.quick_menu.large, &usual.quick_menu.large),
            ),
            (
                ["start", "most-used-count"],
                unless_usual(&self.start.most_used, &usual.start.most_used),
            ),
            (
                ["start", "recent-files"],
                unless_usual(&self.start.recent_files, &usual.start.recent_files),
            ),
            (
                ["start", "pinned"],
                unless_usual(&self.start.pinned, &usual.start.pinned),
            ),
            (
                ["start", "width"],
                unless_usual(&self.start.width, &usual.start.width),
            ),
            (
                ["start", "height"],
                unless_usual(&self.start.height, &usual.start.height),
            ),
            (["text", "font"], self.text.font.as_deref().and_then(said)),
            (
                ["text", "fixed-font"],
                self.text.fixed_font.as_deref().and_then(said),
            ),
            (
                ["text", "size"],
                unless_usual(&self.text.size, &usual.text.size),
            ),
            (
                ["text", "fixed-size"],
                self.text.fixed_size.map(Value::from),
            ),
            (
                ["text", "letter-spacing"],
                unless_usual(&self.text.letter_spacing, &usual.text.letter_spacing),
            ),
            (
                ["text", "line-spacing"],
                unless_usual(&self.text.line_spacing, &usual.text.line_spacing),
            ),
            (
                ["icons", "theme"],
                self.icons.theme.as_deref().and_then(said),
            ),
            (
                ["icons", "folders"],
                unless_usual(&self.icons.folders, &usual.icons.folders),
            ),
            (
                ["pointer", "theme"],
                self.pointer.theme.as_deref().and_then(said),
            ),
            (
                ["pointer", "size"],
                self.pointer.size.map(|size| i64::from(size).into()),
            ),
            (
                ["keyboard", "repeats-after"],
                unless_usual(&self.keyboard.repeats_after, &usual.keyboard.repeats_after),
            ),
            (
                ["keyboard", "repeats-a-second"],
                unless_usual(
                    &self.keyboard.repeats_a_second,
                    &usual.keyboard.repeats_a_second,
                ),
            ),
            (
                ["keyboard", "numbers"],
                unless_usual(&self.keyboard.locks_numbers, &usual.keyboard.locks_numbers),
            ),
            (
                ["pointer", "speed"],
                unless_usual(&self.pointer.speed, &usual.pointer.speed),
            ),
            (
                ["pointer", "pace"],
                unless_usual(&self.pointer.pace, &usual.pointer.pace),
            ),
            (
                ["pointer", "scroll-speed"],
                unless_usual(&self.pointer.scroll_speed, &usual.pointer.scroll_speed),
            ),
            (
                ["pointer", "natural-scrolling"],
                unless_usual(
                    &self.pointer.scrolls_naturally,
                    &usual.pointer.scrolls_naturally,
                ),
            ),
            (
                ["pointer", "left-handed"],
                unless_usual(&self.pointer.is_left_handed, &usual.pointer.is_left_handed),
            ),
            (
                ["pointer", "middle-button-scrolls"],
                unless_usual(
                    &self.pointer.scrolls_with_the_middle_held,
                    &usual.pointer.scrolls_with_the_middle_held,
                ),
            ),
            (
                ["touchpad", "on"],
                unless_usual(&self.touchpad.is_on, &usual.touchpad.is_on),
            ),
            (
                ["touchpad", "speed"],
                unless_usual(&self.touchpad.speed, &usual.touchpad.speed),
            ),
            (
                ["touchpad", "pace"],
                unless_usual(&self.touchpad.pace, &usual.touchpad.pace),
            ),
            (
                ["touchpad", "scroll-speed"],
                unless_usual(&self.touchpad.scroll_speed, &usual.touchpad.scroll_speed),
            ),
            (
                ["touchpad", "natural-scrolling"],
                unless_usual(
                    &self.touchpad.scrolls_naturally,
                    &usual.touchpad.scrolls_naturally,
                ),
            ),
            (
                ["touchpad", "taps"],
                unless_usual(&self.touchpad.taps, &usual.touchpad.taps),
            ),
            (
                ["touchpad", "drags-after-a-tap"],
                unless_usual(
                    &self.touchpad.drags_after_a_tap,
                    &usual.touchpad.drags_after_a_tap,
                ),
            ),
            (
                ["touchpad", "clicks"],
                unless_usual(&self.touchpad.clicks, &usual.touchpad.clicks),
            ),
            (
                ["touchpad", "rests-while-typing"],
                unless_usual(
                    &self.touchpad.rests_while_typing,
                    &usual.touchpad.rests_while_typing,
                ),
            ),
            (
                ["motion", "on"],
                unless_usual(&self.motion.is_on, &usual.motion.is_on),
            ),
            (
                ["motion", "speed"],
                unless_usual(&self.motion.speed, &usual.motion.speed),
            ),
            (
                ["motion", "style"],
                unless_usual(&self.motion.style, &usual.motion.style),
            ),
            (
                ["motion", "windows"],
                unless_usual(&self.motion.windows, &usual.motion.windows),
            ),
            (
                ["motion", "windows-last"],
                unless_usual(&self.motion.windows_last, &usual.motion.windows_last),
            ),
            (
                ["motion", "windows-close"],
                unless_usual(&self.motion.windows_close, &usual.motion.windows_close),
            ),
            (
                ["motion", "windows-close-last"],
                unless_usual(
                    &self.motion.windows_close_last,
                    &usual.motion.windows_close_last,
                ),
            ),
            (
                ["motion", "windows-curve"],
                unless_usual(&self.motion.windows_curve, &usual.motion.windows_curve),
            ),
            (
                ["motion", "sizes"],
                unless_usual(&self.motion.sizes_move, &usual.motion.sizes_move),
            ),
            (
                ["motion", "sizes-last"],
                unless_usual(&self.motion.sizes_last, &usual.motion.sizes_last),
            ),
            (
                ["motion", "sizes-curve"],
                unless_usual(&self.motion.sizes_curve, &usual.motion.sizes_curve),
            ),
            (
                ["motion", "desktops"],
                unless_usual(&self.motion.desktops, &usual.motion.desktops),
            ),
            (
                ["motion", "desktops-last"],
                unless_usual(&self.motion.desktops_last, &usual.motion.desktops_last),
            ),
            (
                ["motion", "desktops-curve"],
                unless_usual(&self.motion.desktops_curve, &usual.motion.desktops_curve),
            ),
            (
                ["motion", "menus"],
                unless_usual(&self.motion.menus, &usual.motion.menus),
            ),
            (
                ["motion", "menus-last"],
                unless_usual(&self.motion.menus_last, &usual.motion.menus_last),
            ),
            (
                ["motion", "menus-close"],
                unless_usual(&self.motion.menus_close, &usual.motion.menus_close),
            ),
            (
                ["motion", "menus-close-last"],
                unless_usual(
                    &self.motion.menus_close_last,
                    &usual.motion.menus_close_last,
                ),
            ),
            (
                ["motion", "menus-curve"],
                unless_usual(&self.motion.menus_curve, &usual.motion.menus_curve),
            ),
            (
                ["motion", "notices"],
                unless_usual(&self.motion.notices, &usual.motion.notices),
            ),
            (
                ["motion", "notices-last"],
                unless_usual(&self.motion.notices_last, &usual.motion.notices_last),
            ),
            (
                ["motion", "notices-close"],
                unless_usual(&self.motion.notices_close, &usual.motion.notices_close),
            ),
            (
                ["motion", "notices-close-last"],
                unless_usual(
                    &self.motion.notices_close_last,
                    &usual.motion.notices_close_last,
                ),
            ),
            (
                ["motion", "notices-curve"],
                unless_usual(&self.motion.notices_curve, &usual.motion.notices_curve),
            ),
            (
                ["motion", "curve"],
                unless_usual(&self.motion.curve, &usual.motion.curve),
            ),
            (
                ["glass", "on"],
                unless_usual(&self.glass.is_on, &usual.glass.is_on),
            ),
            (
                ["glass", "blur"],
                unless_usual(&self.glass.blur, &usual.glass.blur),
            ),
            (
                ["glass", "see-through"],
                unless_usual(&self.glass.see_through, &usual.glass.see_through),
            ),
            (
                ["glass", "grain"],
                unless_usual(&self.glass.grain, &usual.glass.grain),
            ),
            (
                ["glass", "taskbar"],
                unless_usual(&self.glass.taskbar, &usual.glass.taskbar),
            ),
            (
                ["glass", "cards"],
                unless_usual(&self.glass.cards, &usual.glass.cards),
            ),
            (
                ["glass", "menus"],
                unless_usual(&self.glass.menus, &usual.glass.menus),
            ),
            (
                ["glass", "notifications"],
                unless_usual(&self.glass.notifications, &usual.glass.notifications),
            ),
            (
                ["glass", "search"],
                unless_usual(&self.glass.search, &usual.glass.search),
            ),
            (
                ["notifications", "corner"],
                unless_usual(&self.notifications.corner, &usual.notifications.corner),
            ),
            (
                ["notifications", "at-most"],
                unless_usual(&self.notifications.at_most, &usual.notifications.at_most),
            ),
            (
                ["notifications", "seconds"],
                unless_usual(&self.notifications.seconds, &usual.notifications.seconds),
            ),
            (
                ["keys", "super-alone"],
                unless_usual(&self.keys.super_alone, &usual.keys.super_alone),
            ),
            (
                ["keys", "super-scroll"],
                unless_usual(&self.keys.super_scroll, &usual.keys.super_scroll),
            ),
            (
                ["notifications", "quiet"],
                unless_usual(&self.notifications.is_quiet, &usual.notifications.is_quiet),
            ),
            (
                ["notifications", "quiet-while-filmed"],
                unless_usual(
                    &self.notifications.quiet_while_filmed,
                    &usual.notifications.quiet_while_filmed,
                ),
            ),
            (
                ["notifications", "quiet-in-full-screen"],
                unless_usual(
                    &self.notifications.quiet_in_full_screen,
                    &usual.notifications.quiet_in_full_screen,
                ),
            ),
            (
                ["notifications", "silenced"],
                unless_usual(&self.notifications.silenced, &usual.notifications.silenced),
            ),
            (
                ["notifications", "sounds"],
                unless_usual(&self.notifications.sounds, &usual.notifications.sounds),
            ),
            (
                ["notifications", "sound-theme"],
                self.notifications.sound_theme.as_deref().and_then(said),
            ),
            (
                ["vpn", "trusted"],
                unless_usual(&self.vpn.trusted, &usual.vpn.trusted),
            ),
            (
                ["rest", "darkens-after"],
                unless_usual(&self.rest.darkens_after, &usual.rest.darkens_after),
            ),
            (
                ["rest", "darkens-after-on-battery"],
                self.rest
                    .darkens_after_on_battery
                    .map(|minutes| i64::from(minutes).into()),
            ),
            (
                ["time", "hours"],
                unless_usual(&self.time.hours, &usual.time.hours),
            ),
            (
                ["time", "week-begins"],
                unless_usual(&self.time.week_begins, &usual.time.week_begins),
            ),
            (
                ["rest", "locks"],
                unless_usual(&self.rest.locks, &usual.rest.locks),
            ),
            (
                ["rest", "locks-when-left"],
                unless_usual(&self.rest.locks_when_left, &usual.rest.locks_when_left),
            ),
            (
                ["rest", "finger-opens"],
                unless_usual(&self.rest.finger_opens, &usual.rest.finger_opens),
            ),
            (
                ["rest", "shows-what-plays"],
                unless_usual(&self.rest.shows_what_plays, &usual.rest.shows_what_plays),
            ),
            (
                ["rest", "sleeps-on-battery"],
                unless_usual(&self.rest.sleeps_on_battery, &usual.rest.sleeps_on_battery),
            ),
            (
                ["rest", "sleeps-on-power"],
                unless_usual(&self.rest.sleeps_on_power, &usual.rest.sleeps_on_power),
            ),
            (
                ["rest", "when-empty"],
                unless_usual(&self.rest.when_empty, &usual.rest.when_empty),
            ),
            (
                ["rest", "lid"],
                unless_usual(&self.rest.lid, &usual.rest.lid),
            ),
            (
                ["rest", "ignores-lid-with-screen"],
                unless_usual(
                    &self.rest.ignores_lid_with_screen,
                    &usual.rest.ignores_lid_with_screen,
                ),
            ),
            (
                ["clipboard", "keeps"],
                unless_usual(&self.clipboard.keeps, &usual.clipboard.keeps),
            ),
            (
                ["clipboard", "pastes"],
                unless_usual(&self.clipboard.pastes, &usual.clipboard.pastes),
            ),
            (
                ["clipboard", "offers-downloads"],
                unless_usual(
                    &self.clipboard.offers_downloads,
                    &usual.clipboard.offers_downloads,
                ),
            ),
            (
                ["captures", "asks"],
                unless_usual(&self.captures.asks, &usual.captures.asks),
            ),
            (
                ["captures", "recordings"],
                self.captures
                    .recordings
                    .as_deref()
                    .and_then(Path::to_str)
                    .and_then(said),
            ),
            (
                ["powers", "unknown"],
                unless_usual(&self.powers.unknown, &usual.powers.unknown),
            ),
            (
                ["keyring", "asks"],
                unless_usual(&self.keyring.asks, &usual.keyring.asks),
            ),
            (
                ["keyring", "locks-with-the-screen"],
                unless_usual(
                    &self.keyring.locks_with_the_screen,
                    &usual.keyring.locks_with_the_screen,
                ),
            ),
            (
                ["keyring", "locks-after"],
                unless_usual(&self.keyring.locks_after, &usual.keyring.locks_after),
            ),
            (
                ["files", "arranged"],
                unless_usual(&self.files.arranged, &usual.files.arranged),
            ),
            (
                ["files", "sorted"],
                unless_usual(&self.files.sorted, &usual.files.sorted),
            ),
            (
                ["files", "falling"],
                unless_usual(&self.files.is_falling, &usual.files.is_falling),
            ),
            (
                ["files", "folders-first"],
                unless_usual(
                    &self.files.puts_folders_first,
                    &usual.files.puts_folders_first,
                ),
            ),
            (
                ["files", "hidden-last"],
                unless_usual(&self.files.puts_hidden_last, &usual.files.puts_hidden_last),
            ),
            (
                ["files", "hidden"],
                unless_usual(&self.files.shows_hidden, &usual.files.shows_hidden),
            ),
            (
                ["files", "previews"],
                unless_usual(&self.files.shows_previews, &usual.files.shows_previews),
            ),
            (
                ["files", "photos-by-day"],
                unless_usual(
                    &self.files.groups_photos_by_day,
                    &usual.files.groups_photos_by_day,
                ),
            ),
            (
                ["files", "icon-size"],
                unless_usual(&self.files.icon_size, &usual.files.icon_size),
            ),
            (
                ["files", "row-size"],
                unless_usual(&self.files.row_size, &usual.files.row_size),
            ),
            (
                ["files", "sidebar"],
                unless_usual(&self.files.sidebar, &usual.files.sidebar),
            ),
            (
                ["files", "columns"],
                unless_usual(&self.files.columns, &usual.files.columns),
            ),
            (
                ["files", "column-widths"],
                unless_usual(&self.files.column_widths, &usual.files.column_widths),
            ),
            (
                ["files", "side-parts"],
                unless_usual(&self.files.side_parts, &usual.files.side_parts),
            ),
            (
                ["files", "side-order"],
                unless_usual(&self.files.side_order, &usual.files.side_order),
            ),
            (
                ["files", "side-hidden"],
                unless_usual(&self.files.side_hidden, &usual.files.side_hidden),
            ),
            (
                ["files", "menu"],
                unless_usual(&self.files.menu, &usual.files.menu),
            ),
            (
                ["settings", "sidebar"],
                unless_usual(&self.preferences.sidebar, &usual.preferences.sidebar),
            ),
            (
                ["editor", "wraps"],
                unless_usual(&self.editor.wraps, &usual.editor.wraps),
            ),
            (
                ["editor", "numbers"],
                unless_usual(&self.editor.is_numbered, &usual.editor.is_numbered),
            ),
            (
                ["editor", "zoom"],
                unless_usual(&self.editor.zoom, &usual.editor.zoom),
            ),
            (
                ["editor", "tab-width"],
                unless_usual(&self.editor.tab_width, &usual.editor.tab_width),
            ),
            (
                ["editor", "spaces"],
                unless_usual(&self.editor.uses_spaces, &usual.editor.uses_spaces),
            ),
            (
                ["pdf", "colours"],
                unless_usual(&self.pdf.colours, &usual.pdf.colours),
            ),
            (["pdf", "fit"], unless_usual(&self.pdf.fit, &usual.pdf.fit)),
            (
                ["pdf", "layout"],
                unless_usual(&self.pdf.layout, &usual.pdf.layout),
            ),
            (
                ["pdf", "continues"],
                unless_usual(
                    &self.pdf.goes_on_where_it_was,
                    &usual.pdf.goes_on_where_it_was,
                ),
            ),
            (
                ["terminal", "zoom"],
                unless_usual(&self.terminal.zoom, &usual.terminal.zoom),
            ),
            (
                ["terminal", "colours"],
                unless_usual(&self.terminal.colours, &usual.terminal.colours),
            ),
            (
                ["terminal", "cursor"],
                unless_usual(&self.terminal.cursor, &usual.terminal.cursor),
            ),
            (
                ["terminal", "scrollback"],
                unless_usual(
                    &self.terminal.scrollback_lines,
                    &usual.terminal.scrollback_lines,
                ),
            ),
            (
                ["terminal", "restores"],
                unless_usual(&self.terminal.restores, &usual.terminal.restores),
            ),
            (
                ["terminal", "cursor-blinks"],
                unless_usual(&self.terminal.cursor_blinks, &usual.terminal.cursor_blinks),
            ),
            (
                ["terminal", "weight"],
                unless_usual(&self.terminal.weight, &usual.terminal.weight),
            ),
            (
                ["terminal", "ligatures"],
                unless_usual(&self.terminal.ligatures, &usual.terminal.ligatures),
            ),
            (
                ["terminal", "padding"],
                unless_usual(&self.terminal.padding, &usual.terminal.padding),
            ),
            (
                ["terminal", "shell"],
                unless_usual(&self.terminal.shell, &usual.terminal.shell),
            ),
            (
                ["terminal", "bell"],
                unless_usual(&self.terminal.rings, &usual.terminal.rings),
            ),
            (
                ["terminal", "copy-on-select"],
                unless_usual(
                    &self.terminal.copies_on_select,
                    &usual.terminal.copies_on_select,
                ),
            ),
            (
                ["terminal", "apps-can-copy"],
                unless_usual(
                    &self.terminal.lets_programs_copy,
                    &usual.terminal.lets_programs_copy,
                ),
            ),
            (
                ["terminal", "right-click"],
                unless_usual(&self.terminal.right_click, &usual.terminal.right_click),
            ),
            (
                ["terminal", "asks-before-closing"],
                unless_usual(
                    &self.terminal.asks_before_closing,
                    &usual.terminal.asks_before_closing,
                ),
            ),
            (
                ["terminal", "tabs"],
                unless_usual(&self.terminal.tabs, &usual.terminal.tabs),
            ),
            (
                ["terminal", "sidebar"],
                unless_usual(&self.terminal.sidebar, &usual.terminal.sidebar),
            ),
            (
                ["tasks", "each-core"],
                unless_usual(&self.tasks.shows_each_core, &usual.tasks.shows_each_core),
            ),
            (
                ["pictures", "adjusted"],
                unless_usual(&self.pictures.is_adjusted, &usual.pictures.is_adjusted),
            ),
            (
                ["pictures", "afterwards"],
                unless_usual(&self.pictures.afterwards, &usual.pictures.afterwards),
            ),
            (
                ["pictures", "name"],
                unless_usual(&self.pictures.name, &usual.pictures.name),
            ),
            (
                ["pictures", "delay"],
                unless_usual(&self.pictures.delay, &usual.pictures.delay),
            ),
            (
                ["pictures", "pointer"],
                unless_usual(
                    &self.pictures.shows_the_pointer,
                    &usual.pictures.shows_the_pointer,
                ),
            ),
            (
                ["pictures", "told"],
                unless_usual(&self.pictures.is_told, &usual.pictures.is_told),
            ),
            (
                ["pictures", "tools"],
                unless_usual(&self.pictures.tools, &usual.pictures.tools),
            ),
            (
                ["pictures", "colour"],
                unless_usual(&self.pictures.colour, &usual.pictures.colour),
            ),
            (
                ["pictures", "stroke"],
                unless_usual(&self.pictures.stroke, &usual.pictures.stroke),
            ),
            (
                ["pictures", "filling"],
                unless_usual(&self.pictures.filling, &usual.pictures.filling),
            ),
            (
                ["pictures", "rounded"],
                unless_usual(&self.pictures.is_rounded, &usual.pictures.is_rounded),
            ),
            (
                ["pictures", "dashed"],
                unless_usual(&self.pictures.is_dashed, &usual.pictures.is_dashed),
            ),
            (
                ["pictures", "text-size"],
                unless_usual(&self.pictures.text_size, &usual.pictures.text_size),
            ),
            (
                ["pictures", "bold"],
                unless_usual(&self.pictures.is_bold, &usual.pictures.is_bold),
            ),
            (
                ["pictures", "backing"],
                unless_usual(&self.pictures.backing, &usual.pictures.backing),
            ),
            (
                ["pictures", "recent"],
                unless_usual(&self.pictures.recent, &usual.pictures.recent),
            ),
            (
                ["pictures", "file"],
                unless_usual(&self.pictures.file, &usual.pictures.file),
            ),
            (
                ["pictures", "last-part"],
                self.pictures
                    .last_part
                    .as_ref()
                    .and_then(|last| last.serialize(ValueSerializer::new()).ok()),
            ),
            (
                ["pictures", "colour-format"],
                unless_usual(&self.pictures.colour_format, &usual.pictures.colour_format),
            ),
            (
                ["pictures", "colour-sample"],
                unless_usual(&self.pictures.colour_sample, &usual.pictures.colour_sample),
            ),
            (
                ["pictures", "upload"],
                unless_usual(&self.pictures.uploads, &usual.pictures.uploads),
            ),
            (
                ["pictures", "uploader"],
                self.pictures.uploader.as_deref().and_then(said),
            ),
            (
                ["pictures", "copy-link"],
                unless_usual(
                    &self.pictures.copies_the_link,
                    &usual.pictures.copies_the_link,
                ),
            ),
            (
                ["pictures", "folder"],
                self.pictures
                    .folder
                    .as_deref()
                    .and_then(Path::to_str)
                    .and_then(said),
            ),
            (
                ["films", "pointer"],
                unless_usual(
                    &self.films.shows_the_pointer,
                    &usual.films.shows_the_pointer,
                ),
            ),
            (
                ["films", "sound"],
                unless_usual(&self.films.has_the_sound, &usual.films.has_the_sound),
            ),
            (
                ["films", "microphone"],
                unless_usual(
                    &self.films.has_the_microphone,
                    &usual.films.has_the_microphone,
                ),
            ),
            (
                ["ease", "high-contrast"],
                unless_usual(
                    &self.ease.is_in_high_contrast,
                    &usual.ease.is_in_high_contrast,
                ),
            ),
            (
                ["ease", "colours"],
                unless_usual(&self.ease.colours, &usual.ease.colours),
            ),
            (
                ["ease", "focus-ring"],
                unless_usual(&self.ease.focus_ring, &usual.ease.focus_ring),
            ),
            (
                ["ease", "keys-stick"],
                unless_usual(&self.ease.do_keys_stick, &usual.ease.do_keys_stick),
            ),
            (
                ["ease", "keys-held-for"],
                unless_usual(&self.ease.are_keys_held_for, &usual.ease.are_keys_held_for),
            ),
            (
                ["ease", "keys-rest-for"],
                unless_usual(&self.ease.do_keys_rest_for, &usual.ease.do_keys_rest_for),
            ),
            (
                ["ease", "shaking-finds-the-pointer"],
                unless_usual(
                    &self.ease.enlarges_a_shaken_pointer,
                    &usual.ease.enlarges_a_shaken_pointer,
                ),
            ),
            (
                ["ease", "screen-reader"],
                unless_usual(&self.ease.reads_the_screen, &usual.ease.reads_the_screen),
            ),
            (
                ["ease", "screen-keyboard"],
                unless_usual(
                    &self.ease.types_on_the_screen,
                    &usual.ease.types_on_the_screen,
                ),
            ),
            (
                ["ease", "screen-keyboard-size"],
                unless_usual(&self.ease.keyboard_size, &usual.ease.keyboard_size),
            ),
            (
                ["ease", "screen-keyboard-floats"],
                unless_usual(
                    &self.ease.does_the_keyboard_float,
                    &usual.ease.does_the_keyboard_float,
                ),
            ),
            (
                ["ease", "screen-keyboard-proposes"],
                unless_usual(&self.ease.proposes_words, &usual.ease.proposes_words),
            ),
            (
                ["ease", "number-pad-moves-the-pointer"],
                unless_usual(
                    &self.ease.steers_by_the_number_pad,
                    &usual.ease.steers_by_the_number_pad,
                ),
            ),
            (
                ["ease", "keys-move-the-pointer-at"],
                unless_usual(&self.ease.steers_at, &usual.ease.steers_at),
            ),
            (
                ["ease", "resting-clicks"],
                unless_usual(&self.ease.clicks_by_resting, &usual.ease.clicks_by_resting),
            ),
            (
                ["ease", "resting-clicks-after"],
                unless_usual(&self.ease.clicks_after, &usual.ease.clicks_after),
            ),
            (
                ["ease", "press-by-letters"],
                unless_usual(
                    &self.ease.presses_by_letters,
                    &usual.ease.presses_by_letters,
                ),
            ),
            (
                ["wallpaper", "painted"],
                unless_usual(&self.wallpaper.painted, &usual.wallpaper.painted),
            ),
            (
                ["wallpaper", "fitting"],
                unless_usual(&self.wallpaper.fitting, &usual.wallpaper.fitting),
            ),
            (
                ["day", "follows"],
                unless_usual(&self.day.follows, &usual.day.follows),
            ),
            (
                ["day", "when"],
                unless_usual(&self.day.when, &usual.day.when),
            ),
            (
                ["day", "light-from"],
                unless_usual(&self.day.light_from, &usual.day.light_from),
            ),
            (
                ["day", "dark-from"],
                unless_usual(&self.day.dark_from, &usual.day.dark_from),
            ),
            (
                ["night-light", "on"],
                unless_usual(&self.night_light.is_on, &usual.night_light.is_on),
            ),
            (
                ["night-light", "when"],
                unless_usual(&self.night_light.when, &usual.night_light.when),
            ),
            (
                ["night-light", "from"],
                unless_usual(&self.night_light.from, &usual.night_light.from),
            ),
            (
                ["night-light", "to"],
                unless_usual(&self.night_light.to, &usual.night_light.to),
            ),
            (
                ["night-light", "warmth"],
                unless_usual(&self.night_light.warmth, &usual.night_light.warmth),
            ),
            (
                ["wallpaper", "picture"],
                self.wallpaper
                    .picture
                    .as_deref()
                    .and_then(Path::to_str)
                    .and_then(said),
            ),
        ];

        if file.to_string().trim().is_empty() {
            file["version"] = toml_edit::value(i64::from(VERSION));
        }

        for ([group, key], value) in told {
            if group.is_empty() {
                put(file.as_table_mut(), key, value);
            } else if let Some(table) = table_in(file.as_table_mut(), group, value.is_some()) {
                put(table, key, value);
            }
        }

        for does in Does::ALL {
            let chords = self.keys.unless_usual(does);

            if let Some(table) = table_in(file.as_table_mut(), "keys", chords.is_some())
                && let Ok(Value::String(name)) = does.serialize(ValueSerializer::new())
            {
                let chords = chords.map(|chords| {
                    Value::from(chords.iter().map(ToString::to_string).collect::<Array>())
                });

                put(table, name.value(), chords);
            }
        }

        self.write_the_numbers(file.as_table_mut());
        self.write_the_programs(file.as_table_mut());
        self.write_the_keys_of_the_terminal(file.as_table_mut());
        self.write_what_was_asked_for(file.as_table_mut());
        self.write_the_wallpapers(file.as_table_mut());
        self.write_the_own_texts(file.as_table_mut());
        self.write_the_protocols(file.as_table_mut());
        self.write_who_may_capture(file.as_table_mut());
        self.write_who_may_control(file.as_table_mut());
        self.write_who_may_take_the_input(file.as_table_mut());
        self.write_who_may_have_global_shortcuts(file.as_table_mut());
        self.write_the_powers(file.as_table_mut());
        self.write_the_sound(file.as_table_mut());
        self.write_the_mice(file.as_table_mut());
        self.write_the_tablets(file.as_table_mut());
        self.write_the_gamepads(file.as_table_mut());
        self.write_the_macros(file.as_table_mut());
        self.write_the_magnifier(file.as_table_mut());
        self.write_the_hearing(file.as_table_mut());
        self.write_the_rules(file.as_table_mut());
        self.write_the_vpn_tunnels(file.as_table_mut());
        self.write_the_weather(file.as_table_mut());
        self.write_the_quiet_hours(file.as_table_mut());
        self.write_the_items_of_the_taskbar(file.as_table_mut());

        for (name, screen) in &self.screens {
            let scale = screen.scale.map(Value::from);
            let varies = unless_usual(&screen.varies, &Varies::default());
            let tears = unless_usual(&screen.tears, &true);
            let is_corrected = unless_usual(&screen.is_corrected, &true);
            let is_hdr = unless_usual(&screen.is_hdr, &false);
            let white = Some(i64::from(screen.white_nits))
                .filter(|white| *white != i64::from(Screen::USUAL_WHITE_NITS))
                .map(Value::from);
            let range = unless_usual(&screen.range, &ColourRange::default());
            let chosen_white = screen.white.map(|kelvin| Value::from(i64::from(kelvin)));
            let turned = turning::NAMES
                .iter()
                .find(|(turn, _)| *turn == screen.turned)
                .filter(|(turn, _)| *turn != Turn::default())
                .map(|(_, name)| Value::from(*name));

            let told = [
                ("on", unless_usual(&screen.is_on, &true)),
                ("main", unless_usual(&screen.is_main, &false)),
                ("mode", screen.mode.map(|mode| mode.to_string().into())),
                (
                    "stands",
                    screen.stands.as_ref().map(|place| place.to_string().into()),
                ),
                ("repeats", screen.repeats.as_deref().map(Value::from)),
                ("turned", turned),
                ("scale", scale),
                ("varies", varies),
                ("tears", tears),
                ("corrected", is_corrected),
                ("hdr", is_hdr),
                ("white-nits", white),
                ("range", range),
                ("profile", screen.profile.as_deref().map(Value::from)),
                ("white", chosen_white),
            ];
            let is_needed = told.iter().any(|(_, value)| value.is_some());

            if let Some(table) = table_in(file.as_table_mut(), "screens", is_needed)
                && let Some(table) = table_in(table, name, is_needed)
            {
                for (key, value) in told {
                    put(table, key, value);
                }
            }
        }

        file
    }

    fn write_the_quiet_hours(&self, file: &mut Table) {
        let usual = crate::QuietHours::default();
        let hours = &self.notifications.quiet_hours;

        put_all(
            file,
            ["notifications", "quiet-hours"],
            vec![
                ("on", unless_usual(&hours.is_on, &usual.is_on)),
                ("from", unless_usual(&hours.from, &usual.from)),
                ("until", unless_usual(&hours.until, &usual.until)),
                ("days", unless_usual(&hours.days, &usual.days)),
            ],
        );
    }

    fn write_the_items_of_the_taskbar(&self, file: &mut Table) {
        const OWN: &str = "own";

        let usual = Panel::default();
        let Panel {
            clock,
            apps,
            tray,
            player,
            own,
            ..
        } = &self.panel;

        put_all(
            file,
            ["panel", "clock"],
            vec![
                ("shows", unless_usual(&clock.shows, &None)),
                ("date", unless_usual(&clock.date, &usual.clock.date)),
                ("seconds", unless_usual(&clock.has_seconds, &false)),
                ("week-number", unless_usual(&clock.has_the_week, &false)),
                ("date-below", unless_usual(&clock.is_in_two_lines, &false)),
                ("second-zone", clock.second_zone.as_deref().map(Value::from)),
                ("size", unless_usual(&clock.size, &usual.clock.size)),
            ],
        );
        put_all(
            file,
            ["panel", "apps"],
            vec![
                ("badges", unless_usual(&apps.has_badges, &true)),
                ("progress", unless_usual(&apps.shows_progress, &true)),
                (
                    "middle-click",
                    unless_usual(&apps.middle_click, &usual.apps.middle_click),
                ),
            ],
        );
        put_all(
            file,
            ["panel", "tray"],
            vec![
                (
                    "battery-percent",
                    unless_usual(&tray.tells_the_battery, &usual.tray.tells_the_battery),
                ),
                (
                    "unfolds",
                    unless_usual(&tray.unfolds_in_the_bar, &usual.tray.unfolds_in_the_bar),
                ),
                (
                    "icons-at-most",
                    tray.icons_at_most.map(|most| Value::from(i64::from(most))),
                ),
            ],
        );
        put_all(
            file,
            ["panel", "player"],
            vec![
                ("title", unless_usual(&player.shows_the_title, &true)),
                (
                    "buttons",
                    unless_usual(&player.buttons, &usual.player.buttons),
                ),
            ],
        );

        if let Some(panel) = table_in(file, "panel", !own.is_empty()) {
            let tables: ArrayOfTables = own.iter().filter_map(as_a_table).collect();

            if tables.is_empty() {
                panel.remove(OWN);
            } else if panel.get(OWN).map(ToString::to_string)
                != Some(Item::ArrayOfTables(tables.clone()).to_string())
            {
                panel.insert(OWN, Item::ArrayOfTables(tables));
            }
        }
    }

    fn write_the_magnifier(&self, file: &mut Table) {
        let usual = Magnifier::default();
        let chosen = &self.ease.magnifier;

        put_all(
            file,
            ["ease", "magnifier"],
            vec![
                ("shape", unless_usual(&chosen.shape, &usual.shape)),
                (
                    "turns-light-to-dark",
                    unless_usual(&chosen.turns_light_to_dark, &usual.turns_light_to_dark),
                ),
                (
                    "follows-the-focus",
                    unless_usual(&chosen.follows_the_focus, &usual.follows_the_focus),
                ),
            ],
        );
    }

    fn write_the_hearing(&self, file: &mut Table) {
        let usual = Hearing::default();
        let chosen = &self.ease.hearing;

        put_all(
            file,
            ["ease", "hearing"],
            vec![
                ("mono", unless_usual(&chosen.is_mono, &usual.is_mono)),
                ("balance", unless_usual(&chosen.balance(), &usual.balance())),
                ("flash", unless_usual(&chosen.flash, &usual.flash)),
                (
                    "notices-stay",
                    unless_usual(&chosen.notices_stay, &usual.notices_stay),
                ),
            ],
        );
    }

    fn write_the_mice(&self, file: &mut Table) {
        if let Some(existing) = file.get_mut("mice").and_then(Item::as_table_like_mut) {
            let gone: Vec<String> = existing
                .iter()
                .map(|(id, _)| id.to_owned())
                .filter(|id| self.mice.get(id).is_none_or(|mouse| mouse.is_usual()))
                .collect();

            for id in gone {
                existing.remove(&id);
            }
        }

        for (id, mouse) in &self.mice {
            if mouse.is_usual() {
                continue;
            }

            let steps = mouse.chosen_steps();

            put_all(
                file,
                ["mice", id],
                vec![
                    (
                        "dpi",
                        mouse
                            .dpi
                            .filter(|&v| v > 0)
                            .map(|v| Value::from(i64::from(v))),
                    ),
                    (
                        "steps",
                        (!steps.is_empty()).then(|| {
                            Value::Array(Array::from_iter(steps.into_iter().map(i64::from)))
                        }),
                    ),
                    (
                        "active-step",
                        mouse
                            .active_step
                            .and_then(|index| i64::try_from(index).ok())
                            .map(Value::from),
                    ),
                    (
                        "report-rate",
                        mouse
                            .report_rate
                            .filter(|&v| v > 0)
                            .map(|v| Value::from(i64::from(v))),
                    ),
                ],
            );
        }

        if file
            .get("mice")
            .and_then(Item::as_table_like)
            .is_some_and(|table| table.is_empty())
        {
            file.remove("mice");
        }
    }

    fn write_the_vpn_tunnels(&self, file: &mut Table) {
        if let Some(vpn) = file.get_mut("vpn").and_then(Item::as_table_like_mut)
            && let Some(existing) = vpn.get_mut("tunnels").and_then(Item::as_table_like_mut)
        {
            let gone: Vec<String> = existing
                .iter()
                .map(|(uuid, _)| uuid.to_owned())
                .filter(|uuid| {
                    self.vpn
                        .tunnels
                        .get(uuid)
                        .is_none_or(|tunnel| tunnel.is_usual())
                })
                .collect();

            for uuid in gone {
                existing.remove(&uuid);
            }
        }

        for (uuid, tunnel) in &self.vpn.tunnels {
            if tunnel.is_usual() {
                continue;
            }

            let apps = tunnel.chosen_apps();
            let told = [
                (
                    "mode",
                    (tunnel.mode != crate::TunnelAppsMode::All)
                        .then(|| Value::from(tunnel.mode.as_str())),
                ),
                (
                    "apps",
                    (!apps.is_empty()).then(|| Value::Array(Array::from_iter(apps))),
                ),
            ];
            let is_needed = told.iter().any(|(_, value)| value.is_some());

            if let Some(table) = table_in(file, "vpn", is_needed)
                .and_then(|vpn| table_in(vpn, "tunnels", is_needed))
                .and_then(|tunnels| table_in(tunnels, uuid, is_needed))
            {
                for (key, value) in told {
                    put(table, key, value);
                }
            }
        }

        if let Some(vpn) = file.get_mut("vpn").and_then(Item::as_table_like_mut) {
            if vpn
                .get("tunnels")
                .and_then(Item::as_table_like)
                .is_some_and(|table| table.is_empty())
            {
                vpn.remove("tunnels");
            }

            if vpn.is_empty() {
                file.remove("vpn");
            }
        }
    }

    fn write_the_tablets(&self, file: &mut Table) {
        let usual = DrawingTablet::default();

        for (name, tablet) in &self.tablets {
            put_all(
                file,
                ["tablets", name],
                vec![
                    ("screen", tablet.screen.as_deref().map(Value::from)),
                    (
                        "keep-aspect-ratio",
                        unless_usual(&tablet.keeps_its_proportions, &usual.keeps_its_proportions),
                    ),
                    (
                        "area-width",
                        unless_usual(&tablet.area_width, &usual.area_width),
                    ),
                    (
                        "area-height",
                        unless_usual(&tablet.area_height, &usual.area_height),
                    ),
                    (
                        "area-across",
                        unless_usual(&tablet.area_across, &usual.area_across),
                    ),
                    (
                        "area-down",
                        unless_usual(&tablet.area_down, &usual.area_down),
                    ),
                    (
                        "tip-pressure",
                        unless_usual(&tablet.tip_pressure, &usual.tip_pressure),
                    ),
                    ("tip-feel", unless_usual(&tablet.tip_feel, &usual.tip_feel)),
                    (
                        "lower-button",
                        unless_usual(&tablet.lower_button, &usual.lower_button),
                    ),
                    (
                        "upper-button",
                        unless_usual(&tablet.upper_button, &usual.upper_button),
                    ),
                    (
                        "third-button",
                        unless_usual(&tablet.third_button, &usual.third_button),
                    ),
                ],
            );
        }

        for (name, touchscreen) in &self.touchscreens {
            put_all(
                file,
                ["touchscreens", name],
                vec![("screen", touchscreen.screen.as_deref().map(Value::from))],
            );
        }
    }

    fn write_the_gamepads(&self, file: &mut Table) {
        let active: BTreeMap<&str, crate::Gamepad> = self
            .gamepads
            .iter()
            .filter_map(|(id, pad)| {
                let clean = pad.sanitized();

                (!clean.is_usual()).then_some((id.as_str(), clean))
            })
            .collect();

        if let Some(table) = file.get_mut("gamepads").and_then(Item::as_table_mut) {
            let stale: Vec<String> = table
                .iter()
                .map(|(id, _)| id.to_owned())
                .filter(|id| !active.contains_key(id.as_str()))
                .collect();

            for id in stale {
                table.remove(&id);
            }
        }

        if active.is_empty() {
            file.remove("gamepads");
            return;
        }

        let usual_stick = StickSettings::default();
        let usual_trigger = TriggerSettings::default();
        let Some(gamepads_table) = table_in(file, "gamepads", true) else {
            return;
        };

        for (id, pad) in active {
            if let Some(pad_table) = table_in(gamepads_table, id, true) {
                put(
                    pad_table,
                    "swap-sticks",
                    unless_usual(&pad.swap_sticks, &false),
                );
                put(
                    pad_table,
                    "swap-triggers",
                    unless_usual(&pad.swap_triggers, &false),
                );
            }

            for (name, stick) in [
                ("left-stick", &pad.left_stick),
                ("right-stick", &pad.right_stick),
            ] {
                let told = vec![
                    (
                        "inner-dead-zone",
                        unless_usual(&stick.inner_dead_zone, &usual_stick.inner_dead_zone),
                    ),
                    (
                        "outer-dead-zone",
                        unless_usual(&stick.outer_dead_zone, &usual_stick.outer_dead_zone),
                    ),
                    ("curve", unless_usual(&stick.curve, &usual_stick.curve)),
                    ("invert-x", unless_usual(&stick.invert_x, &false)),
                    ("invert-y", unless_usual(&stick.invert_y, &false)),
                    ("range-x", stick.range_x.map(axis_range_value)),
                    ("range-y", stick.range_y.map(axis_range_value)),
                ];
                let is_needed = told.iter().any(|(_, value)| value.is_some());

                put_all(gamepads_table, [id, name], told);

                if !is_needed
                    && let Some(pad_table) = gamepads_table.get_mut(id).and_then(Item::as_table_mut)
                {
                    pad_table.remove(name);
                }
            }

            for (name, trigger) in [
                ("left-trigger", &pad.left_trigger),
                ("right-trigger", &pad.right_trigger),
            ] {
                let told = vec![
                    (
                        "inner-dead-zone",
                        unless_usual(&trigger.inner_dead_zone, &usual_trigger.inner_dead_zone),
                    ),
                    (
                        "outer-dead-zone",
                        unless_usual(&trigger.outer_dead_zone, &usual_trigger.outer_dead_zone),
                    ),
                    ("curve", unless_usual(&trigger.curve, &usual_trigger.curve)),
                    ("invert", unless_usual(&trigger.invert, &false)),
                    ("range", trigger.range.map(trigger_range_value)),
                ];
                let is_needed = told.iter().any(|(_, value)| value.is_some());

                put_all(gamepads_table, [id, name], told);

                if !is_needed
                    && let Some(pad_table) = gamepads_table.get_mut(id).and_then(Item::as_table_mut)
                {
                    pad_table.remove(name);
                }
            }

            let Some(pad_table) = table_in(gamepads_table, id, true) else {
                continue;
            };

            if pad.buttons.is_empty() {
                pad_table.remove("buttons");
            } else if let Some(buttons_table) = table_in(pad_table, "buttons", true) {
                let stale: Vec<String> = buttons_table
                    .iter()
                    .map(|(key, _)| key.to_owned())
                    .filter(|key| {
                        crate::GamepadButton::called(key)
                            .is_none_or(|button| !pad.buttons.contains_key(&button))
                    })
                    .collect();

                for key in stale {
                    buttons_table.remove(&key);
                }

                for (from, to) in &pad.buttons {
                    put(buttons_table, from.key(), Some(Value::from(to.key())));
                }
            }
        }
    }

    fn write_the_macros(&self, file: &mut Table) {
        const MACROS: &str = "macros";

        let clean: Vec<Macro> = self
            .macros
            .iter()
            .take(MAX_MACROS)
            .map(Macro::sanitized)
            .collect();

        if clean.is_empty() {
            file.remove(MACROS);
            return;
        }

        let macros: ArrayOfTables = clean.iter().map(macro_as_table).collect();

        file.insert(MACROS, Item::ArrayOfTables(macros));
    }

    fn write_the_rules(&self, file: &mut Table) {
        const RULES: &str = "rules";

        let mut written = rules_written_in(file.get(RULES));

        if written
            .iter()
            .map(|(_, rule)| Some(rule))
            .eq(self.rules.iter().map(Some))
        {
            return;
        }

        let position = written
            .iter()
            .filter_map(|(table, _)| table.position())
            .min();

        let rules: ArrayOfTables = tables_of_each(&self.rules, &mut written)
            .into_iter()
            .zip(&self.rules)
            .filter_map(|(found, rule)| {
                let mut table = match found {
                    Some((mut table, before)) => {
                        rewrite(&mut table, &before, rule);
                        table
                    }

                    None => as_a_table(rule)?,
                };

                move_to(&mut table, position);
                Some(table)
            })
            .collect();

        if rules.is_empty() {
            file.remove(RULES);
        } else {
            file.insert(RULES, Item::ArrayOfTables(rules));
        }
    }

    fn write_the_weather(&self, file: &mut Table) {
        const PLACES: &str = "places";

        let weather = &self.weather;
        let is_needed = *weather != Weather::default();
        let Some(table) = table_in(file, "weather", is_needed) else {
            return;
        };

        put(
            table,
            "temperature",
            weather.temperature.map(Degrees::written),
        );
        put(table, "wind", weather.wind.map(Fast::written));
        put(
            table,
            "precipitation",
            weather.precipitation.map(Deep::written),
        );

        let before = places_written_in(table.get(PLACES));

        if before
            .iter()
            .map(|(_, place)| Some(place))
            .eq(weather.places.iter().map(Some))
        {
            return;
        }

        let mut before: Vec<Option<(Table, WeatherPlace)>> = before.into_iter().map(Some).collect();

        let position = before
            .iter()
            .flatten()
            .filter_map(|(table, _)| table.position())
            .min();
        let places: ArrayOfTables = weather
            .places
            .iter()
            .filter_map(|place| {
                let kept = before
                    .iter_mut()
                    .find(|one| one.as_ref().is_some_and(|(_, before)| before == place))
                    .and_then(Option::take);
                let mut table = match kept {
                    Some((table, _)) => table,
                    None => to_document(place).ok()?.as_table().clone(),
                };

                move_to(&mut table, position);
                Some(table)
            })
            .collect();

        if places.is_empty() {
            table.remove(PLACES);
        } else {
            table.insert(PLACES, Item::ArrayOfTables(places));
        }
    }

    fn write_who_may_capture(&self, file: &mut Table) {
        let is_needed = !self.captures.programs.is_empty();
        let Some(programs) = table_in(file, "captures", is_needed)
            .and_then(|captures| table_in(captures, "programs", is_needed))
        else {
            return;
        };

        programs.retain(|program, _| self.captures.programs.contains_key(program));

        for (program, may) in &self.captures.programs {
            put(programs, program, Some((*may).into()));
        }
    }

    fn write_who_may_control(&self, file: &mut Table) {
        write_who_may(
            file,
            "remote-control",
            "programs",
            &self.remote_control.programs,
        );
        write_who_may(
            file,
            "remote-control",
            "clipboard",
            &self.remote_control.clipboard,
        );
    }

    fn write_who_may_take_the_input(&self, file: &mut Table) {
        write_who_may(
            file,
            "input-capture",
            "programs",
            &self.input_capture.programs,
        );
        write_who_may(
            file,
            "input-capture",
            "clipboard",
            &self.input_capture.clipboard,
        );
    }

    fn write_who_may_have_global_shortcuts(&self, file: &mut Table) {
        let is_needed = !self.global_shortcuts.programs.is_empty();
        let Some(programs) = table_in(file, "global-shortcuts", is_needed)
            .and_then(|shortcuts| table_in(shortcuts, "programs", is_needed))
        else {
            return;
        };

        programs.retain(|program, _| self.global_shortcuts.programs.contains_key(program));

        for (program, may) in &self.global_shortcuts.programs {
            put(programs, program, Some((*may).into()));
        }
    }

    fn write_the_powers(&self, file: &mut Table) {
        let is_needed = !self.powers.programs.is_empty();
        let Some(programs) = table_in(file, "powers", is_needed)
            .and_then(|powers| table_in(powers, "programs", is_needed))
        else {
            return;
        };

        programs.retain(|program, _| self.powers.programs.contains_key(program));

        for (program, said) in &self.powers.programs {
            let Some(powers) = table_in(programs, program, true) else {
                continue;
            };

            powers
                .retain(|key, _| Power::called(key).is_some_and(|power| said.contains_key(&power)));

            for (power, may) in said {
                put(powers, power.key(), Some((*may).into()));
            }
        }
    }

    fn write_the_protocols(&self, file: &mut Table) {
        let is_needed = !self.protocols.is_empty();
        let Some(protocols) = table_in(file, "protocols", is_needed) else {
            return;
        };
        let taken_back: Vec<String> = protocols
            .iter()
            .map(|(interface, _)| interface.to_owned())
            .filter(|interface| !self.protocols.contains_key(interface))
            .collect();

        for interface in taken_back {
            protocols.remove(&interface);
        }

        for (interface, offered) in &self.protocols {
            put(
                protocols,
                interface,
                offered.serialize(ValueSerializer::new()).ok(),
            );
        }
    }

    fn write_the_numbers(&self, file: &mut Table) {
        let usual = Numbers::default();

        for numbered in Numbered::ALL {
            let holding = unless_usual(&self.keys.numbers.of(numbered), &usual.of(numbered));
            let is_needed = holding.is_some();

            if let Some(keys) = table_in(file, "keys", is_needed)
                && let Some(numbers) = table_in(keys, "numbers", is_needed)
            {
                put(numbers, numbered.written(), holding);
            }
        }
    }

    fn write_what_was_asked_for(&self, file: &mut Table) {
        let is_needed = !self.keys.asked.is_empty();
        let Some(all) =
            table_in(file, "keys", is_needed).and_then(|keys| table_in(keys, "asked", is_needed))
        else {
            return;
        };

        all.retain(|program, asked| {
            let Some(kept) = self.keys.asked.get(program) else {
                return false;
            };

            if let Some(asked) = asked.as_table_like_mut() {
                let gone: Vec<String> = asked
                    .iter()
                    .map(|(id, _)| id.to_owned())
                    .filter(|id| !kept.contains_key(id))
                    .collect();

                for id in gone {
                    asked.remove(&id);
                }
            }

            true
        });

        for (program, id, asked) in self.keys.all_asked_for() {
            if let Some(table) =
                table_in(all, program, true).and_then(|table| table_in(table, id, true))
            {
                put(table, "about", Some(asked.about.as_str().into()));
                put(
                    table,
                    "keys",
                    asked.keys.map(|chord| chord.to_string().into()),
                );
            }
        }
    }

    fn write_the_sound(&self, file: &mut Table) {
        let sound = &self.sound;
        let is_chosen = |device: &DeviceSound| *device != DeviceSound::default();

        let has_devices = sound.devices.values().any(is_chosen);
        let has_programs = !sound.programs.is_empty();

        let is_needed = has_devices
            || has_programs
            || !sound.rates.is_empty()
            || sound.resampling.is_some()
            || sound.buffer.is_some();
        let Some(table) = table_in(file, "sound", is_needed) else {
            return;
        };
        let rates = (!sound.rates.is_empty()).then(|| {
            Value::Array(Array::from_iter(
                sound.rates.iter().map(|rate| i64::from(*rate)),
            ))
        });
        let resampling = sound
            .resampling
            .and_then(|resampling| resampling.serialize(ValueSerializer::new()).ok());

        put(table, "rates", rates);
        put(table, "resampling", resampling);
        put(table, "buffer", sound.buffer.map(number));

        if let Some(devices) = table_in(table, "devices", has_devices) {
            devices.retain(|name, _| sound.devices.get(name).is_some_and(is_chosen));

            for (name, device) in sound.devices.iter().filter(|(_, kept)| is_chosen(kept)) {
                if let Some(table) = table_in(devices, name, true) {
                    let bits = device
                        .bits
                        .and_then(|bits| bits.serialize(ValueSerializer::new()).ok());

                    put(table, "bits", bits);
                    put(table, "rate", device.rate.map(number));
                    put_a_codec(table, device.codec);
                    put(
                        table,
                        "pause-when-taken-out",
                        device.pause_when_taken_out.map(Value::from),
                    );
                }
            }
        }

        if !has_devices {
            table.remove("devices");
        }

        if let Some(programs) = table_in(table, "programs", has_programs) {
            programs.retain(|program, _| sound.programs.contains_key(program));

            for (name, program) in &sound.programs {
                if let Some(table) = table_in(programs, name, true) {
                    let heard_as = (!program.heard_as.is_empty())
                        .then(|| Value::Array(Array::from_iter(&program.heard_as)));
                    let resampling = program
                        .resampling
                        .and_then(|resampling| resampling.serialize(ValueSerializer::new()).ok());

                    put(table, "heard-as", heard_as);
                    put(table, "rate", program.rate.map(number));
                    put(table, "resampling", resampling);
                    put(table, "buffer", program.buffer.map(number));
                    table.set_implicit(false);
                }
            }
        }

        if !has_programs {
            table.remove("programs");
        }

        if table.is_empty() {
            file.remove("sound");
        }
    }

    fn write_the_keys_of_the_terminal(&self, file: &mut Table) {
        let is_needed = !self.terminal.keys.is_empty();
        let Some(keys) = table_in(file, "terminal", is_needed)
            .and_then(|terminal| table_in(terminal, "keys", is_needed))
        else {
            return;
        };

        keys.retain(|does, _| self.terminal.keys.contains_key(does));

        for (does, chord) in &self.terminal.keys {
            put(keys, does, Some(chord.to_string().into()));
        }
    }

    fn write_the_programs(&self, file: &mut Table) {
        let is_needed = !self.keys.programs.is_empty();
        let Some(programs) = table_in(file, "keys", is_needed)
            .and_then(|keys| table_in(keys, "programs", is_needed))
        else {
            return;
        };
        let mut left = self.keys.programs.clone();
        let written: Vec<String> = programs.iter().map(|(chord, _)| chord.to_owned()).collect();

        for text in written {
            let command = text.parse().ok().and_then(|chord| left.remove(&chord));

            put(programs, &text, command.map(Value::from));
        }

        for (chord, command) in left {
            put(programs, &chord.to_string(), Some(command.into()));
        }
    }

    fn write_the_own_texts(&self, file: &mut Table) {
        let kept: Vec<(&String, &OwnText)> = self
            .programs
            .iter()
            .filter(|(_, own)| !own.is_empty())
            .collect();
        let Some(programs) = table_in(file, "programs", !kept.is_empty()) else {
            return;
        };

        programs.retain(|program, _| kept.iter().any(|(kept, _)| kept.as_str() == program));

        for (program, own) in &kept {
            if let Some(table) = table_in(programs, program, true) {
                put(table, "font", own.font.as_deref().map(Value::from));
                put(
                    table,
                    "fixed-font",
                    own.fixed_font.as_deref().map(Value::from),
                );
                put(table, "text-size", own.text_size.map(Value::from));
                put(
                    table,
                    "fixed-text-size",
                    own.fixed_text_size.map(Value::from),
                );
            }
        }

        if kept.is_empty() {
            file.remove("programs");
        }
    }

    fn write_the_wallpapers(&self, file: &mut Table) {
        let kept: Vec<(&String, &crate::ScreenWallpaper)> = self
            .wallpaper
            .screens
            .iter()
            .filter(|(_, wall)| !wall.is_empty())
            .collect();
        let is_needed = !kept.is_empty();
        let Some(screens) = table_in(file, "wallpaper", is_needed)
            .and_then(|wallpaper| table_in(wallpaper, "screens", is_needed))
        else {
            if let Some(wallpaper) = file.get_mut("wallpaper").and_then(Item::as_table_mut) {
                wallpaper.remove("screens");
            }

            return;
        };

        screens.retain(|name, _| kept.iter().any(|(kept, _)| kept.as_str() == name));

        for (name, wall) in kept {
            if let Some(table) = table_in(screens, name, true) {
                let picture = wall
                    .picture
                    .as_deref()
                    .and_then(Path::to_str)
                    .filter(|text| !text.is_empty())
                    .map(Value::from);
                let painted = wall
                    .painted
                    .and_then(|painted| painted.serialize(ValueSerializer::new()).ok());
                let fitting = wall
                    .fitting
                    .and_then(|fitting| fitting.serialize(ValueSerializer::new()).ok());

                put(table, "picture", picture);
                put(table, "painted", painted);
                put(table, "fitting", fitting);
            }
        }
    }
}

fn put_all(file: &mut Table, [group, name]: [&str; 2], told: Vec<(&str, Option<Value>)>) {
    let is_needed = told.iter().any(|(_, value)| value.is_some());

    if let Some(table) =
        table_in(file, group, is_needed).and_then(|group| table_in(group, name, is_needed))
    {
        for (key, value) in told {
            put(table, key, value);
        }
    }
}

fn write_who_may(file: &mut Table, group: &str, what: &str, said: &BTreeMap<String, bool>) {
    let is_needed = !said.is_empty();
    let Some(programs) =
        table_in(file, group, is_needed).and_then(|within| table_in(within, what, is_needed))
    else {
        return;
    };

    programs.retain(|program, _| said.contains_key(program));

    for (program, may) in said {
        put(programs, program, Some((*may).into()));
    }
}

fn table_in<'a>(within: &'a mut Table, name: &str, is_needed: bool) -> Option<&'a mut Table> {
    if !within.contains_key(name) {
        if !is_needed {
            return None;
        }

        let mut table = Table::new();

        table.set_implicit(true);
        within.insert(name, Item::Table(table));
    }

    let item = within.get_mut(name)?;

    if let Item::Value(Value::InlineTable(inline)) = item {
        *item = Item::Table(inline.clone().into_table());
    }

    item.as_table_mut()
}

fn places_written_in(item: Option<&Item>) -> Vec<(Table, WeatherPlace)> {
    tables_written_in(item)
        .into_iter()
        .filter_map(|table| {
            let (place, _) = understood(&DocumentMut::from(table.clone()).to_string()).ok()?;

            Some((table, place))
        })
        .collect()
}

fn tables_written_in(item: Option<&Item>) -> Vec<Table> {
    match item {
        Some(Item::ArrayOfTables(tables)) => tables.iter().cloned().collect(),

        Some(Item::Value(Value::Array(array))) => array
            .iter()
            .filter_map(Value::as_inline_table)
            .map(|inline| inline.clone().into_table())
            .collect(),

        _ => Vec::new(),
    }
}

fn rules_written_in(item: Option<&Item>) -> Vec<(Table, Rule)> {
    tables_written_in(item)
        .into_iter()
        .filter_map(|table| {
            let (rule, _) = understood(&DocumentMut::from(table.clone()).to_string()).ok()?;

            Some((table, rule))
        })
        .collect()
}

fn tables_of_each(rules: &[Rule], written: &mut Vec<(Table, Rule)>) -> Vec<Option<(Table, Rule)>> {
    const ALIKE: [fn(&Rule, &Rule) -> bool; 3] = [
        |before, rule| before == rule,
        |before, rule| {
            (&before.program, &before.title, before.windows)
                == (&rule.program, &rule.title, rule.windows)
        },
        |before, rule| before.program == rule.program,
    ];

    let is_as_long = written.len() == rules.len();
    let mut unclaimed: Vec<Option<(Table, Rule)>> = written.drain(..).map(Some).collect();
    let mut found: Vec<Option<(Table, Rule)>> = rules.iter().map(|_| None).collect();

    for is_alike in ALIKE {
        for (found, rule) in found.iter_mut().zip(rules) {
            if found.is_none() {
                *found = unclaimed
                    .iter_mut()
                    .find(|one| {
                        one.as_ref()
                            .is_some_and(|(_, before)| is_alike(before, rule))
                    })
                    .and_then(Option::take);
            }
        }
    }

    if is_as_long {
        for (found, one) in found.iter_mut().zip(&mut unclaimed) {
            if found.is_none() {
                *found = one.take();
            }
        }
    }

    found
}

fn as_a_table<T: Serialize>(told: &T) -> Option<Table> {
    Some(to_document(told).ok()?.as_table().clone())
}

fn names_of_the_items(items: &[Part]) -> Value {
    Value::from(items.iter().map(ToString::to_string).collect::<Array>())
}

fn rewrite(table: &mut Table, before: &Rule, rule: &Rule) {
    let Some((before, now)) = as_a_table(before).zip(as_a_table(rule)) else {
        return;
    };

    for (key, _) in &before {
        if !now.contains_key(key) {
            table.remove(key);
        }
    }

    for (key, item) in now {
        if before.get(&key).map(ToString::to_string) != Some(item.to_string()) {
            put(table, &key, item.into_value().ok());
        }
    }
}

fn move_to(table: &mut Table, position: Option<isize>) {
    table.set_position(position);

    for (_, item) in table.iter_mut() {
        if let Item::Table(within) = item {
            move_to(within, None);
        }
    }
}

fn number(number: u32) -> Value {
    Value::from(i64::from(number))
}

fn macro_as_table(entry: &Macro) -> Table {
    let mut table = Table::new();

    if !entry.name.is_empty() {
        table.insert("name", Item::Value(Value::from(entry.name.as_str())));
    }

    if !entry.is_on {
        table.insert("on", Item::Value(Value::from(false)));
    }

    if let Some(trigger) = entry.trigger {
        table.insert("trigger", Item::Value(trigger_value(trigger)));
    }

    if entry.repeat != MacroRepeat::Once
        && let Ok(repeat) = entry.repeat.serialize(ValueSerializer::new())
    {
        table.insert("repeat", Item::Value(repeat));
    }

    if !entry.programs.is_empty() {
        table.insert(
            "programs",
            Item::Value(Value::Array(Array::from_iter(&entry.programs))),
        );
    }

    if !entry.steps.is_empty() {
        let mut steps = Array::new();

        for step in &entry.steps {
            steps.push(step_value(*step));
        }

        table.insert("steps", Item::Value(Value::Array(steps)));
    }

    table
}

fn trigger_value(trigger: MacroTrigger) -> Value {
    let mut table = toml_edit::InlineTable::new();

    match trigger {
        MacroTrigger::Key(chord) => {
            table.insert("key", Value::from(chord.to_string()));
        }

        MacroTrigger::Button(button) => {
            table.insert("button", Value::from(button.key()));
        }

        MacroTrigger::Gamepad(button) => {
            table.insert("gamepad", Value::from(button.key()));
        }
    }

    Value::InlineTable(table)
}

fn step_value(step: MacroStep) -> Value {
    let mut table = toml_edit::InlineTable::new();

    match step {
        MacroStep::KeyDown(key) => {
            table.insert("key-down", Value::from(key.to_string()));
        }

        MacroStep::KeyUp(key) => {
            table.insert("key-up", Value::from(key.to_string()));
        }

        MacroStep::ButtonDown(button) => {
            table.insert("button-down", Value::from(button.key()));
        }

        MacroStep::ButtonUp(button) => {
            table.insert("button-up", Value::from(button.key()));
        }

        MacroStep::Wheel { x, y } => {
            let mut wheel = toml_edit::InlineTable::new();

            if x != 0 {
                wheel.insert("x", Value::from(i64::from(x)));
            }

            if y != 0 {
                wheel.insert("y", Value::from(i64::from(y)));
            }

            table.insert("wheel", Value::InlineTable(wheel));
        }

        MacroStep::Wait(ms) => {
            table.insert("wait", Value::from(i64::from(ms)));
        }

        MacroStep::Shortcut(does) => {
            if let Ok(value) = does.serialize(ValueSerializer::new()) {
                table.insert("shortcut", value);
            }
        }
    }

    Value::InlineTable(table)
}

fn axis_range_value(range: AxisRange) -> Value {
    let mut table = toml_edit::InlineTable::new();

    table.insert("min", Value::from(i64::from(range.min)));
    table.insert("center", Value::from(i64::from(range.center)));
    table.insert("max", Value::from(i64::from(range.max)));
    Value::InlineTable(table)
}

fn trigger_range_value(range: TriggerRange) -> Value {
    let mut table = toml_edit::InlineTable::new();

    table.insert("min", Value::from(i64::from(range.min)));
    table.insert("max", Value::from(i64::from(range.max)));
    Value::InlineTable(table)
}

fn unless_usual<T: PartialEq + Serialize>(chosen: &T, usual: &T) -> Option<Value> {
    (chosen != usual)
        .then(|| chosen.serialize(ValueSerializer::new()).ok())
        .flatten()
}

fn put_a_codec(table: &mut Table, codec: Option<Codec>) {
    let is_of_a_later_one = codec.is_none()
        && table
            .get("codec")
            .and_then(Item::as_str)
            .is_some_and(|written| Codec::named(written).is_none());

    if !is_of_a_later_one {
        put(table, "codec", codec.map(|codec| Value::from(codec.name())));
    }
}

fn put(table: &mut Table, key: &str, value: Option<Value>) {
    let Some(mut value) = value else {
        table.remove(key);
        return;
    };

    if let Some(Item::Value(before)) = table.get_mut(key) {
        if before.to_string().trim() != value.to_string().trim() {
            *value.decor_mut() = before.decor().clone();
            *before = value;
        }
    } else {
        table.insert(key, Item::Value(value));
    }
}

pub fn state_file(name: &str) -> Option<PathBuf> {
    let absolute = |variable| {
        env::var_os(variable)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
        .map(|folder| folder.join(name))
}

pub fn replaced(path: &Path, text: &str) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("/"));
    let beside = beside(path);

    fs::create_dir_all(folder)?;

    let mut file = File::create(&beside)?;

    let done = fs::metadata(path)
        .map_or(Ok(()), |before| file.set_permissions(before.permissions()))
        .and_then(|()| file.write_all(text.as_bytes()))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&beside, path));

    if done.is_err() {
        let _ = fs::remove_file(&beside);
    }

    done
}

fn beside(path: &Path) -> PathBuf {
    path.with_added_extension(format!("{}.new", std::process::id()))
}

const fn name_of_a_look(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Dark => "dark",
        Appearance::Light => "light",
    }
}

const fn name_of_an_edge(edge: Edge) -> &'static str {
    match edge {
        Edge::Top => "top",
        Edge::Bottom => "bottom",
        Edge::Left => "left",
        Edge::Right => "right",
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        env, fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process,
    };

    use vde_core::{Edge, Rgb, Turn};
    use vde_theme::{Accent, Appearance};
    use vde_words::Language;

    use crate::{
        Afterwards, Arranged, AskedFor, AxisRange, Backing, Bend, Bindings, Buttons, Captures,
        Clicks, Clipboard, Codec, ColourFormat, ColourRange, ColourSample, Colours, Comes, Corner,
        Corners, Crosses, Day, Degrees, Depth, Desks, Detail, DeviceSound, Does, DrawingTablet,
        Ease, Easing, Editor, Error, Files, Filling, Films, Fitting, Flash, FocusRing, Gamepad,
        GamepadButton, Glass, GlobalShortcuts, Hearing, Hiding, Hours, Icons, InACorner, InTheMenu,
        InputCapture, Keyboard, KeyboardSize, Keyring, LastPart, LetterSpacing, Lid, LineSpacing,
        Macro, MacroRepeat, MacroStep, MacroTrigger, Magnifier, MagnifierShape, Marking, Motion,
        MouseButton, Movement, NightLight, Notifications, Numbered, OfDay, Offered, OnDesktop,
        Opens, OpensAt, OwnText, Pace, PageColours, PageFit, PageLayout, Painted, Panel, Part, Pdf,
        PenButton, PictureFile, Pictures, Pointer, Power, Powers, Preferences, ProgramSound,
        QuickMenu, QuickPart, QuickTile, RemoteControl, Resampling, Rest, Rule, Ruled, Screen,
        ScreenWallpaper, Session, SessionPart, Settings, SideBySide, SidePart, Sorted, Sound,
        Start, StartButton, StartPage, StartPart, StartPlace, StartStands, StickSettings,
        Strangers, Stroked, SuperAlone, SuperScroll, Switcher, Tasks, Tenths, Terminal,
        TerminalCursor, TerminalRightClick, TerminalTabs, Text, Tiles, Time, TipFeel, TitleBars,
        TitleButtons, Touchpad, Touchscreen, TriggerRange, TriggerSettings, Turns, Typing, Varies,
        Vpn, Wallpaper, Weather, WeatherPlace, When, WhenEmpty, Windows, X11Scale,
        taskbar::{
            self, ClockShows, DateLook, DesksLook, LetterSize, MiddleClick, OwnItem, PlayerButtons,
            ProgressLook,
        },
    };

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-config-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_places_of_the_weather_are_kept_in_their_order_and_no_finer_than_a_tenth() {
        let path = Path::new("settings.toml");
        let before = "[weather]\n\n[[weather.places]] # home\nname = \"Elmsby\"\nlatitude = \
                      52.4987\nlongitude = -13.44\n";

        let (mut settings, _) = Settings::parsed(path, before).unwrap();
        let elmsby = settings.weather.places[0].clone();

        assert_eq!(elmsby.latitude.degrees().to_bits(), 52.5_f64.to_bits());
        assert_eq!(elmsby.longitude.degrees().to_bits(), (-13.4_f64).to_bits());
        assert_eq!(settings.edited(path, before).unwrap(), before);

        let nordhaven = WeatherPlace {
            name: "Nordhaven".to_owned(),
            region: "Aurland".to_owned(),
            country_code: "NO".to_owned(),
            latitude: Tenths::of(61.23456),
            longitude: Tenths::of(5.0),
        };

        settings.weather.temperature = Some(Degrees::Fahrenheit);
        settings.weather.places.insert(0, nordhaven);

        let after = settings.edited(path, before).unwrap();
        let (again, skipped) = Settings::parsed(path, &after).unwrap();

        assert!(skipped.is_empty());
        assert_eq!(again.weather, settings.weather);
        assert!(after.contains("latitude = 61.2\n"), "{after}");
        assert!(after.contains("# home"), "{after}");

        settings.weather.places.clear();
        settings.weather.temperature = None;

        let emptied = settings.edited(path, &after).unwrap();

        assert_eq!(
            Settings::parsed(path, &emptied).unwrap().0.weather,
            Weather::default()
        );
    }

    #[test]
    fn what_is_set_up_of_each_item_of_the_taskbar_is_read_again_and_gone_once_it_is_as_at_first() {
        let path = Path::new("settings.toml");
        let mut settings = Settings::default();

        let panel = &mut settings.panel;

        panel.removes(Part::Desks);
        panel.moves(Part::Time, 0);
        panel.clock.has_seconds = true;
        panel.clock.second_zone = Some("Asia/Tokyo".to_owned());
        panel.apps.middle_click = MiddleClick::Close;
        panel.tray.tells_the_battery = true;
        panel.player.buttons = PlayerButtons::All;
        panel.desks_look = DesksLook::Numbers;
        panel.tray.icons_at_most = Some(4);

        let own = panel.adds_an_own(OwnItem {
            name: "Posters".to_owned(),
            opens: "/home/somebody/Posters".to_owned(),
            is_a_folder: true,
            ..OwnItem::default()
        });

        panel.moves(own.unwrap(), 2);

        let written = settings.edited(path, "").unwrap();
        let (mut again, skipped) = Settings::parsed(path, &written).unwrap();

        assert!(skipped.is_empty());
        assert_eq!(again.panel, settings.panel, "{written}");
        assert_eq!(again.edited(path, &written).unwrap(), written);

        again.panel.has_items_as_at_first();

        let emptied = again.edited(path, &written).unwrap();

        assert_eq!(
            Settings::parsed(path, &emptied).unwrap().0.panel,
            Panel::default(),
            "{emptied}"
        );
    }

    #[test]
    fn a_value_of_a_later_version_outlives_a_change_of_another_one() {
        let before = "accent = \"pink\" # mine\n\n[panel]\nthickness = 46\n# as I like it\nparts \
                      = [\"start\", \"of-tomorrow\", \"day\"] # all\n\n[[rules]]\nprogram = \
                      \"resolve\"\ntitle-bar = \"sideways\"\n";
        let path = Path::new("settings.toml");

        let (mut settings, _) = Settings::parsed(path, before).unwrap();

        settings.panel.thickness = 50;

        assert_eq!(
            settings.edited(path, before).unwrap(),
            before.replace("46", "50")
        );
    }

    #[test]
    fn a_value_of_a_later_version_gives_way_to_what_is_chosen_anew() {
        let before = "[panel]\nparts = [\"start\", \"of-tomorrow\"]\n";
        let path = Path::new("settings.toml");

        let (mut settings, _) = Settings::parsed(path, before).unwrap();

        settings.panel.parts = vec![Part::Start, Part::Day];

        assert_eq!(
            settings.edited(path, before).unwrap(),
            "[panel]\nparts = [\"start\", \"day\"]\n"
        );
    }

    #[test]
    fn a_file_that_was_closed_to_others_is_closed_to_them_once_it_is_written_anew() {
        const ONLY_THE_OWNER: u32 = 0o600;

        let folder = Folder::new("closed");
        let path = folder.0.join("config.toml");

        fs::write(&path, "before").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(ONLY_THE_OWNER)).unwrap();

        super::replaced(&path, "after").unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode();

        assert_eq!(fs::read_to_string(&path).unwrap(), "after");
        assert_eq!(mode & 0o777, ONLY_THE_OWNER);
    }

    fn everything() -> Settings {
        Settings {
            macros: vec![Macro {
                name: "Quick ping".to_owned(),
                is_on: true,
                trigger: Some(MacroTrigger::Button(MouseButton::Side)),
                repeat: MacroRepeat::WhileHeld,
                programs: vec!["steam_app_730".to_owned()],
                steps: vec![
                    MacroStep::KeyDown("e".parse().unwrap()),
                    MacroStep::Wait(45),
                    MacroStep::ButtonDown(MouseButton::Left),
                    MacroStep::ButtonUp(MouseButton::Left),
                    MacroStep::KeyUp("e".parse().unwrap()),
                ],
            }],
            appearance: Appearance::Light,
            is_satin: true,
            accent: Accent::Own(Rgb::new(0x12, 0xab, 0x34)),
            dresses_others: false,
            day: Day {
                follows: true,
                when: Turns::Sun,
                light_from: OfDay::at(6, 30),
                dark_from: OfDay::at(21, 0),
            },
            night_light: NightLight {
                is_on: true,
                when: When::Sunset,
                from: OfDay::at(21, 15),
                to: OfDay::at(6, 0),
                warmth: 2800,
            },
            keyboard: Keyboard {
                layout: Some("us,it".to_owned()),
                variant: "intl".to_owned(),
                options: vec!["ctrl:nocaps".to_owned()],
                repeats_after: 300,
                repeats_a_second: 40,
                locks_numbers: true,
            },
            keys: {
                let mut keys = Bindings::default();

                keys.change(Does::Close, vec!["super+q".parse().unwrap()]);
                keys.change(Does::Search, Vec::new());
                keys.begin("kate".to_owned(), "super+k".parse().unwrap());
                keys.super_alone = SuperAlone::Nothing;
                keys.super_scroll = SuperScroll::Desktops;
                keys.ask(
                    "org.example.Talk",
                    "talk",
                    AskedFor {
                        about: "Push to talk".to_owned(),
                        keys: "ctrl+shift+f9".parse().ok(),
                    },
                );
                keys.ask("org.example.Talk", "mute", AskedFor::default());
                keys.numbers.change(
                    Numbered::TakeToTheDesktop,
                    String::new().try_into().unwrap(),
                );
                keys
            },
            screens: BTreeMap::from([(
                "DP-1".to_owned(),
                Screen {
                    is_on: false,
                    is_main: true,
                    mode: Some("2560x1440@165".parse().unwrap()),
                    stands: Some("left-of DP-2".parse().unwrap()),
                    repeats: Some("DP-3".to_owned()),
                    turned: Turn::Quarter,
                    scale: Some(1.5),
                    varies: Varies::Always,
                    tears: false,
                    is_corrected: false,
                    is_hdr: true,
                    white_nits: 250,
                    range: ColourRange::Limited,
                    profile: Some("panel.icc".to_owned()),
                    white: Some(5500),
                },
            )]),
            text: Text {
                font: Some("Inter".to_owned()),
                fixed_font: Some("Hack".to_owned()),
                size: 1.25,
                fixed_size: Some(1.5),
                letter_spacing: LetterSpacing::Widest,
                line_spacing: LineSpacing::Wider,
            },
            icons: Icons {
                theme: Some("breeze".to_owned()),
                folders: "blue".to_owned(),
            },
            pointer: Pointer {
                theme: Some("Adwaita".to_owned()),
                size: Some(32),
                speed: -0.5,
                pace: Pace::Grows,
                scroll_speed: 1.5,
                scrolls_naturally: true,
                is_left_handed: true,
                scrolls_with_the_middle_held: true,
            },
            mice: BTreeMap::from([(
                "046d:4082:unit-1a2b3c4d".to_owned(),
                crate::MouseSettings {
                    dpi: Some(1600),
                    steps: vec![400, 800, 1600, 3200],
                    active_step: Some(2),
                    report_rate: Some(1000),
                },
            )]),
            touchpad: Touchpad {
                is_on: false,
                speed: 0.25,
                pace: Pace::Even,
                scroll_speed: 0.5,
                scrolls_naturally: false,
                taps: false,
                drags_after_a_tap: false,
                clicks: Clicks::ByPlace,
                rests_while_typing: false,
            },
            tablets: BTreeMap::from([(
                "A tablet Pen".to_owned(),
                DrawingTablet {
                    screen: Some("DP-1".to_owned()),
                    keeps_its_proportions: true,
                    area_width: 0.5,
                    area_height: 0.25,
                    area_across: 1.0,
                    area_down: 0.0,
                    tip_pressure: 0.1,
                    tip_feel: TipFeel::VeryFirm,
                    lower_button: PenButton::MiddleClick,
                    upper_button: PenButton::Nothing,
                    third_button: PenButton::Back,
                },
            )]),
            touchscreens: BTreeMap::from([(
                "ELAN2514:00 04F3:2BCE".to_owned(),
                Touchscreen {
                    screen: Some("HDMI-A-1".to_owned()),
                },
            )]),
            gamepads: BTreeMap::from([(
                "serial:aa:bb:cc:dd:ee:ff".to_owned(),
                Gamepad {
                    left_stick: StickSettings {
                        inner_dead_zone: 0.1,
                        outer_dead_zone: 0.05,
                        curve: 1.5,
                        invert_x: true,
                        invert_y: false,
                        range_x: Some(AxisRange {
                            min: -31000,
                            center: 250,
                            max: 32000,
                        }),
                        range_y: None,
                    },
                    right_stick: StickSettings::default(),
                    left_trigger: TriggerSettings {
                        inner_dead_zone: 0.05,
                        outer_dead_zone: 0.0,
                        curve: 1.25,
                        invert: false,
                        range: Some(TriggerRange { min: 4, max: 250 }),
                    },
                    right_trigger: TriggerSettings::default(),
                    swap_sticks: true,
                    swap_triggers: false,
                    buttons: BTreeMap::from([
                        (GamepadButton::South, GamepadButton::East),
                        (GamepadButton::East, GamepadButton::South),
                    ]),
                },
            )]),
            windows: Windows {
                title_bars: TitleBars::Large,
                shows_icons: false,
                buttons: TitleButtons::Left,
                double_click: crate::TitleBarClick::Minimize,
                middle_click: crate::TitleBarClick::SendBehind,
                right_click: crate::TitleBarClick::StayOnTop,
                x11_scale: X11Scale::Stretched,
                switcher: Switcher::Icons,
                typing: Typing::Follows,
                typing_after: 40,
                comes_forward: true,
                come_back: true,
                open_on_the_main_screen: true,
                are_arranged: true,
                darkens_unused: true,
            },
            side_by_side: SideBySide {
                look: Tiles::WithNames,
                gap: 3,
                corners: 4,
                marks_the_used: false,
                others_are_paler_by: 20,
                has_title_bars: true,
            },
            rules: vec![
                Rule {
                    program: "spotify".to_owned(),
                    ruled: Ruled {
                        desktop: Some(OnDesktop::One(3)),
                        opens_at: Some(OpensAt::Place { x: 20, y: 40 }),
                        ..Ruled::default()
                    },
                    ..Rule::default()
                },
                Rule {
                    is_on: false,
                    program: "org.mozilla.firefox".to_owned(),
                    title: "Picture-in-Picture".to_owned(),
                    ruled: Ruled {
                        stays_on_top: Some(true),
                        ..Ruled::default()
                    },
                    ..Rule::default()
                },
            ],
            motion: Motion {
                is_on: false,
                speed: 1.5,
                style: Movement::Depth,
                windows: Comes::Rising,
                windows_last: 90,
                windows_close: Some(Comes::Fading),
                windows_close_last: Some(95),
                windows_curve: Easing::Bounce,
                sizes_move: false,
                sizes_last: 91,
                sizes_curve: Easing::EaseInAndOut,
                desktops: Crosses::Fading,
                desktops_last: 92,
                desktops_curve: Easing::Linear,
                menus: Comes::AtOnce,
                menus_last: 93,
                menus_close: Some(Comes::Rising),
                menus_close_last: Some(96),
                menus_curve: Easing::Custom,
                notices: Crosses::AtOnce,
                notices_last: 94,
                notices_close: Some(Crosses::Fading),
                notices_close_last: Some(97),
                notices_curve: Easing::Bounce,
                curve: Bend::from([0.1, -0.2, 0.3, 1.4]),
            },
            glass: Glass {
                is_on: false,
                blur: 0.41,
                see_through: 0.42,
                grain: 0.43,
                taskbar: false,
                cards: false,
                menus: false,
                notifications: false,
                search: false,
            },
            panel: Panel {
                edge: Edge::Left,
                thickness: 56,
                screen: Some("DP-1".to_owned()),
                is_everywhere: true,
                shows_only_its_windows: true,
                floats: false,
                makes_way: false,
                hides: Hiding::WhenTouched,
                buttons: Buttons::Names,
                is_stacked: false,
                shows_previews: false,
                pinned: vec!["org.example.Editor".to_owned()],
                put_away: vec!["tray-program".to_owned()],
                never_shown: vec!["vde:clipboard".to_owned()],
                icon_order: vec!["tray-program".to_owned()],
                parts: vec![Part::Windows, Part::Space, Part::Time],
                removed: Some(vec![Part::Desks]),
                clock: taskbar::Clock {
                    shows: Some(ClockShows::Time),
                    date: DateLook::Numbers,
                    has_seconds: true,
                    has_the_week: true,
                    is_in_two_lines: true,
                    second_zone: Some("Asia/Tokyo".to_owned()),
                    size: LetterSize::Large,
                },
                apps: taskbar::Apps {
                    has_badges: false,
                    shows_progress: false,
                    middle_click: MiddleClick::Close,
                },
                tray: taskbar::Tray {
                    tells_the_battery: true,
                    unfolds_in_the_bar: true,
                    icons_at_most: Some(3),
                },
                player: taskbar::Player {
                    shows_the_title: false,
                    buttons: PlayerButtons::All,
                },
                desks_look: DesksLook::Numbers,
                progress_look: ProgressLook::Curve,
                own: vec![OwnItem {
                    number: 1,
                    name: "Posters".to_owned(),
                    icon: "folder".to_owned(),
                    opens: "/posters".to_owned(),
                    is_a_folder: true,
                    shows_its_name: true,
                }],
                is_locked: true,
            },
            desks: Desks {
                names: vec!["Studio".to_owned(), "Office".to_owned()],
                count: 2,
                are_apart: true,
                follows_the_window: false,
            },
            start: Start {
                opens: Opens::Search,
                opens_with: StartPage::All,
                pages: vec![StartPage::All, StartPage::Pinned],
                parts: vec![StartPart::MostUsed, StartPart::Pinned],
                places: vec![
                    StartPlace::Videos,
                    StartPlace::Own("/srv/harbour".into()),
                    StartPlace::Home,
                ],
                buttons: vec![StartButton::Lock],
                most_used: 9,
                has_a_sidebar: false,
                stands: StartStands::Middle,
                recent_files: false,
                pinned: vec!["org.example.Editor".to_owned()],
                width: 500,
                height: 700,
            },
            quick_menu: QuickMenu {
                parts: vec![QuickPart::Tiles, QuickPart::Player],
                tiles: vec![QuickTile::Dark, QuickTile::Network],
                small: vec![QuickTile::Dark],
                large: vec![QuickTile::Network],
            },
            notifications: Notifications {
                corner: Corner::BottomLeft,
                at_most: 3,
                seconds: 12,
                is_quiet: true,
                quiet_hours: crate::QuietHours {
                    is_on: true,
                    from: crate::OfDay::at(21, 30),
                    until: crate::OfDay::at(6, 45),
                    days: vec![crate::Weekday::Monday, crate::Weekday::Wednesday],
                },
                quiet_while_filmed: false,
                quiet_in_full_screen: false,
                silenced: vec!["Chat".to_owned(), "Mail".to_owned()],
                sounds: false,
                sound_theme: Some("ocean".to_owned()),
            },
            vpn: Vpn {
                trusted: vec!["7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11".to_owned()],
                tunnels: BTreeMap::from([(
                    "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11".to_owned(),
                    crate::TunnelApps {
                        mode: crate::TunnelAppsMode::Except,
                        apps: vec!["org.mozilla.firefox".to_owned()],
                    },
                )]),
            },
            language: Some(Language::German),
            time: Time {
                hours: Hours::Twelve,
                week_begins: crate::WeekBegins::Sunday,
            },
            rest: Rest {
                darkens_after: 0,
                darkens_after_on_battery: Some(5),
                locks: false,
                locks_when_left: true,
                finger_opens: false,
                shows_what_plays: false,
                sleeps_on_battery: 30,
                sleeps_on_power: 60,
                when_empty: WhenEmpty::Hibernate,
                lid: Lid::ScreensOff,
                ignores_lid_with_screen: false,
            },
            clipboard: Clipboard {
                keeps: 7,
                pastes: false,
                offers_downloads: true,
            },
            captures: Captures {
                asks: false,
                programs: BTreeMap::from([
                    ("/usr/bin/grim".to_owned(), true),
                    ("flatpak:org.example.Films".to_owned(), false),
                ]),
                recordings: Some(PathBuf::from("/tmp/recordings")),
            },
            remote_control: RemoteControl {
                programs: BTreeMap::from([
                    ("org.example.Helper".to_owned(), true),
                    ("com.example.Watcher".to_owned(), false),
                ]),
                clipboard: BTreeMap::from([("org.example.Helper".to_owned(), false)]),
            },
            input_capture: InputCapture {
                programs: BTreeMap::from([("org.deskflow.deskflow".to_owned(), true)]),
                clipboard: BTreeMap::from([("org.deskflow.deskflow".to_owned(), true)]),
            },
            global_shortcuts: GlobalShortcuts {
                programs: BTreeMap::from([
                    ("org.example.Talk".to_owned(), true),
                    ("org.example.Game".to_owned(), false),
                ]),
            },
            powers: Powers {
                unknown: Strangers::Allowed,
                programs: BTreeMap::from([
                    (
                        "/usr/bin/waybar".to_owned(),
                        BTreeMap::from([(Power::Overlay, true), (Power::ControlWindows, false)]),
                    ),
                    (
                        "flatpak:org.example.Game".to_owned(),
                        BTreeMap::from([(Power::HoldPointer, false)]),
                    ),
                ]),
            },
            keyring: Keyring {
                asks: false,
                locks_with_the_screen: false,
                locks_after: 15,
            },
            files: Files {
                arranged: Arranged::List,
                sorted: Sorted::Changed,
                is_falling: true,
                puts_folders_first: false,
                puts_hidden_last: true,
                shows_hidden: true,
                shows_previews: false,
                groups_photos_by_day: false,
                icon_size: 128,
                row_size: 40,
                sidebar: Some(300),
                columns: vec![Detail::Size, Detail::Owner],
                column_widths: BTreeMap::from([(Detail::Size, 120), (Detail::Owner, 140)]),
                side_parts: vec![SidePart::Drives, SidePart::Places],
                side_order: vec!["downloads".to_owned(), "home".to_owned()],
                side_hidden: vec!["music".to_owned()],
                menu: vec![InTheMenu::NewFolder, InTheMenu::Sorting],
            },
            editor: Editor {
                wraps: false,
                is_numbered: false,
                zoom: 150,
                tab_width: 8,
                uses_spaces: false,
            },
            pdf: Pdf {
                colours: PageColours::LikeTheDesktop,
                fit: PageFit::Page,
                layout: PageLayout::TwoAfterTheCover,
                goes_on_where_it_was: false,
            },
            terminal: Terminal {
                zoom: 120,
                colours: Some("nord".to_owned()),
                cursor: TerminalCursor::Bar,
                scrollback_lines: 50_000,
                restores: true,
                cursor_blinks: true,
                weight: 500,
                ligatures: true,
                padding: 12,
                shell: Some("/usr/bin/fish".to_owned()),
                rings: false,
                copies_on_select: true,
                lets_programs_copy: false,
                right_click: TerminalRightClick::Extend,
                asks_before_closing: false,
                tabs: TerminalTabs::Side,
                sidebar: Some(220),
                keys: BTreeMap::from([("copy".to_owned(), "ctrl+alt+c".parse().unwrap())]),
            },
            tasks: Tasks {
                shows_each_core: true,
            },
            pictures: Pictures {
                is_adjusted: false,
                afterwards: Afterwards::Copy,
                folder: Some(PathBuf::from("/srv/shots")),
                name: "%H".to_owned(),
                delay: 5,
                shows_the_pointer: true,
                is_told: false,
                tools: vec![Marking::Text, Marking::Pen],
                colour: Rgb::new(1, 2, 3),
                stroke: Stroked::Thick,
                filling: Filling::Tinted,
                is_rounded: false,
                is_dashed: true,
                text_size: 32,
                is_bold: false,
                backing: Backing::Card,
                recent: vec![Marking::Ellipse],
                file: PictureFile::Webp,
                last_part: Some(LastPart {
                    screen: "DP-1".to_owned(),
                    left: 10,
                    top: 20,
                    width: 300,
                    height: 200,
                    also: vec![LastPart {
                        screen: "DP-2".to_owned(),
                        left: -2250,
                        top: -340,
                        width: 300,
                        height: 200,
                        also: Vec::new(),
                    }],
                }),
                colour_format: ColourFormat::Oklch,
                colour_sample: ColourSample::Five,
                uploads: true,
                uploader: Some("beach".to_owned()),
                copies_the_link: false,
            },
            films: Films {
                shows_the_pointer: false,
                has_the_sound: false,
                has_the_microphone: true,
            },
            sound: Sound {
                rates: vec![44_100, 96_000],
                resampling: Some(Resampling::Fine),
                buffer: Some(256),
                devices: BTreeMap::from([(
                    "alsa_output.usb-dac.analog-stereo".to_owned(),
                    DeviceSound {
                        bits: Some(Depth::TwentyFour),
                        codec: Some(Codec::SbcXq),
                        rate: Some(96_000),
                        pause_when_taken_out: Some(false),
                    },
                )]),
                programs: BTreeMap::from([
                    (
                        "org.example.Player".to_owned(),
                        ProgramSound {
                            heard_as: vec!["player".to_owned()],
                            rate: Some(88_200),
                            resampling: Some(Resampling::Best),
                            buffer: Some(2048),
                        },
                    ),
                    ("org.example.Other".to_owned(), ProgramSound::default()),
                ]),
            },
            session: Session {
                without: vec![SessionPart::Clipboard, SessionPart::DriveHealth],
                closes_an_app_for_memory: false,
            },
            ease: Ease {
                is_in_high_contrast: true,
                colours: Colours::ForWeakGreen,
                focus_ring: FocusRing::Heavier,
                do_keys_stick: true,
                are_keys_held_for: 250,
                do_keys_rest_for: 300,
                enlarges_a_shaken_pointer: false,
                reads_the_screen: true,
                presses_by_letters: false,
                magnifier: Magnifier {
                    shape: MagnifierShape::PartOfTheScreen,
                    turns_light_to_dark: true,
                    follows_the_focus: false,
                },
                hearing: Hearing {
                    is_mono: true,
                    balance: 25,
                    flash: Flash::Screen,
                    notices_stay: true,
                },
                types_on_the_screen: true,
                keyboard_size: KeyboardSize::Large,
                does_the_keyboard_float: true,
                proposes_words: false,
                steers_by_the_number_pad: true,
                steers_at: 2000,
                clicks_by_resting: true,
                clicks_after: 1200,
            },
            corners: Corners {
                top_left: InACorner::AllWindows,
                top_right: InACorner::TheDesktop,
                bottom_left: InACorner::StartMenu,
                bottom_right: InACorner::Lock,
            },
            preferences: Preferences { sidebar: Some(280) },
            programs: BTreeMap::from([
                (
                    "vde-editor".to_owned(),
                    OwnText {
                        font: Some("Cantarell".to_owned()),
                        fixed_font: None,
                        text_size: Some(1.2),
                        fixed_text_size: Some(1.4),
                    },
                ),
                (
                    "vde-files".to_owned(),
                    OwnText {
                        fixed_font: Some("Hack".to_owned()),
                        ..OwnText::default()
                    },
                ),
            ]),
            wallpaper: Wallpaper {
                accent: Some(Rgb::new(1, 2, 3)),
                painted: Painted::Ember,
                fitting: Fitting::Fitted,
                picture: Some(PathBuf::from("/srv/a picture.png")),
                screens: BTreeMap::from([
                    (
                        "DP-1".to_owned(),
                        ScreenWallpaper {
                            picture: Some(PathBuf::from("/srv/other.png")),
                            painted: None,
                            fitting: Some(Fitting::Tiled),
                        },
                    ),
                    (
                        "HDMI-A-1".to_owned(),
                        ScreenWallpaper {
                            picture: None,
                            painted: Some(Painted::Lagoon),
                            fitting: Some(Fitting::Centred),
                        },
                    ),
                ]),
            },
            protocols: BTreeMap::from([
                ("zwlr_layer_shell_v1".to_owned(), Offered::Nobody),
                ("wp_fifo_manager_v1".to_owned(), Offered::OutsideSandboxes),
                ("of_the_future_v1".to_owned(), Offered::Everybody),
            ]),
            ..Settings::default()
        }
    }

    #[test]
    fn what_is_written_reads_the_same() {
        let folder = Folder::new("same");
        let path = folder.0.join("vde/settings.toml");

        for settings in [everything(), Settings::default(), everything()] {
            settings.write(&path).unwrap();

            assert_eq!(Settings::read(&path).unwrap().panel, settings.panel);
            assert_eq!(Settings::read(&path).unwrap().keyboard, settings.keyboard);
            assert_eq!(
                Settings::read(&path).unwrap().appearance,
                settings.appearance
            );
        }

        assert_eq!(Settings::read(&path).unwrap(), everything());
        assert_eq!(fs::read_dir(folder.0.join("vde")).unwrap().count(), 1);
    }

    #[test]
    fn nothing_of_sound_is_left_in_the_file_once_all_of_it_is_as_usual_again() {
        let folder = Folder::new("usual-sound");
        let path = folder.0.join("settings.toml");
        let mut settings = Settings::default();

        settings.sound.rates = vec![44_100];
        settings.sound.devices.insert(
            "speakers".to_owned(),
            DeviceSound {
                rate: Some(48_000),
                ..DeviceSound::default()
            },
        );
        settings.write(&path).unwrap();

        assert_eq!(Settings::read(&path).unwrap().sound, settings.sound);

        settings.sound.rates.clear();
        settings
            .sound
            .devices
            .insert("speakers".to_owned(), DeviceSound::default());
        settings.write(&path).unwrap();

        assert!(!fs::read_to_string(&path).unwrap().contains("sound"));
    }

    #[test]
    fn a_codec_is_written_by_its_name_and_one_that_is_not_known_spoils_nothing_and_stays() {
        let folder = Folder::new("codecs");
        let path = folder.0.join("settings.toml");

        fs::write(
            &path,
            "[sound]\nbuffer = 256\n\n[sound.devices.headset]\ncodec = \"of-the-future\"\nrate = 48000\n",
        )
        .unwrap();

        let mut settings = Settings::read(&path).unwrap();
        let read = DeviceSound {
            rate: Some(48_000),
            ..DeviceSound::default()
        };

        assert_eq!(settings.sound.buffer, Some(256));
        assert_eq!(settings.sound.devices["headset"], read);

        settings.write(&path).unwrap();

        assert!(fs::read_to_string(&path).unwrap().contains("of-the-future"));

        for codec in Codec::ALL {
            settings.sound.devices.get_mut("headset").unwrap().codec = Some(codec);
            settings.write(&path).unwrap();

            let written = format!("codec = \"{}\"", codec.name());

            assert!(fs::read_to_string(&path).unwrap().contains(&written));
            assert_eq!(Settings::read(&path).unwrap().sound, settings.sound);
        }

        settings.sound.devices.get_mut("headset").unwrap().codec = None;
        settings.write(&path).unwrap();

        assert!(!fs::read_to_string(&path).unwrap().contains("codec"));
    }

    #[test]
    fn headphones_pause_when_taken_out_until_their_device_says_otherwise() {
        const ADDRESS: &str = "AA:BB:CC:00:11:22";

        let folder = Folder::new("pause-when-taken-out");
        let path = folder.0.join("settings.toml");
        let card = Sound::card_of(ADDRESS);

        fs::write(
            &path,
            format!("[sound.devices.\"{card}\"]\ncodec = \"aac\"\n"),
        )
        .unwrap();

        let mut settings = Settings::read(&path).unwrap();

        assert_eq!(card, "bluez_card.AA_BB_CC_00_11_22");
        assert!(settings.sound.pauses_when_taken_out(ADDRESS));

        settings
            .sound
            .devices
            .get_mut(&card)
            .unwrap()
            .pause_when_taken_out = Some(false);
        settings.write(&path).unwrap();

        let read = Settings::read(&path).unwrap();

        assert!(!read.sound.pauses_when_taken_out(ADDRESS));
        assert_eq!(read.sound, settings.sound);

        settings
            .sound
            .devices
            .get_mut(&card)
            .unwrap()
            .pause_when_taken_out = None;
        settings.write(&path).unwrap();

        assert!(
            !fs::read_to_string(&path)
                .unwrap()
                .contains("pause-when-taken-out")
        );
    }

    #[test]
    fn what_the_person_wrote_beside_it_stays() {
        let folder = Folder::new("comments");
        let path = folder.0.join("settings.toml");

        fs::write(
            &path,
            "# mine\nappearance = \"dark\" # at night\nof-the-future = 3\n\n[screens]\nDP-1 = { scale = 2 }\n",
        )
        .unwrap();
        everything().write(&path).unwrap();

        let text = fs::read_to_string(&path).unwrap();

        assert!(text.contains("# mine\nappearance = \"light\" # at night\nof-the-future = 3"));
        assert_eq!(Settings::read(&path).unwrap(), everything());
    }

    #[test]
    fn who_is_offered_a_protocol_is_written_by_its_name_and_taken_back() {
        let folder = Folder::new("protocols");
        let path = folder.0.join("settings.toml");
        let before =
            "[protocols]\nof_the_future_v1 = \"nobody\" # later\nwl_compositor = \"nobody\"\n";

        fs::write(&path, before).unwrap();

        let changed = Settings::change_at(&path, |settings| {
            settings
                .protocols
                .insert("zwlr_layer_shell_v1".to_owned(), Offered::OutsideSandboxes);
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();

        assert!(text.starts_with(before), "{text}");
        assert!(
            text.contains("zwlr_layer_shell_v1 = \"outside-sandboxes\""),
            "{text}"
        );
        assert_eq!(Settings::read(&path).unwrap(), changed);

        Settings::change_at(&path, |settings| {
            settings.protocols.remove("zwlr_layer_shell_v1");
            settings.protocols.remove("wl_compositor");
        })
        .unwrap();

        let text = fs::read_to_string(&path).unwrap();

        assert_eq!(text, "[protocols]\nof_the_future_v1 = \"nobody\" # later\n");
    }

    #[test]
    fn a_settings_file_from_before_protocols_loads_as_it_did_and_gains_nothing() {
        let folder = Folder::new("older");
        let path = folder.0.join("settings.toml");
        let before = "version = 1\nappearance = \"light\"\n\n[desktops]\ncount = 3\n";

        fs::write(&path, before).unwrap();

        let settings = Settings::read(&path).unwrap();

        assert!(settings.protocols.is_empty());
        assert_eq!(settings.appearance, Appearance::Light);
        assert_eq!(settings.desks.count, 3);

        settings.write(&path).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let folder = Folder::new("broken");
        let path = folder.0.join("settings.toml");

        fs::write(&path, "appearance = ").unwrap();

        assert!(matches!(everything().write(&path), Err(Error::Edit { .. })));
        assert_eq!(fs::read_to_string(&path).unwrap(), "appearance = ");
    }

    #[test]
    fn a_changed_rule_keeps_what_was_written_by_hand_and_the_others_stay_as_they_were() {
        let folder = Folder::new("rules-by-hand");
        let path = folder.0.join("settings.toml");
        let first = "# the terminal\n[[rules]]\nprogram = \"terminal\" # mine\nof-the-future = 3\nopacity = 90\n";
        let second = "\n[[rules]]\nprogram = \"editor\"\ndesktop = 2\n\n[rules.size]\nwidth = 800 # wide\nheight = 600\n";

        fs::write(&path, format!("{first}{second}")).unwrap();

        let changed = Settings::change_at(&path, |settings| {
            settings.rules[0].ruled.opacity = Some(80);
            settings.rules[0].ruled.stays_on_top = Some(true);
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();

        assert_eq!(
            text,
            format!(
                "{}{second}",
                first.replace("90\n", "80\nstays-on-top = true\n")
            )
        );
        assert_eq!(Settings::read(&path).unwrap(), changed);
    }

    #[test]
    fn rules_that_change_places_or_go_take_what_was_written_about_them() {
        let folder = Folder::new("rules-order");
        let path = folder.0.join("settings.toml");
        let before = "version = 1\n\n# first\n[[rules]]\nprogram = \"one\"\nextra = 1\n\n[rules.size]\nwidth = 800\nheight = 600\n\n# second\n[[rules]]\nprogram = \"two\"\nextra = 2\n\n[desktops]\ncount = 3\n";

        fs::write(&path, before).unwrap();

        let changed = Settings::change_at(&path, |settings| settings.rules.swap(0, 1)).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let at = |said: &str| {
            text.find(said)
                .unwrap_or_else(|| panic!("{said} in {text}"))
        };

        assert!(at("# second") < at("extra = 2"), "{text}");
        assert!(at("extra = 2") < at("# first"), "{text}");
        assert!(at("# first") < at("width = 800"), "{text}");
        assert!(at("width = 800") < at("[desktops]"), "{text}");
        assert_eq!(Settings::read(&path).unwrap(), changed);

        let changed = Settings::change_at(&path, |settings| {
            settings.rules.remove(0);
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();

        assert!(!text.contains("two") && !text.contains("second"), "{text}");
        assert!(
            text.contains("# first\n[[rules]]\nprogram = \"one\"\nextra = 1\n"),
            "{text}"
        );
        assert_eq!(Settings::read(&path).unwrap(), changed);
    }

    #[test]
    fn a_rule_given_another_program_keeps_its_table_and_one_switched_on_loses_the_word() {
        let folder = Folder::new("rules-renamed");
        let path = folder.0.join("settings.toml");

        fs::write(
            &path,
            "rules = [{ program = \"one\", on = false, extra = 1 }]\n",
        )
        .unwrap();

        let changed = Settings::change_at(&path, |settings| {
            settings.rules[0].is_on = true;
            settings.rules[0].program = "two".to_owned();
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();

        assert!(text.contains("extra = 1"), "{text}");
        assert!(text.contains("\"two\""), "{text}");
        assert!(!text.contains("on = "), "{text}");
        assert_eq!(Settings::read(&path).unwrap(), changed);
    }

    #[test]
    fn a_file_that_is_a_link_stays_one() {
        let folder = Folder::new("link");
        let kept = folder.0.join("kept.toml");
        let path = folder.0.join("settings.toml");

        fs::write(&kept, "").unwrap();
        std::os::unix::fs::symlink(&kept, &path).unwrap();
        everything().write(&path).unwrap();

        assert!(path.is_symlink());
        assert_eq!(Settings::read(&kept).unwrap(), everything());
    }

    #[test]
    fn a_screens_profile_and_white_are_read_written_left_out_when_unset_and_absent_from_older_files()
     {
        let folder = Folder::new("screen-profile");
        let path = folder.0.join("settings.toml");
        let older = "version = 1\n\n[screens.DP-1]\nhdr = true\ncorrected = false\n";

        fs::write(&path, older).unwrap();

        let loaded = Settings::read(&path).unwrap();

        assert_eq!(loaded.screens["DP-1"].profile, None);
        assert_eq!(loaded.screens["DP-1"].white, None);
        assert!(loaded.screens["DP-1"].is_hdr && !loaded.screens["DP-1"].is_corrected);

        Settings::change_at(&path, |settings| {
            let screen = settings.screens.get_mut("DP-1").unwrap();

            screen.profile = Some("panel.icc".to_owned());
            screen.white = Some(5000);
        })
        .unwrap();

        let text = fs::read_to_string(&path).unwrap();
        let read = Settings::read(&path).unwrap();

        assert!(text.contains("profile = \"panel.icc\""), "{text}");
        assert!(text.contains("white = 5000"), "{text}");
        assert_eq!(read.screens["DP-1"].profile.as_deref(), Some("panel.icc"));
        assert_eq!(read.screens["DP-1"].white, Some(5000));

        Settings::change_at(&path, |settings| {
            let screen = settings.screens.get_mut("DP-1").unwrap();

            screen.profile = None;
            screen.white = None;
        })
        .unwrap();

        let text = fs::read_to_string(&path).unwrap();

        assert!(
            !text.contains("profile") && !text.contains("white"),
            "{text}"
        );
    }

    #[test]
    fn a_screens_colour_range_is_read_written_left_out_when_usual_and_loaded_from_older_files() {
        let folder = Folder::new("colour-range");
        let path = folder.0.join("settings.toml");
        let older = "version = 1\n\n[screens.HDMI-A-1]\nhdr = true\n";

        fs::write(&path, older).unwrap();

        let loaded = Settings::read(&path).unwrap();

        assert_eq!(loaded.screens["HDMI-A-1"].range, ColourRange::Automatic);

        for (range, written) in [
            (ColourRange::Full, "range = \"full\""),
            (ColourRange::Limited, "range = \"limited\""),
        ] {
            let mut settings = loaded.clone();

            settings.screens.get_mut("HDMI-A-1").unwrap().range = range;
            settings.write(&path).unwrap();

            let text = fs::read_to_string(&path).unwrap();

            assert!(text.contains(written), "{text}");
            assert_eq!(
                Settings::read(&path).unwrap().screens["HDMI-A-1"].range,
                range
            );
        }

        let mut back = Settings::read(&path).unwrap();

        back.screens.get_mut("HDMI-A-1").unwrap().range = ColourRange::Automatic;
        back.write(&path).unwrap();

        let text = fs::read_to_string(&path).unwrap();

        assert!(!text.contains("range"), "{text}");
        assert_eq!(
            Settings::read(&path).unwrap().screens["HDMI-A-1"].range,
            ColourRange::Automatic
        );
    }

    #[test]
    fn the_first_day_of_the_week_is_read_written_left_out_when_usual_and_unknown_words_are_kept() {
        let folder = Folder::new("week-begins");
        let path = folder.0.join("settings.toml");

        fs::write(&path, "version = 1\n\n[time]\nhours = \"twenty-four\"\n").unwrap();

        let loaded = Settings::read(&path).unwrap();

        assert_eq!(loaded.time.week_begins, crate::WeekBegins::Language);

        for (day, written) in [
            (crate::WeekBegins::Monday, "week-begins = \"monday\""),
            (crate::WeekBegins::Tuesday, "week-begins = \"tuesday\""),
            (crate::WeekBegins::Wednesday, "week-begins = \"wednesday\""),
            (crate::WeekBegins::Thursday, "week-begins = \"thursday\""),
            (crate::WeekBegins::Friday, "week-begins = \"friday\""),
            (crate::WeekBegins::Saturday, "week-begins = \"saturday\""),
            (crate::WeekBegins::Sunday, "week-begins = \"sunday\""),
        ] {
            let mut settings = loaded.clone();

            settings.time.week_begins = day;
            settings.write(&path).unwrap();

            let text = fs::read_to_string(&path).unwrap();

            assert!(text.contains(written), "{text}");
            assert_eq!(Settings::read(&path).unwrap().time.week_begins, day);
        }

        let mut back = Settings::read(&path).unwrap();

        back.time.week_begins = crate::WeekBegins::Language;
        back.write(&path).unwrap();

        let text = fs::read_to_string(&path).unwrap();

        assert!(!text.contains("week-begins"), "{text}");
        assert_eq!(
            Settings::read(&path).unwrap().time.week_begins,
            crate::WeekBegins::Language
        );

        let unknown = "version = 1\n\n[time]\nhours = \"twenty-four\"\nweek-begins = \"funday\"\n";

        fs::write(&path, unknown).unwrap();

        let (read, skipped) = super::understood::<Settings>(unknown).unwrap();

        assert_eq!(read.time.week_begins, crate::WeekBegins::Language);
        assert_eq!(
            Settings::read(&path).unwrap().time.week_begins,
            crate::WeekBegins::Language
        );
        assert!(
            skipped
                .iter()
                .any(|entry| entry.to_string() == "time.week-begins"),
            "{skipped:?}"
        );

        Settings::change_at(&path, |settings| {
            settings.time.hours = Hours::Twelve;
        })
        .unwrap();

        let text = fs::read_to_string(&path).unwrap();

        assert!(text.contains("week-begins = \"funday\""), "{text}");
    }
}
