use std::mem;

use evdev::KeyCode;
use kbvm::{
    Components, GroupIndex, GroupType, Keycode, ModifierMask,
    builder::{GroupBuilder, KeyBuilder, LevelBuilder},
    lookup::LookupTable,
    routine::Routine,
    state_machine::{Direction, Event, State, StateMachine},
    xkb::{Context, Keymap, diagnostic::Diagnostic, rmlvo::Group},
};
use vde_core::{Held, Key, Keypad, Media};

use crate::device::Lights;

pub const KEY_LENT_TO_A_LETTER: u16 = 183;
const KEY_OF_THE_NEXT_LAYOUT: Keycode = Keycode::from_evdev(0xfff0);

const ENGLISH: Group<'static> = Group {
    layout: "us",
    variant: "",
};

const ROWS_OF_A_LATIN_LAYOUT: [(u16, &str); 5] = [
    (2, "1234567890-="),
    (16, "qwertyuiop[]"),
    (30, "asdfghjkl;'`"),
    (43, "\\zxcvbnm,./"),
    (57, " "),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub pressed: u32,
    pub latched: u32,
    pub locked: u32,
    pub group: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Key { code: u32, is_pressed: bool },
    Modifiers,
}

pub struct Keys {
    machine: StateMachine,
    state: State,
    components: Components,
    held: Vec<u32>,
    keymap: String,
    lookup: LookupTable,
}

impl Keys {
    pub fn of(layout: Option<&str>, variant: &str, options: &[&str]) -> Self {
        let context = Context::default();
        let groups: Option<Vec<_>> =
            layout.map(|layout| Group::from_layouts_and_variants(layout, variant).collect());
        let options = (!options.is_empty()).then_some(options);

        let asked = made(&context, groups.as_deref(), options);
        let keymap = asked.unwrap_or_else(|| {
            context.keymap_from_names(Vec::new(), None, None, Some(&[ENGLISH]), None)
        });

        let machine = machine_of(&keymap);

        Self {
            state: machine.create_state(),
            machine,
            components: Components::default(),
            held: Vec::new(),
            keymap: keymap.format().to_string(),
            lookup: keymap.to_builder().build_lookup_table(),
        }
    }

    #[must_use]
    pub fn with_numbers(mut self) -> Self {
        const NUM_LOCK: u16 = 69;

        self.heard(NUM_LOCK, true);
        self.heard(NUM_LOCK, false);
        self
    }

    pub fn use_the_layout(&mut self, layout: u32) -> Vec<Change> {
        const MOST_LAYOUTS: u32 = 4;

        let mut changes = Vec::new();

        if !self.has_the_layout(layout) {
            return changes;
        }

        for _ in 0..MOST_LAYOUTS {
            if self.components.group.0 == layout {
                break;
            }

            changes.extend(self.struck(KEY_OF_THE_NEXT_LAYOUT, Direction::Down));
            changes.extend(self.struck(KEY_OF_THE_NEXT_LAYOUT, Direction::Up));
        }

        changes.dedup();
        changes
    }

    fn has_the_layout(&self, layout: u32) -> bool {
        let layout = GroupIndex(layout);

        (0..=u16::from(u8::MAX)).any(|code| {
            let code = Keycode::from_evdev(code.into());

            self.lookup.effective_group(layout, code) == Some(layout)
        })
    }

    pub const fn lights(&self) -> Lights {
        const CAPITALS: u32 = 1 << 1;
        const NUMBERS: u32 = 1 << 4;

        let locked = self.components.mods_locked.0;

        Lights {
            capitals: locked & CAPITALS != 0,
            numbers: locked & NUMBERS != 0,
        }
    }

    pub fn code_of(&self, key: Key) -> Option<u16> {
        const SHIFT: ModifierMask = ModifierMask(1);

        let Key::Letter(letter) = key else {
            return named(key).map(|key| key.0);
        };
        let typed_with = |held| {
            self.typing(letter, held)
                .find(|code| !is_on_the_number_pad(*code))
        };

        typed_with(ModifierMask::default())
            .or_else(|| typed_with(SHIFT))
            .or_else(|| {
                ROWS_OF_A_LATIN_LAYOUT.iter().find_map(|(first, row)| {
                    let at = row.chars().position(|known| known == letter)?;

                    Some(first + at as u16)
                })
            })
    }

    pub fn code_on_the_number_pad(&self, key: Key) -> Option<u16> {
        let Key::Letter(letter) = key else {
            return None;
        };

        self.typing(letter, ModifierMask::default())
            .find(|code| is_on_the_number_pad(*code))
    }

    pub fn key_of(&self, code: u16) -> Option<Key> {
        if let Some(key) = key_named(KeyCode(code)) {
            return Some(key);
        }

        self.lookup
            .lookup(
                GroupIndex::ZERO,
                ModifierMask::default(),
                Keycode::from_evdev(code.into()),
            )
            .into_iter()
            .find_map(|symbol| symbol.char())
            .filter(|letter| !letter.is_control())
            .map(|letter| Key::Letter(letter.to_ascii_lowercase()))
    }

    fn typing(&self, letter: char, held: ModifierMask) -> impl Iterator<Item = u16> {
        const LAST: u16 = 247;

        (1..=LAST).filter(move |code| {
            self.lookup
                .lookup(GroupIndex::ZERO, held, Keycode::from_evdev((*code).into()))
                .into_iter()
                .any(|symbol| symbol.char() == Some(letter))
        })
    }

    pub fn symbol_of(&self, code: u16, held: u32) -> (u32, u32) {
        self.lookup
            .lookup(
                self.components.group,
                ModifierMask(held),
                Keycode::from_evdev(code.into()),
            )
            .into_iter()
            .next()
            .map_or((0, 0), |symbol| {
                let keysym = symbol.keysym();

                (keysym.0, keysym.char().map_or(0, u32::from))
            })
    }

    pub fn holds_of(&self, code: u16) -> u32 {
        let mut alone = self.machine.create_state();
        let mut events = Vec::new();
        let mut components = Components::default();

        self.machine.handle_key(
            &mut alone,
            &mut events,
            Keycode::from_evdev(code.into()),
            Direction::Down,
        );

        for event in events {
            components.apply_event(event);
        }

        components.mods_pressed.0
    }

    pub const fn in_force(&self) -> u32 {
        self.components.mods_pressed.0
            | self.components.mods_latched.0
            | self.components.mods_locked.0
    }

    pub fn keymap(&self) -> &str {
        &self.keymap
    }

    pub fn held(&self) -> &[u32] {
        &self.held
    }

    pub const fn modifiers(&self) -> Modifiers {
        Modifiers {
            pressed: self.components.mods_pressed.0,
            latched: self.components.mods_latched.0,
            locked: self.components.mods_locked.0,
            group: self.components.group.0,
        }
    }

    pub fn heard(&mut self, code: u16, is_pressed: bool) -> Vec<Change> {
        let direction = if is_pressed {
            Direction::Down
        } else {
            Direction::Up
        };

        self.struck(Keycode::from_evdev(code.into()), direction)
    }

    fn struck(&mut self, key: Keycode, direction: Direction) -> Vec<Change> {
        let before = self.modifiers();
        let mut events = Vec::new();
        let mut changes = Vec::new();

        self.machine
            .handle_key(&mut self.state, &mut events, key, direction);

        for event in events {
            match event {
                Event::KeyDown(key) => {
                    self.held.push(key.to_evdev());
                    changes.push(Change::Key {
                        code: key.to_evdev(),
                        is_pressed: true,
                    });
                }

                Event::KeyUp(key) => {
                    self.held.retain(|held| *held != key.to_evdev());
                    changes.push(Change::Key {
                        code: key.to_evdev(),
                        is_pressed: false,
                    });
                }

                other => {
                    self.components.apply_event(other);
                }
            }
        }

        if self.modifiers() != before {
            changes.push(Change::Modifiers);
        }

        changes
    }

    pub fn let_go(&mut self) -> Vec<Change> {
        mem::take(&mut self.held)
            .into_iter()
            .filter_map(|code| u16::try_from(code).ok())
            .flat_map(|code| self.heard(code, false))
            .collect()
    }
}

const fn is_on_the_number_pad(code: u16) -> bool {
    matches!(
        KeyCode(code),
        KeyCode::KEY_KPASTERISK
            | KeyCode::KEY_KPMINUS
            | KeyCode::KEY_KPPLUS
            | KeyCode::KEY_KPSLASH
            | KeyCode::KEY_KPEQUAL
            | KeyCode::KEY_KPCOMMA
            | KeyCode::KEY_KPDOT
    )
}

const fn named(key: Key) -> Option<KeyCode> {
    Some(match key {
        Key::Enter => KeyCode::KEY_ENTER,
        Key::Tab => KeyCode::KEY_TAB,
        Key::Backspace => KeyCode::KEY_BACKSPACE,
        Key::Escape => KeyCode::KEY_ESC,
        Key::Insert => KeyCode::KEY_INSERT,
        Key::Delete => KeyCode::KEY_DELETE,
        Key::Home => KeyCode::KEY_HOME,
        Key::End => KeyCode::KEY_END,
        Key::PageUp => KeyCode::KEY_PAGEUP,
        Key::PageDown => KeyCode::KEY_PAGEDOWN,
        Key::Up => KeyCode::KEY_UP,
        Key::Down => KeyCode::KEY_DOWN,
        Key::Left => KeyCode::KEY_LEFT,
        Key::Right => KeyCode::KEY_RIGHT,
        Key::Menu => KeyCode::KEY_COMPOSE,
        Key::PrintScreen => KeyCode::KEY_SYSRQ,
        Key::Pause => KeyCode::KEY_PAUSE,
        Key::Media(Media::RaiseVolume) => KeyCode::KEY_VOLUMEUP,
        Key::Media(Media::LowerVolume) => KeyCode::KEY_VOLUMEDOWN,
        Key::Media(Media::Mute) => KeyCode::KEY_MUTE,
        Key::Media(Media::Microphone) => KeyCode::KEY_MICMUTE,
        Key::Media(Media::Brighter) => KeyCode::KEY_BRIGHTNESSUP,
        Key::Media(Media::Darker) => KeyCode::KEY_BRIGHTNESSDOWN,
        Key::Media(Media::PlayPause) => KeyCode::KEY_PLAYPAUSE,
        Key::Media(Media::Stop) => KeyCode::KEY_STOPCD,
        Key::Media(Media::Next) => KeyCode::KEY_NEXTSONG,
        Key::Media(Media::Previous) => KeyCode::KEY_PREVIOUSSONG,
        Key::Media(Media::Record) => KeyCode::KEY_RECORD,
        Key::Function(number @ 1..=10) => KeyCode(KeyCode::KEY_F1.0 + number as u16 - 1),
        Key::Function(number @ 11..=12) => KeyCode(KeyCode::KEY_F11.0 + number as u16 - 11),
        Key::Function(number @ 13..=24) => KeyCode(KeyCode::KEY_F13.0 + number as u16 - 13),
        Key::CapsLock => KeyCode::KEY_CAPSLOCK,
        Key::ScrollLock => KeyCode::KEY_SCROLLLOCK,
        Key::NumLock => KeyCode::KEY_NUMLOCK,
        Key::Held(Held::LeftShift) => KeyCode::KEY_LEFTSHIFT,
        Key::Held(Held::RightShift) => KeyCode::KEY_RIGHTSHIFT,
        Key::Held(Held::LeftControl) => KeyCode::KEY_LEFTCTRL,
        Key::Held(Held::RightControl) => KeyCode::KEY_RIGHTCTRL,
        Key::Held(Held::LeftAlt) => KeyCode::KEY_LEFTALT,
        Key::Held(Held::RightAlt | Held::LevelThree) => KeyCode::KEY_RIGHTALT,
        Key::Held(Held::LeftSuper | Held::LeftMeta) => KeyCode::KEY_LEFTMETA,
        Key::Held(Held::RightSuper | Held::RightMeta) => KeyCode::KEY_RIGHTMETA,
        Key::Keypad(Keypad::Digit(0)) => KeyCode::KEY_KP0,
        Key::Keypad(Keypad::Digit(1)) => KeyCode::KEY_KP1,
        Key::Keypad(Keypad::Digit(2)) => KeyCode::KEY_KP2,
        Key::Keypad(Keypad::Digit(3)) => KeyCode::KEY_KP3,
        Key::Keypad(Keypad::Digit(4)) => KeyCode::KEY_KP4,
        Key::Keypad(Keypad::Digit(5)) => KeyCode::KEY_KP5,
        Key::Keypad(Keypad::Digit(6)) => KeyCode::KEY_KP6,
        Key::Keypad(Keypad::Digit(7)) => KeyCode::KEY_KP7,
        Key::Keypad(Keypad::Digit(8)) => KeyCode::KEY_KP8,
        Key::Keypad(Keypad::Digit(9)) => KeyCode::KEY_KP9,
        Key::Keypad(Keypad::Decimal) => KeyCode::KEY_KPDOT,
        Key::Keypad(Keypad::Divide) => KeyCode::KEY_KPSLASH,
        Key::Keypad(Keypad::Multiply) => KeyCode::KEY_KPASTERISK,
        Key::Keypad(Keypad::Subtract) => KeyCode::KEY_KPMINUS,
        Key::Keypad(Keypad::Add) => KeyCode::KEY_KPPLUS,
        Key::Keypad(Keypad::Enter) => KeyCode::KEY_KPENTER,
        Key::Keypad(Keypad::Equal) => KeyCode::KEY_KPEQUAL,
        Key::Keypad(Keypad::Separator) => KeyCode::KEY_KPCOMMA,
        _ => return None,
    })
}

const fn key_named(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::KEY_ENTER => Key::Enter,
        KeyCode::KEY_TAB => Key::Tab,
        KeyCode::KEY_BACKSPACE => Key::Backspace,
        KeyCode::KEY_ESC => Key::Escape,
        KeyCode::KEY_INSERT => Key::Insert,
        KeyCode::KEY_DELETE => Key::Delete,
        KeyCode::KEY_HOME => Key::Home,
        KeyCode::KEY_END => Key::End,
        KeyCode::KEY_PAGEUP => Key::PageUp,
        KeyCode::KEY_PAGEDOWN => Key::PageDown,
        KeyCode::KEY_UP => Key::Up,
        KeyCode::KEY_DOWN => Key::Down,
        KeyCode::KEY_LEFT => Key::Left,
        KeyCode::KEY_RIGHT => Key::Right,
        KeyCode::KEY_COMPOSE => Key::Menu,
        KeyCode::KEY_SYSRQ => Key::PrintScreen,
        KeyCode::KEY_PAUSE => Key::Pause,
        KeyCode::KEY_VOLUMEUP => Key::Media(Media::RaiseVolume),
        KeyCode::KEY_VOLUMEDOWN => Key::Media(Media::LowerVolume),
        KeyCode::KEY_MUTE => Key::Media(Media::Mute),
        KeyCode::KEY_MICMUTE => Key::Media(Media::Microphone),
        KeyCode::KEY_BRIGHTNESSUP => Key::Media(Media::Brighter),
        KeyCode::KEY_BRIGHTNESSDOWN => Key::Media(Media::Darker),
        KeyCode::KEY_PLAYPAUSE => Key::Media(Media::PlayPause),
        KeyCode::KEY_STOPCD => Key::Media(Media::Stop),
        KeyCode::KEY_NEXTSONG => Key::Media(Media::Next),
        KeyCode::KEY_PREVIOUSSONG => Key::Media(Media::Previous),
        KeyCode::KEY_RECORD => Key::Media(Media::Record),
        KeyCode::KEY_CAPSLOCK => Key::CapsLock,
        KeyCode::KEY_SCROLLLOCK => Key::ScrollLock,
        KeyCode::KEY_NUMLOCK => Key::NumLock,
        KeyCode::KEY_LEFTSHIFT => Key::Held(Held::LeftShift),
        KeyCode::KEY_RIGHTSHIFT => Key::Held(Held::RightShift),
        KeyCode::KEY_LEFTCTRL => Key::Held(Held::LeftControl),
        KeyCode::KEY_RIGHTCTRL => Key::Held(Held::RightControl),
        KeyCode::KEY_LEFTALT => Key::Held(Held::LeftAlt),
        KeyCode::KEY_RIGHTALT => Key::Held(Held::RightAlt),
        KeyCode::KEY_LEFTMETA => Key::Held(Held::LeftSuper),
        KeyCode::KEY_RIGHTMETA => Key::Held(Held::RightSuper),

        KeyCode(number) if number >= KeyCode::KEY_F1.0 && number <= KeyCode::KEY_F10.0 => {
            Key::Function((number - KeyCode::KEY_F1.0 + 1) as u8)
        }

        KeyCode(number) if number >= KeyCode::KEY_F11.0 && number <= KeyCode::KEY_F12.0 => {
            Key::Function((number - KeyCode::KEY_F11.0 + 11) as u8)
        }

        KeyCode(number) if number >= KeyCode::KEY_F13.0 && number <= KeyCode::KEY_F24.0 => {
            Key::Function((number - KeyCode::KEY_F13.0 + 13) as u8)
        }

        _ => return None,
    })
}

pub fn letter_of(keysym: u32) -> Option<char> {
    kbvm::Keysym(keysym)
        .char()
        .filter(|letter| !letter.is_control())
}

pub fn layout_of_one_letter(letter: char) -> String {
    const NUMBERED_PAST_EVDEV: u16 = 8;

    let key = KEY_LENT_TO_A_LETTER + NUMBERED_PAST_EVDEV;
    let letter = u32::from(letter);

    format!(
        "xkb_keymap {{\n\
         xkb_keycodes {{ minimum = 8; maximum = 255; <LENT> = {key}; }};\n\
         xkb_types {{ include \"complete\" }};\n\
         xkb_compatibility {{ include \"complete\" }};\n\
         xkb_symbols {{ key <LENT> {{ [ U{letter:04X} ] }}; }};\n\
         }};\n"
    )
}

fn machine_of(keymap: &Keymap) -> StateMachine {
    let mut goes_on = Routine::builder();

    let [layout, one] = goes_on.allocate_vars();

    goes_on
        .group_locked_load(layout)
        .load_lit(one, 1)
        .add(layout, layout, one)
        .group_locked_store(layout);

    let mut level = LevelBuilder::new(0);

    level.routine(&goes_on.build());

    let mut group = GroupBuilder::new(0, &GroupType::builder(ModifierMask::default()).build());

    group.add_level(level);

    let mut key = KeyBuilder::new(KEY_OF_THE_NEXT_LAYOUT);

    key.add_group(group);

    let mut builder = keymap.to_builder();

    builder.add_key(key);
    builder.build_state_machine()
}

fn made(
    context: &Context,
    groups: Option<&[Group<'_>]>,
    options: Option<&[&str]>,
) -> Option<Keymap> {
    let mut faults: Vec<Diagnostic> = Vec::new();

    let keymap = context.keymap_from_names(&mut faults, None, None, groups, options);
    let lookup = keymap.to_builder().build_lookup_table();
    let types_something = (0..=u16::from(u8::MAX)).any(|code| {
        lookup
            .lookup(
                kbvm::GroupIndex::ZERO,
                kbvm::ModifierMask::default(),
                Keycode::from_evdev(code.into()),
            )
            .into_iter()
            .any(|symbol| symbol.char().is_some_and(char::is_alphabetic))
    });

    types_something.then_some(keymap)
}

#[cfg(test)]
mod tests {
    use kbvm::{
        GroupIndex, Keycode, ModifierMask,
        xkb::{Context, diagnostic::Diagnostic},
    };

    use super::{
        Change, KEY_LENT_TO_A_LETTER, Keys, Lights, Modifiers, layout_of_one_letter, letter_of,
    };

    const A: u16 = 30;
    const SHIFT: u16 = 42;
    const CAPS: u16 = 58;
    const ALT_GR: u16 = 100;

    fn keys(layout: &str) -> Keys {
        Keys::of(Some(layout), "", &[])
    }

    #[test]
    fn a_symbol_is_a_letter_however_it_is_numbered_and_no_key_of_control_is_one() {
        assert_eq!(letter_of(0x61), Some('a'));
        assert_eq!(letter_of(0xfc), Some('\u{fc}'));
        assert_eq!(letter_of(0x6c1), Some('\u{430}'));
        assert_eq!(letter_of(0x0100_20ac), Some('\u{20ac}'));
        assert_eq!(letter_of(0xff0d), None);
        assert_eq!(letter_of(0xffe1), None);
        assert_eq!(letter_of(0), None);
    }

    #[test]
    fn a_layout_of_one_letter_is_understood_and_types_it_with_the_lent_key() {
        for letter in ['\u{fc}', '\u{430}', '\u{1f600}'] {
            let mut faults: Vec<Diagnostic> = Vec::new();

            let keymap = Context::default()
                .keymap_from_bytes(&mut faults, None, layout_of_one_letter(letter))
                .unwrap();
            let typed: Vec<Option<char>> = keymap
                .to_builder()
                .build_lookup_table()
                .lookup(
                    GroupIndex::ZERO,
                    ModifierMask::default(),
                    Keycode::from_evdev(KEY_LENT_TO_A_LETTER.into()),
                )
                .into_iter()
                .map(|symbol| symbol.char())
                .collect();

            assert_eq!(typed, [Some(letter)]);
        }
    }

    #[test]
    fn of_three_layouts_the_one_in_use_stays_where_a_missing_one_is_asked_for() {
        let mut keys = keys("us,it,de");

        keys.use_the_layout(2);

        for missing in [3, 4, u32::MAX] {
            assert!(keys.use_the_layout(missing).is_empty());
            assert_eq!(keys.modifiers().group, 2);
        }
    }

    #[test]
    fn another_layout_is_used_without_a_key_and_one_that_is_not_there_changes_nothing() {
        let mut keys = keys("us,it");

        assert_eq!(keys.use_the_layout(1), [Change::Modifiers]);
        assert_eq!(keys.modifiers().group, 1);
        assert!(keys.held().is_empty());
        assert!(keys.use_the_layout(1).is_empty());

        keys.use_the_layout(0);

        assert_eq!(keys.modifiers().group, 0);

        keys.use_the_layout(3);

        assert_eq!(keys.modifiers().group, 0);
    }

    #[test]
    fn what_is_locked_is_lit() {
        let mut keys = keys("us").with_numbers();

        assert_eq!(
            keys.lights(),
            Lights {
                capitals: false,
                numbers: true
            }
        );

        keys.heard(CAPS, true);
        keys.heard(CAPS, false);

        assert!(keys.lights().capitals);
        assert!(keys.held().is_empty());
    }

    #[test]
    fn a_key_changes_what_the_others_type_as_its_layout_says() {
        let mut keys = keys("us");

        assert_eq!(
            keys.heard(A, true),
            [Change::Key {
                code: 30,
                is_pressed: true
            }]
        );
        assert_eq!(keys.heard(SHIFT, true).last(), Some(&Change::Modifiers));
        assert_eq!(
            keys.modifiers(),
            Modifiers {
                pressed: 1,
                ..Modifiers::default()
            }
        );

        keys.heard(SHIFT, false);
        keys.heard(CAPS, true);
        keys.heard(CAPS, false);

        assert_eq!(
            keys.modifiers(),
            Modifiers {
                locked: 2,
                ..Modifiers::default()
            }
        );
    }

    #[test]
    fn the_right_alt_key_is_another_modifier_where_the_layout_has_a_third_level() {
        let pressed = |layout| {
            let mut keys = keys(layout);

            keys.heard(ALT_GR, true);
            keys.modifiers().pressed
        };

        assert_eq!(pressed("us"), 1 << 3);
        assert_eq!(pressed("it"), 1 << 7);
    }

    #[test]
    fn a_layout_nobody_knows_types_as_an_english_one() {
        assert_eq!(keys("nowhere").keymap(), keys("us").keymap());
        assert_ne!(keys("it").keymap(), keys("us").keymap());
    }

    #[test]
    fn a_key_is_named_as_the_modifiers_held_with_it_have_it() {
        const KEYPAD_SEVEN: u16 = 71;

        let mut keys = keys("us");

        assert_eq!(keys.symbol_of(A, 0), (0x61, u32::from('a')));
        assert_eq!(keys.symbol_of(A, 1), (0x41, u32::from('A')));
        assert_eq!(keys.symbol_of(CAPS, 0), (0xffe5, 0));
        assert_eq!(keys.symbol_of(KEYPAD_SEVEN, 0).0, 0xff95);
        assert_eq!(keys.holds_of(SHIFT), 1);
        assert_eq!(keys.holds_of(A), 0);
        assert_eq!(keys.in_force(), 0);

        keys.heard(SHIFT, true);

        assert_eq!(keys.in_force(), 1);
    }

    #[test]
    fn keys_let_go_of_leave_nothing_held() {
        let mut keys = keys("us");

        keys.heard(A, true);
        keys.heard(SHIFT, true);

        assert_eq!(keys.held(), [30, 42]);

        let changes = keys.let_go();

        assert!(changes.contains(&Change::Key {
            code: 30,
            is_pressed: false
        }));
        assert_eq!(keys.held(), []);
        assert_eq!(keys.modifiers(), Modifiers::default());
    }
}
