#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    time::Instant,
};

use vde_aloud::{Bounds, Node, Role, State};
use vde_config::Settings;
use vde_core::{Key, KeyEvent, Modifiers, Rgb};
use vde_theme::{Appearance, Wear, contrast};
use vde_widgets::{Letters, Measure, Moving, Rect, Shape, Tint};

use super::{
    Offscreen,
    walk::{Walked, focused_in, name_of, takes_a_name},
};
use crate::{app::App, element::Tone};

const MINIMUM_TARGET_SIDE: f32 = 24.0;
const TARGET_RADIUS: f32 = 12.0;
const USUAL_CONTRAST: f32 = 4.5;
const HIGH_CONTRAST: f32 = 9.0;
const OFF_OPACITY: f32 = 0.56;
const INVISIBLE_OPACITY: f32 = 0.05;
const MAX_WALK_STEPS: usize = 600;
const NEARBY_MARGIN: f32 = 24.0;
const FOCUS_RING_MARGIN: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChecked {
    Dark,
    Light,
    DarkHighContrast,
    LightHighContrast,
}

impl ThemeChecked {
    pub const ALL: [Self; 4] = [
        Self::Dark,
        Self::Light,
        Self::DarkHighContrast,
        Self::LightHighContrast,
    ];

    pub const fn is_high_contrast(self) -> bool {
        matches!(self, Self::DarkHighContrast | Self::LightHighContrast)
    }

    pub fn settings(self) -> Settings {
        let mut settings = Settings::default();

        match self {
            Self::Dark => {
                settings.appearance = Appearance::Dark;
                settings.ease.is_in_high_contrast = false;
            }

            Self::Light => {
                settings.appearance = Appearance::Light;
                settings.ease.is_in_high_contrast = false;
            }

            Self::DarkHighContrast => {
                settings.appearance = Appearance::Dark;
                settings.ease.is_in_high_contrast = true;
            }

            Self::LightHighContrast => {
                settings.appearance = Appearance::Light;
                settings.ease.is_in_high_contrast = true;
            }
        }

        settings
    }
}

impl fmt::Display for ThemeChecked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::DarkHighContrast => "dark high contrast",
            Self::LightHighContrast => "light high contrast",
        };

        formatter.write_str(name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSize {
    Usual,
    Twice,
}

impl fmt::Display for TextSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usual => formatter.write_str("100%"),
            Self::Twice => formatter.write_str("200%"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionKind {
    Nameless,
    Roleless,
    Unreached,
    FocusNotSeen,
    FocusInCircles,
    FocusLostAfterDialog,
    LowContrast,
    SmallTarget,
    CutOffAtTwiceText,
    ToldByColorAlone,
    RepeatsWhatIsSeen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exception {
    pub kind: ExceptionKind,
    pub words: &'static str,
    pub reason: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FindingKind {
    Nameless {
        role: Role,
        within: String,
    },
    Roleless {
        role: Role,
        within: String,
    },
    Unreached {
        role: Role,
        within: String,
    },
    FocusNotSeen {
        role: Role,
    },
    FocusInCircles {
        repeated: Vec<String>,
        unvisited: usize,
    },
    FocusLostAfterDialog {
        before: String,
    },
    LowContrast {
        foreground: Rgb,
        background: Rgb,
        ratio: f32,
        promised: f32,
    },
    SmallTarget {
        role: Role,
        width: i32,
        height: i32,
    },
    CutOffAtTwiceText {
        shown: String,
    },
    ToldByColorAlone {
        tone: Tone,
    },
    RepeatsWhatIsSeen,
}

impl FindingKind {
    pub const fn exception_kind(&self) -> ExceptionKind {
        match self {
            Self::Nameless { .. } => ExceptionKind::Nameless,
            Self::Roleless { .. } => ExceptionKind::Roleless,
            Self::Unreached { .. } => ExceptionKind::Unreached,
            Self::FocusNotSeen { .. } => ExceptionKind::FocusNotSeen,
            Self::FocusInCircles { .. } => ExceptionKind::FocusInCircles,
            Self::FocusLostAfterDialog { .. } => ExceptionKind::FocusLostAfterDialog,
            Self::LowContrast { .. } => ExceptionKind::LowContrast,
            Self::SmallTarget { .. } => ExceptionKind::SmallTarget,
            Self::CutOffAtTwiceText { .. } => ExceptionKind::CutOffAtTwiceText,
            Self::ToldByColorAlone { .. } => ExceptionKind::ToldByColorAlone,
            Self::RepeatsWhatIsSeen => ExceptionKind::RepeatsWhatIsSeen,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: FindingKind,
    pub words: String,
    pub place: Bounds,
    pub theme: ThemeChecked,
    pub text: TextSize,
}

impl Finding {
    fn is_exempt(&self, exceptions: &[Exception]) -> bool {
        let kind = self.kind.exception_kind();

        exceptions
            .iter()
            .any(|exception| exception.kind == kind && exception.words == self.words)
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let place = self.place;

        write!(
            formatter,
            "[{} | text {}] at {},{} {}x{} ({:?}): ",
            self.theme, self.text, place.x, place.y, place.width, place.height, self.words
        )?;

        match &self.kind {
            FindingKind::Nameless { role, within } => {
                write!(formatter, "nameless {} in {:?}", role.name(), within)
            }

            FindingKind::Roleless { role, within } => {
                write!(
                    formatter,
                    "interactive control has non-interactive role {} in {:?}",
                    role.name(),
                    within
                )
            }

            FindingKind::Unreached { role, within } => {
                write!(
                    formatter,
                    "unreached by keys: {} in {:?}",
                    role.name(),
                    within
                )
            }

            FindingKind::FocusNotSeen { role } => {
                write!(formatter, "focus is not seen on {}", role.name())
            }

            FindingKind::FocusInCircles {
                repeated,
                unvisited,
            } => {
                write!(
                    formatter,
                    "focus goes in circles over {:?} ({} unvisited)",
                    repeated, unvisited
                )
            }

            FindingKind::FocusLostAfterDialog { before } => {
                write!(
                    formatter,
                    "focus lost after dialog closed (was {:?})",
                    before
                )
            }

            FindingKind::LowContrast {
                foreground,
                background,
                ratio,
                promised,
            } => {
                write!(
                    formatter,
                    "low contrast {:.2}:1 (promised {:.1}:1, fg #{:02x}{:02x}{:02x} on #{:02x}{:02x}{:02x})",
                    ratio,
                    promised,
                    foreground.red,
                    foreground.green,
                    foreground.blue,
                    background.red,
                    background.green,
                    background.blue
                )
            }

            FindingKind::SmallTarget {
                role,
                width,
                height,
            } => {
                write!(
                    formatter,
                    "target smaller than 24x24: {} ({}x{})",
                    role.name(),
                    width,
                    height
                )
            }

            FindingKind::CutOffAtTwiceText { shown } => {
                write!(formatter, "cut off at twice text size: {:?}", shown)
            }

            FindingKind::ToldByColorAlone { tone } => {
                write!(formatter, "told by color alone ({tone:?})")
            }

            FindingKind::RepeatsWhatIsSeen => formatter.write_str("says again what is seen"),
        }
    }
}

#[derive(Debug, Default)]
pub struct Checked {
    pub findings: Vec<Finding>,
    pub stops: usize,
    pub unknown_behind: usize,
}

impl Checked {
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    pub fn assert_clean(&self) {
        assert!(self.is_clean(), "accessibility check failed:\n{self}");
    }
}

impl fmt::Display for Checked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.findings.is_empty() {
            return write!(
                formatter,
                "clean ({} stops, {} over pictures)",
                self.stops, self.unknown_behind
            );
        }

        writeln!(formatter, "{} finding(s):", self.findings.len())?;

        for (index, finding) in self.findings.iter().enumerate() {
            writeln!(formatter, "  {}. {finding}", index + 1)?;
        }

        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TargetBox {
    pub id: u64,
    pub rect: Rect,
    pub is_inline_link: bool,
    pub is_container_of: Option<u64>,
}

pub fn target_meets_size(target: &TargetBox, others: &[TargetBox], ancestors: &[u64]) -> bool {
    if target.rect.width >= MINIMUM_TARGET_SIDE && target.rect.height >= MINIMUM_TARGET_SIDE {
        return true;
    }

    if target.is_inline_link {
        return true;
    }

    let cx = target.rect.x + target.rect.width / 2.0;
    let cy = target.rect.y + target.rect.height / 2.0;

    for other in others {
        if other.id == target.id
            || ancestors.contains(&other.id)
            || other.is_container_of == Some(target.id)
        {
            continue;
        }

        let closest_x = cx.clamp(other.rect.x, other.rect.x + other.rect.width);
        let closest_y = cy.clamp(other.rect.y, other.rect.y + other.rect.height);
        let dx = cx - closest_x;
        let dy = cy - closest_y;

        if dx * dx + dy * dy < TARGET_RADIUS * TARGET_RADIUS {
            return false;
        }

        let other_is_small =
            other.rect.width < MINIMUM_TARGET_SIDE || other.rect.height < MINIMUM_TARGET_SIDE;

        if other_is_small {
            let ocx = other.rect.x + other.rect.width / 2.0;
            let ocy = other.rect.y + other.rect.height / 2.0;
            let cdx = cx - ocx;
            let cdy = cy - ocy;

            if cdx * cdx + cdy * cdy < MINIMUM_TARGET_SIDE * MINIMUM_TARGET_SIDE {
                return false;
            }
        }
    }

    true
}

#[derive(Default)]
struct SeenNode {
    name: String,
    role: Role,
    within: String,
    bounds: Bounds,
    is_nameless: bool,
    is_roleless: bool,
    is_worked: bool,
    is_reached: bool,
    is_enabled: bool,
}

#[derive(Clone, Copy, Default)]
struct Within<'a> {
    name: &'a str,
    is_a_focused_list: bool,
    is_the_title_bar: bool,
}

impl<A: App> Offscreen<A> {
    pub fn check(&mut self) -> Checked {
        self.check_with(&[])
    }

    pub fn check_with(&mut self, exceptions: &[Exception]) -> Checked {
        let was_heard = self.face.is_heard;
        let original_settled = self.face.settled;
        let original_measure = self.face.measure.clone();
        let original_focused = self.face.focused;
        let original_led = self.face.is_led_by_keys;
        let original_wear = self.face.wear;

        self.face.is_told_of_the_screen_reader(true);
        self.face.settle(Instant::now());

        let mut findings = Vec::new();
        let mut unknown_behind = 0;

        if let Some(before) = self.face.focus_lost_after_dialog.clone() {
            findings.push(Finding {
                kind: FindingKind::FocusLostAfterDialog { before },
                words: self.face.app.title(),
                place: Bounds::default(),
                theme: ThemeChecked::Dark,
                text: TextSize::Usual,
            });
        }

        let initial_window = self.face.heard(true).window;
        let initial_shapes = self.all_shapes();
        let initial_texts = text_strings_in(&initial_shapes);

        let walked_stops = self.check_walk_and_focus(&initial_shapes, &mut findings);

        self.check_targets(&initial_window, &mut findings);
        self.check_color_alone(&initial_shapes, &initial_window, &mut findings);
        self.check_repeated_hints(&initial_shapes, &mut findings);

        for theme in ThemeChecked::ALL {
            let settings = theme.settings();

            self.face.checked_theme = Some(settings.theme());
            self.face.is_settled(&settings, Instant::now());
            self.face.settle(Instant::now());

            let shapes = self.all_shapes();
            let window = self.face.heard(true).window;

            unknown_behind += check_contrast(
                &shapes,
                &window,
                ContrastContext {
                    wear: &self.face.wear,
                    measure: &self.face.measure,
                    factor: self.face.extent.factor(),
                    dialog_card: self.face.dialog_card,
                    theme,
                    is_worked: self.face.is_worked_by_screen_readers(),
                },
                &mut findings,
            );
        }

        self.face.checked_theme = None;
        self.face.is_settled(&Settings::default(), Instant::now());

        let twice = doubled_measure(&original_measure);
        let extent = self.face.extent;

        self.face.fits(extent, Some(twice));
        self.face.settle(Instant::now());

        let twice_shapes = self.all_shapes();
        let twice_window = self.face.heard(true).window;

        self.check_twice_text(&initial_texts, &twice_shapes, &twice_window, &mut findings);

        self.face.settled = original_settled;
        self.face.fits(extent, Some(original_measure));
        self.face.wear = original_wear;
        self.face.focused = original_focused;
        self.face.is_led_by_keys = original_led;
        self.face.is_stale = true;
        self.face.settle(Instant::now());

        if !was_heard {
            self.face.is_told_of_the_screen_reader(false);
        }

        findings.retain(|finding| !finding.is_exempt(exceptions));

        Checked {
            findings,
            stops: walked_stops,
            unknown_behind,
        }
    }

    pub(super) fn walk_summary(&mut self) -> Walked {
        self.face.is_told_of_the_screen_reader(true);
        self.face.settle(Instant::now());

        let mut seen = BTreeMap::new();
        let mut reached_containers = HashSet::new();
        let mut stops = HashSet::new();
        let mut first = None;

        for _ in 0..MAX_WALK_STEPS {
            let window = self.face.heard(true).window;
            let focused = focused_in(&window);

            note_tree(
                &window,
                Within::default(),
                &mut seen,
                &mut reached_containers,
            );

            if let Some(focused) = focused {
                if first == Some(focused) && stops.len() > 1 {
                    break;
                }

                first.get_or_insert(focused);
                stops.insert(focused);
            }

            self.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
        }

        let describe = |one: &SeenNode| {
            format!(
                "{} {:?} in {:?} at {},{} {}x{}",
                one.role.name(),
                one.name,
                one.within,
                one.bounds.x,
                one.bounds.y,
                one.bounds.width,
                one.bounds.height
            )
        };

        Walked {
            stops: stops.len(),
            nameless: seen
                .values()
                .filter(|one| one.is_nameless)
                .map(describe)
                .collect(),
            unreached: seen
                .values()
                .filter(|one| one.is_worked && !one.is_reached)
                .map(describe)
                .collect(),
        }
    }

    fn all_shapes(&self) -> Vec<Shape> {
        let mut shapes = self.shapes();

        shapes.extend(self.face.risen.iter().cloned());
        shapes
    }

    fn check_walk_and_focus(
        &mut self,
        initial_shapes: &[Shape],
        findings: &mut Vec<Finding>,
    ) -> usize {
        let mut seen = BTreeMap::new();
        let mut reached_containers: HashSet<u64> = HashSet::new();
        let mut order: Vec<u64> = Vec::new();
        let mut stops: HashSet<u64> = HashSet::new();
        let mut first = None;
        let mut unseen_focus: HashSet<u64> = HashSet::new();
        let mut previous_shapes = initial_shapes.to_vec();
        let factor = self.face.extent.factor();

        let mut repeated_at: Option<(u64, Vec<String>)> = None;

        for direction in [Modifiers::NONE, Modifiers::SHIFT] {
            let mut dir_seen: HashSet<u64> = HashSet::new();
            let mut last_id: Option<u64> = None;

            for step in 0..MAX_WALK_STEPS {
                let window = self.face.heard(true).window;
                let focused = focused_in(&window);

                note_tree(
                    &window,
                    Within::default(),
                    &mut seen,
                    &mut reached_containers,
                );

                if let Some(focused_id) = focused {
                    if first == Some(focused_id) && stops.len() > 1 && direction == Modifiers::NONE
                    {
                        break;
                    }

                    if !dir_seen.insert(focused_id) {
                        let is_stuck_on_one = dir_seen.len() == 1;
                        let is_sub_loop = last_id != Some(focused_id);

                        if is_stuck_on_one || is_sub_loop {
                            let start = order.iter().position(|id| *id == focused_id).unwrap_or(0);
                            let repeated: Vec<String> = order[start..]
                                .iter()
                                .filter_map(|id| name_of(&window, *id))
                                .collect();

                            repeated_at = Some((focused_id, repeated));
                        }

                        break;
                    }

                    last_id = Some(focused_id);

                    if (step > 0 || direction == Modifiers::SHIFT)
                        && self.face.is_led_by_keys
                        && !unseen_focus.contains(&focused_id)
                        && let Some(node) = node_of(&window, focused_id)
                    {
                        let now_shapes = self.all_shapes();
                        let is_seen = focus_is_visible(
                            node,
                            &now_shapes,
                            &previous_shapes,
                            &self.face.wear,
                            factor,
                        );

                        if !is_seen {
                            unseen_focus.insert(focused_id);
                            findings.push(Finding {
                                kind: FindingKind::FocusNotSeen { role: node.role },
                                words: node.name.clone(),
                                place: node.bounds,
                                theme: ThemeChecked::Dark,
                                text: TextSize::Usual,
                            });
                        }

                        previous_shapes = now_shapes;
                    }

                    first.get_or_insert(focused_id);
                    stops.insert(focused_id);
                    order.push(focused_id);
                }

                self.types(&KeyEvent::pressed(Key::Tab, direction));
            }

            let unvisited = seen
                .values()
                .filter(|one| one.is_worked && !one.is_reached)
                .count();

            if unvisited == 0 {
                repeated_at = None;
                break;
            }
        }

        if let Some((focused_id, repeated)) = repeated_at {
            let unvisited = seen
                .values()
                .filter(|one| one.is_worked && !one.is_reached)
                .count();

            if unvisited > 0 {
                let window = self.face.heard(true).window;

                findings.push(Finding {
                    kind: FindingKind::FocusInCircles {
                        repeated,
                        unvisited,
                    },
                    words: name_of(&window, focused_id).unwrap_or_default(),
                    place: bounds_of_id(&window, focused_id).unwrap_or_default(),
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }
        }

        for one in seen.values() {
            if one.is_nameless {
                findings.push(Finding {
                    kind: FindingKind::Nameless {
                        role: one.role,
                        within: one.within.clone(),
                    },
                    words: one.name.clone(),
                    place: one.bounds,
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }

            if one.is_roleless {
                findings.push(Finding {
                    kind: FindingKind::Roleless {
                        role: one.role,
                        within: one.within.clone(),
                    },
                    words: one.name.clone(),
                    place: one.bounds,
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }

            if one.is_worked && !one.is_reached {
                findings.push(Finding {
                    kind: FindingKind::Unreached {
                        role: one.role,
                        within: one.within.clone(),
                    },
                    words: one.name.clone(),
                    place: one.bounds,
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }
        }

        stops.len()
    }

    fn check_targets(&self, window: &Node, findings: &mut Vec<Finding>) {
        let mut boxes = Vec::new();
        let mut meta: Vec<(u64, Role, String, Bounds, Vec<u64>)> = Vec::new();

        collect_targets(window, &[], false, &mut boxes, &mut meta);

        for (index, (id, role, name, bounds, ancestors)) in meta.into_iter().enumerate() {
            let target = &boxes[index];

            if target.rect.width <= 0.0 || target.rect.height <= 0.0 {
                continue;
            }

            if !target_meets_size(target, &boxes, &ancestors) {
                findings.push(Finding {
                    kind: FindingKind::SmallTarget {
                        role,
                        width: bounds.width,
                        height: bounds.height,
                    },
                    words: name,
                    place: bounds,
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }

            let _ = id;
        }
    }

    fn check_repeated_hints(&self, shapes: &[Shape], findings: &mut Vec<Finding>) {
        let factor = self.face.extent.factor();
        let measure = &self.face.measure;
        let texts = visible_texts_in(shapes, measure, self.face.dialog_card);

        for target in &self.face.page.targets {
            let Some(told) = target.told.as_deref() else {
                continue;
            };

            if !rects_overlap(self.face.page.view_of_region(target.region), target.rect) {
                continue;
            }

            if let Some(card) = self.face.dialog_card
                && !rects_overlap(card, target.rect)
            {
                continue;
            }

            if repeats_what_is_seen(target.rect, told, &texts) {
                findings.push(Finding {
                    kind: FindingKind::RepeatsWhatIsSeen,
                    words: told.to_owned(),
                    place: logical_bounds(target.rect, factor),
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }
        }

        for hint in &self.face.page.hints {
            if !rects_overlap(self.face.page.view_of_region(hint.region), hint.place) {
                continue;
            }

            if let Some(card) = self.face.dialog_card
                && !rects_overlap(card, hint.place)
            {
                continue;
            }

            if repeats_what_is_seen(hint.place, &hint.words, &texts) {
                findings.push(Finding {
                    kind: FindingKind::RepeatsWhatIsSeen,
                    words: hint.words.clone(),
                    place: logical_bounds(hint.place, factor),
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }
        }
    }

    fn check_color_alone(&self, shapes: &[Shape], _window: &Node, findings: &mut Vec<Finding>) {
        let wear = self.face.wear;
        let factor = self.face.extent.factor();
        let text_rects = text_and_icon_rects(shapes, &self.face.measure);

        for shape in shapes {
            let (rect, tint) = match shape {
                Shape::Fill { rect, tint, .. } => (*rect, *tint),
                Shape::Wedge { rect, tint, .. } => (*rect, *tint),

                Shape::Moving(Moving::Swelling {
                    rests,
                    swells,
                    tint,
                    lit,
                    is_on,
                    ..
                }) => {
                    if *is_on {
                        (*swells, *lit)
                    } else {
                        (*rests, *tint)
                    }
                }

                _ => continue,
            };

            if tint.opacity <= INVISIBLE_OPACITY {
                continue;
            }

            let Some(tone) = semantic_tone(tint.colour, &wear) else {
                continue;
            };

            if rect.width <= 0.0 || rect.height <= 0.0 {
                continue;
            }

            let padded = rect.inset(-NEARBY_MARGIN * factor);
            let has_word_or_sign = text_rects.iter().any(|other| rects_overlap(padded, *other));

            if !has_word_or_sign {
                findings.push(Finding {
                    kind: FindingKind::ToldByColorAlone { tone },
                    words: format!("{tone:?} indicator"),
                    place: logical_bounds(rect, factor),
                    theme: ThemeChecked::Dark,
                    text: TextSize::Usual,
                });
            }
        }
    }

    fn check_twice_text(
        &self,
        usual_texts: &HashSet<String>,
        twice_shapes: &[Shape],
        twice_window: &Node,
        findings: &mut Vec<Finding>,
    ) {
        let factor = self.face.extent.factor();
        let measure = &self.face.measure;
        let mut reported: HashSet<String> = HashSet::new();

        for shape in twice_shapes {
            let (text, rect) = match shape {
                Shape::Text {
                    x,
                    y,
                    text,
                    size,
                    tint,
                    is_bold,
                    ..
                } if tint.opacity > INVISIBLE_OPACITY => {
                    let width = measure.width_as(*size, *is_bold, text);
                    let height = measure.letters(*size).height;

                    (text.as_str(), Rect::new(*x, *y, width, height))
                }

                Shape::Sample(sample) if sample.tint.opacity > INVISIBLE_OPACITY => {
                    (sample.text.as_str(), sample.rect)
                }

                _ => continue,
            };

            if !text.contains('…') || text == "…" {
                continue;
            }

            if let Some(card) = self.face.dialog_card
                && !rects_overlap(card, rect)
            {
                continue;
            }

            if usual_texts.contains(text) {
                continue;
            }

            let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
            let has_hint = self.face.page.targets.iter().any(|target| {
                target.rect.holds(center.0, center.1)
                    && target
                        .told
                        .as_deref()
                        .is_some_and(|hint| !hint.is_empty() && hint != text)
            }) || self.face.page.hints.iter().any(|hint| {
                hint.place.holds(center.0, center.1) && !hint.words.is_empty() && hint.words != text
            });

            if has_hint {
                continue;
            }

            let logical = logical_bounds(rect, factor);
            let has_description = node_at_has_hint(twice_window, logical);

            if has_description {
                continue;
            }

            if reported.insert(text.to_owned()) {
                findings.push(Finding {
                    kind: FindingKind::CutOffAtTwiceText {
                        shown: text.to_owned(),
                    },
                    words: text.to_owned(),
                    place: logical,
                    theme: ThemeChecked::Dark,
                    text: TextSize::Twice,
                });
            }
        }
    }
}

fn note_tree(
    node: &Node,
    within: Within<'_>,
    seen: &mut BTreeMap<u64, SeenNode>,
    reached_containers: &mut HashSet<u64>,
) {
    let is_a_choice_of_the_focused = node
        .children
        .iter()
        .any(|child| child.role == Role::RadioButton && child.states.has(State::Focused));
    let is_focused = node.states.has(State::Focused);
    let is_container = matches!(
        node.role,
        Role::List | Role::Table | Role::Tree | Role::TabList
    );

    let container_has_focus = is_container
        && (is_focused
            || node
                .children
                .iter()
                .any(|child| child.states.has(State::Focused)));

    if container_has_focus {
        reached_containers.insert(node.id);
    }

    let container_reached = is_container && reached_containers.contains(&node.id);
    let is_interactive = node.acts.press || node.acts.set || node.acts.write;
    let is_enabled = node.states.has(State::Enabled);
    let is_worked = (node.acts.press || node.acts.open || node.acts.set || node.acts.write)
        && is_enabled
        && !within.is_the_title_bar;
    let is_roleless = is_interactive
        && matches!(
            node.role,
            Role::Group
                | Role::Panel
                | Role::Label
                | Role::Paragraph
                | Role::Window
                | Role::Dialog
                | Role::Landmark
        );

    let one = seen.entry(node.id).or_default();

    one.name.clone_from(&node.name);
    one.role = node.role;
    one.within = within.name.to_owned();
    one.bounds = node.bounds;
    one.is_nameless = node.name.is_empty() && takes_a_name(node);
    one.is_roleless = is_roleless;
    one.is_worked = is_worked;
    one.is_enabled = is_enabled;
    one.is_reached |= is_focused || within.is_a_focused_list;

    let inner = Within {
        name: if node.name.is_empty() {
            within.name
        } else {
            &node.name
        },
        is_a_focused_list: within.is_a_focused_list || container_has_focus || container_reached,
        is_the_title_bar: within.is_the_title_bar || node.role == Role::ToolBar,
    };

    for child in &node.children {
        note_tree(child, inner, seen, reached_containers);

        if is_a_choice_of_the_focused
            && child.role == Role::RadioButton
            && let Some(choice) = seen.get_mut(&child.id)
        {
            choice.is_reached = true;
        }
    }
}

fn node_of(node: &Node, id: u64) -> Option<&Node> {
    if node.id == id {
        return Some(node);
    }

    node.children.iter().find_map(|child| node_of(child, id))
}

fn bounds_of_id(node: &Node, id: u64) -> Option<Bounds> {
    node_of(node, id).map(|found| found.bounds)
}

fn focus_is_visible(
    node: &Node,
    now_shapes: &[Shape],
    previous_shapes: &[Shape],
    wear: &Wear,
    factor: f32,
) -> bool {
    let rect = Rect::new(
        node.bounds.x as f32 * factor,
        node.bounds.y as f32 * factor,
        node.bounds.width as f32 * factor,
        node.bounds.height as f32 * factor,
    );

    if rect.width <= 0.0 || rect.height <= 0.0 {
        return true;
    }

    let expanded = rect.inset(-FOCUS_RING_MARGIN * factor);

    for shape in now_shapes {
        match shape {
            Shape::Moving(Moving::Ring {
                rect: ring_rect,
                tint,
                width,
                ..
            }) if tint.opacity > INVISIBLE_OPACITY
                && *width > 0.0
                && rects_overlap(expanded, *ring_rect) =>
            {
                return true;
            }

            Shape::Moving(Moving::Glow {
                rect: glow_rect,
                tint,
                is_on: true,
                ..
            }) if tint.opacity > INVISIBLE_OPACITY && rects_overlap(expanded, *glow_rect) => {
                return true;
            }

            Shape::Border {
                rect: border_rect,
                tint,
                width,
                ..
            } if tint.opacity > INVISIBLE_OPACITY
                && *width > 0.0
                && (tint.colour == wear.accent || tint.colour == wear.accent_ink)
                && rects_overlap(expanded, *border_rect) =>
            {
                return true;
            }

            _ => {}
        }
    }

    let local_now: Vec<&Shape> = now_shapes
        .iter()
        .filter(|shape| shape_rect(shape).is_some_and(|other| rects_overlap(expanded, other)))
        .collect();
    let local_prev: Vec<&Shape> = previous_shapes
        .iter()
        .filter(|shape| shape_rect(shape).is_some_and(|other| rects_overlap(expanded, other)))
        .collect();

    local_now != local_prev
}

fn shape_rect(shape: &Shape) -> Option<Rect> {
    match shape {
        Shape::Picture { rect, .. }
        | Shape::Fill { rect, .. }
        | Shape::Light { rect, .. }
        | Shape::Border { rect, .. }
        | Shape::Wedge { rect, .. }
        | Shape::Shadow { rect, .. }
        | Shape::Icon { rect, .. }
        | Shape::Named { rect, .. }
        | Shape::Specimen { rect, .. }
        | Shape::Line { rect, .. } => Some(*rect),
        Shape::Sample(sample) => Some(sample.rect),
        Shape::Text { x, y, .. } => Some(Rect::new(*x, *y, 1.0, 1.0)),
        Shape::Moving(moving) => match moving {
            Moving::Gliding { rect, .. }
            | Moving::Growing { rect, .. }
            | Moving::Joined { rect, .. }
            | Moving::OpenTab { rect, .. }
            | Moving::Ring { rect, .. }
            | Moving::Glow { rect, .. }
            | Moving::Unfolding { rect, .. }
            | Moving::Orbit { rect, .. }
            | Moving::Card { rect, .. }
            | Moving::Drain { rect, .. } => Some(*rect),
            Moving::Swelling {
                rests,
                swells,
                is_on,
                ..
            } => Some(if *is_on { *swells } else { *rests }),
            Moving::Hop { stops, .. } => stops.first().copied(),
            Moving::ClipTo(_)
            | Moving::CutWhileItGrows(_)
            | Moving::ShownOn(_)
            | Moving::Enter(_)
            | Moving::Entered => None,
        },
        Shape::ClipTo(_) | Shape::Island(_) | Shape::Mainland(_) => None,
    }
}

fn collect_targets(
    node: &Node,
    ancestors: &[u64],
    in_title_bar: bool,
    boxes: &mut Vec<TargetBox>,
    meta: &mut Vec<(u64, Role, String, Bounds, Vec<u64>)>,
) {
    let is_title_bar = in_title_bar || node.role == Role::ToolBar;
    let is_interactive = (node.acts.press || node.acts.set || node.acts.write)
        && node.states.has(State::Enabled)
        && node.role != Role::Separator
        && !is_title_bar;

    if is_interactive && node.bounds.width > 0 && node.bounds.height > 0 {
        boxes.push(TargetBox {
            id: node.id,
            rect: Rect::new(
                node.bounds.x as f32,
                node.bounds.y as f32,
                node.bounds.width as f32,
                node.bounds.height as f32,
            ),
            is_inline_link: node.role == Role::Link,
            is_container_of: None,
        });
        meta.push((
            node.id,
            node.role,
            node.name.clone(),
            node.bounds,
            ancestors.to_vec(),
        ));
    }

    let mut next_ancestors = ancestors.to_vec();

    next_ancestors.push(node.id);

    for child in &node.children {
        collect_targets(child, &next_ancestors, is_title_bar, boxes, meta);
    }
}

struct ContrastContext<'a> {
    wear: &'a Wear,
    measure: &'a Measure,
    factor: f32,
    dialog_card: Option<Rect>,
    theme: ThemeChecked,
    is_worked: bool,
}

fn check_contrast(
    shapes: &[Shape],
    window: &Node,
    context: ContrastContext<'_>,
    findings: &mut Vec<Finding>,
) -> usize {
    let ContrastContext {
        wear,
        measure,
        factor,
        dialog_card,
        theme,
        is_worked,
    } = context;
    let mut unknown = 0;
    let mut clip: Option<Rect> = None;
    let mut shown_on: Option<Rect> = None;
    let mut gliders: Vec<(vde_widgets::Glider, Rect)> = Vec::new();

    for (index, shape) in shapes.iter().enumerate() {
        match shape {
            Shape::ClipTo(next) => {
                clip = *next;
                continue;
            }

            Shape::Moving(Moving::Gliding { who, rect, .. }) => {
                gliders.push((*who, *rect));
                continue;
            }

            Shape::Moving(Moving::ShownOn(glider)) => {
                shown_on = glider.and_then(|wanted| {
                    gliders
                        .iter()
                        .rev()
                        .find(|(who, _)| *who == wanted)
                        .map(|(_, rect)| *rect)
                });
                continue;
            }

            Shape::Text {
                x,
                y,
                text,
                size,
                tint,
                is_bold,
                ..
            } => {
                if text.trim().is_empty()
                    || tint.opacity <= INVISIBLE_OPACITY
                    || tint.opacity <= OFF_OPACITY
                    || tint.colour == wear.off
                {
                    continue;
                }

                let width = measure.width_as(*size, *is_bold, text);
                let height = measure.letters(*size).height;

                let rect = Rect::new(*x, *y, width, height);

                let visible = if let Some(clip_rect) = clip {
                    if !rects_overlap(clip_rect, rect) {
                        continue;
                    }

                    let left = rect.x.max(clip_rect.x);
                    let top = rect.y.max(clip_rect.y);
                    let right = rect.right().min(clip_rect.right());
                    let bottom = rect.bottom().min(clip_rect.bottom());

                    Rect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
                } else {
                    rect
                };

                if let Some(glider_rect) = shown_on
                    && !rects_overlap(glider_rect, visible)
                {
                    continue;
                }

                if let Some(card) = dialog_card
                    && !rects_overlap(card, visible)
                {
                    continue;
                }

                let center = (
                    visible.x + visible.width / 2.0,
                    visible.y + visible.height / 2.0,
                );
                let logical = logical_bounds(visible, factor);

                if is_inside_disabled_node(window, logical, is_worked) {
                    continue;
                }

                match background_behind(&shapes[..index], center, wear.ground) {
                    Behind::Unknown => unknown += 1,

                    Behind::Solid(bg) => {
                        let fg = blend(tint.colour, bg, tint.opacity);
                        let promised = promised_contrast(tint.colour, bg, wear, theme);
                        let actual = contrast(fg, bg);

                        if actual + 0.05 < promised {
                            findings.push(Finding {
                                kind: FindingKind::LowContrast {
                                    foreground: fg,
                                    background: bg,
                                    ratio: actual,
                                    promised,
                                },
                                words: text.to_string(),
                                place: logical,
                                theme,
                                text: TextSize::Usual,
                            });
                        }
                    }
                }
            }

            Shape::Sample(sample) => {
                if sample.text.trim().is_empty()
                    || sample.tint.opacity <= INVISIBLE_OPACITY
                    || sample.tint.opacity <= OFF_OPACITY
                    || sample.tint.colour == wear.off
                {
                    continue;
                }

                if let Some(clip_rect) = clip
                    && !rects_overlap(clip_rect, sample.rect)
                {
                    continue;
                }

                if let Some(card) = dialog_card
                    && !rects_overlap(card, sample.rect)
                {
                    continue;
                }

                let center = (
                    sample.rect.x + sample.rect.width / 2.0,
                    sample.rect.y + sample.rect.height / 2.0,
                );
                let logical = logical_bounds(sample.rect, factor);

                if is_inside_disabled_node(window, logical, is_worked) {
                    continue;
                }

                match background_behind(&shapes[..index], center, wear.ground) {
                    Behind::Unknown => unknown += 1,

                    Behind::Solid(bg) => {
                        let fg = blend(sample.tint.colour, bg, sample.tint.opacity);
                        let promised = promised_contrast(sample.tint.colour, bg, wear, theme);
                        let actual = contrast(fg, bg);

                        if actual + 0.05 < promised {
                            findings.push(Finding {
                                kind: FindingKind::LowContrast {
                                    foreground: fg,
                                    background: bg,
                                    ratio: actual,
                                    promised,
                                },
                                words: sample.text.to_string(),
                                place: logical,
                                theme,
                                text: TextSize::Usual,
                            });
                        }
                    }
                }
            }

            _ => {}
        }
    }

    unknown
}

enum Behind {
    Solid(Rgb),
    Unknown,
}

fn background_behind(shapes: &[Shape], point: (f32, f32), ground: Rgb) -> Behind {
    let mut colour = ground;
    let mut unknown = false;
    let mut clip: Option<Rect> = None;

    for shape in shapes {
        match shape {
            Shape::ClipTo(next) => {
                clip = *next;
            }

            Shape::Picture { rect, opacity, .. } if *opacity > 0.1 => {
                let effective = clip.map_or(*rect, |clip_rect| intersect(*rect, clip_rect));

                if effective.holds(point.0, point.1) {
                    unknown = true;
                }
            }

            Shape::Fill { rect, tint, .. } => {
                apply_fill(*rect, *tint, clip, point, &mut colour, &mut unknown);
            }

            Shape::Wedge {
                rect,
                inner,
                outer,
                start,
                sweep,
                edge,
                tint,
                ..
            } if *edge <= 0.0 => {
                if wedge_holds(*rect, *inner, *outer, *start, *sweep, point) {
                    apply_fill(*rect, *tint, clip, point, &mut colour, &mut unknown);
                }
            }

            Shape::Moving(moving) => match moving {
                Moving::Gliding { rect, tint, .. }
                | Moving::Growing { rect, tint, .. }
                | Moving::Joined { rect, tint, .. }
                | Moving::Unfolding { rect, tint, .. }
                | Moving::Card { rect, tint, .. }
                | Moving::Drain { rect, tint, .. } => {
                    apply_fill(*rect, *tint, clip, point, &mut colour, &mut unknown);
                }

                Moving::OpenTab { rect, ground, .. } => {
                    apply_fill(*rect, *ground, clip, point, &mut colour, &mut unknown);
                }

                Moving::Swelling {
                    rests,
                    swells,
                    tint,
                    lit,
                    is_on,
                    ..
                } => {
                    let (rect, tint) = if *is_on {
                        (*swells, *lit)
                    } else {
                        (*rests, *tint)
                    };

                    apply_fill(rect, tint, clip, point, &mut colour, &mut unknown);
                }

                _ => {}
            },
            _ => {}
        }
    }

    if unknown {
        Behind::Unknown
    } else {
        Behind::Solid(colour)
    }
}

fn wedge_holds(
    rect: Rect,
    inner: f32,
    outer: f32,
    start: f32,
    sweep: f32,
    point: (f32, f32),
) -> bool {
    let cx = rect.x + rect.width / 2.0;
    let cy = rect.y + rect.height / 2.0;
    let dx = point.0 - cx;
    let dy = point.1 - cy;

    let r = (dx * dx + dy * dy).sqrt();

    if r < inner || r > outer {
        return false;
    }

    let tau = std::f32::consts::TAU;

    if sweep.abs() >= tau - 0.001 {
        return true;
    }

    let angle = dx.atan2(-dy);
    let delta = (angle - start).rem_euclid(tau);

    delta <= sweep.abs()
}

fn apply_fill(
    rect: Rect,
    tint: Tint,
    clip: Option<Rect>,
    point: (f32, f32),
    colour: &mut Rgb,
    unknown: &mut bool,
) {
    if tint.opacity <= 0.0 {
        return;
    }

    let effective = clip.map_or(rect, |clip_rect| intersect(rect, clip_rect));

    if !effective.holds(point.0, point.1) {
        return;
    }

    if tint.opacity >= 0.999 {
        *colour = tint.colour;
        *unknown = false;
    } else {
        *colour = blend(tint.colour, *colour, tint.opacity);
    }
}

fn promised_contrast(fg: Rgb, bg: Rgb, wear: &Wear, theme: ThemeChecked) -> f32 {
    if fg == wear.on_accent || bg == wear.accent {
        return USUAL_CONTRAST;
    }

    if theme.is_high_contrast() {
        HIGH_CONTRAST
    } else {
        USUAL_CONTRAST
    }
}

fn blend(src: Rgb, dst: Rgb, alpha: f32) -> Rgb {
    let alpha = alpha.clamp(0.0, 1.0);
    let mix = |s: u8, d: u8| (f32::from(s) * alpha + f32::from(d) * (1.0 - alpha)).round() as u8;

    Rgb::new(
        mix(src.red, dst.red),
        mix(src.green, dst.green),
        mix(src.blue, dst.blue),
    )
}

fn semantic_tone(colour: Rgb, wear: &Wear) -> Option<Tone> {
    if colour == wear.danger {
        Some(Tone::Danger)
    } else if colour == wear.warning {
        Some(Tone::Warning)
    } else if colour == wear.success {
        Some(Tone::Success)
    } else {
        None
    }
}

fn text_and_icon_rects(shapes: &[Shape], measure: &Measure) -> Vec<Rect> {
    let mut rects = Vec::new();

    for shape in shapes {
        match shape {
            Shape::Text {
                x,
                y,
                text,
                size,
                tint,
                is_bold,
                ..
            } if !text.trim().is_empty() && tint.opacity > INVISIBLE_OPACITY => {
                let width = measure.width_as(*size, *is_bold, text);
                let height = measure.letters(*size).height;

                rects.push(Rect::new(*x, *y, width, height));
            }

            Shape::Sample(sample)
                if !sample.text.trim().is_empty() && sample.tint.opacity > INVISIBLE_OPACITY =>
            {
                rects.push(sample.rect);
            }

            Shape::Icon { rect, tint, .. } if tint.opacity > INVISIBLE_OPACITY => {
                rects.push(*rect);
            }

            _ => {}
        }
    }

    rects
}

fn text_strings_in(shapes: &[Shape]) -> HashSet<String> {
    let mut strings = HashSet::new();

    for shape in shapes {
        match shape {
            Shape::Text { text, tint, .. } if tint.opacity > INVISIBLE_OPACITY => {
                strings.insert(text.to_string());
            }

            Shape::Sample(sample) if sample.tint.opacity > INVISIBLE_OPACITY => {
                strings.insert(sample.text.to_string());
            }

            _ => {}
        }
    }

    strings
}

fn doubled_measure(measure: &Measure) -> Measure {
    let twice = |letters: Letters| Letters {
        width: (letters.width * 2.0).round(),
        height: (letters.height * 2.0).round(),
        baseline: (letters.baseline * 2.0).round(),
        capital: letters.capital * 2.0,
    };

    Measure {
        scale: measure.scale,
        small: twice(measure.small),
        plain: twice(measure.plain),
        large: twice(measure.large),
        fixed: twice(measure.fixed),
        code: twice(measure.code),
        ruler: None,
    }
}

fn is_inside_disabled_node(node: &Node, bounds: Bounds, is_worked: bool) -> bool {
    let contains = node.bounds.width > 0
        && node.bounds.height > 0
        && bounds.x >= node.bounds.x - 2
        && bounds.y >= node.bounds.y - 2
        && bounds.x + bounds.width <= node.bounds.x + node.bounds.width + 2
        && bounds.y + bounds.height <= node.bounds.y + node.bounds.height + 2;

    if contains
        && ((!node.states.has(State::Enabled)
            && (node.acts.press || node.acts.set || node.acts.write || takes_a_name(node)))
            || (is_worked && node.role == Role::Button && !node.acts.press))
    {
        return true;
    }

    node.children
        .iter()
        .any(|child| is_inside_disabled_node(child, bounds, is_worked))
}

fn node_at_has_hint(node: &Node, bounds: Bounds) -> bool {
    let cx = bounds.x + bounds.width / 2;
    let cy = bounds.y + bounds.height / 2;

    let inside = node.bounds.width > 0
        && node.bounds.height > 0
        && cx >= node.bounds.x
        && cx <= node.bounds.x + node.bounds.width
        && cy >= node.bounds.y
        && cy <= node.bounds.y + node.bounds.height;

    if inside && !node.description.is_empty() && !node.description.contains('…') {
        return true;
    }

    node.children
        .iter()
        .any(|child| node_at_has_hint(child, bounds))
}

fn logical_bounds(rect: Rect, factor: f32) -> Bounds {
    Bounds {
        x: (rect.x / factor).round() as i32,
        y: (rect.y / factor).round() as i32,
        width: (rect.width / factor).round() as i32,
        height: (rect.height / factor).round() as i32,
    }
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);

    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

fn visible_texts_in<'a>(
    shapes: &'a [Shape],
    measure: &Measure,
    dialog_card: Option<Rect>,
) -> Vec<(Rect, &'a str)> {
    let mut texts = Vec::new();
    let mut clip: Option<Rect> = None;

    for shape in shapes {
        match shape {
            Shape::ClipTo(next) => clip = *next,

            Shape::Text {
                x,
                y,
                text,
                size,
                tint,
                is_bold,
                ..
            } => {
                if text.trim().is_empty() || tint.opacity <= INVISIBLE_OPACITY {
                    continue;
                }

                let rect = Rect::new(
                    *x,
                    *y,
                    measure.width_as(*size, *is_bold, text),
                    measure.letters(*size).height,
                );
                let visible = if let Some(clip_rect) = clip {
                    if !rects_overlap(clip_rect, rect) {
                        continue;
                    }

                    intersect(clip_rect, rect)
                } else {
                    rect
                };

                if let Some(card) = dialog_card
                    && !rects_overlap(card, visible)
                {
                    continue;
                }

                texts.push((visible, text.as_str()));
            }

            Shape::Sample(sample) => {
                if sample.text.trim().is_empty() || sample.tint.opacity <= INVISIBLE_OPACITY {
                    continue;
                }

                if let Some(clip_rect) = clip
                    && !rects_overlap(clip_rect, sample.rect)
                {
                    continue;
                }

                if let Some(card) = dialog_card
                    && !rects_overlap(card, sample.rect)
                {
                    continue;
                }

                texts.push((sample.rect, sample.text.as_str()));
            }

            _ => {}
        }
    }

    texts
}

fn repeats_what_is_seen(rect: Rect, words: &str, texts: &[(Rect, &str)]) -> bool {
    let trimmed = words.trim();

    if trimmed.is_empty() {
        return false;
    }

    let padded = Rect::new(
        rect.x - 2.0,
        rect.y - 2.0,
        rect.width + 4.0,
        rect.height + 4.0,
    );
    let mut seen: Vec<&str> = Vec::new();

    for &(box_rect, text) in texts {
        let center_x = box_rect.x + box_rect.width / 2.0;
        let center_y = box_rect.y + box_rect.height / 2.0;

        if padded.holds(center_x, center_y) {
            if text.contains('…') {
                return false;
            }

            seen.push(text.trim());
        }
    }

    if seen.is_empty() {
        return false;
    }

    if seen.contains(&trimmed) {
        return true;
    }

    let mut segments = Vec::new();

    for line in trimmed.split(['\t', '\n']) {
        for part in line.split(" — ") {
            for sub in part.split(" · ") {
                for bit in sub.split(": ") {
                    for piece in bit.split(", ") {
                        let piece = piece.trim();

                        if !piece.is_empty() {
                            segments.push(piece);
                        }
                    }
                }
            }
        }
    }

    !segments.is_empty()
        && segments.iter().all(|segment| {
            seen.iter()
                .any(|one| *one == *segment || one.strip_suffix(':') == Some(*segment))
        })
}
