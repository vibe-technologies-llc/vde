use vde_core::{Chord, Key, Modifiers};

pub const OPEN: Chord = Chord::new(Modifiers::NONE, Key::Enter);
pub const DELETE: Chord = Chord::new(Modifiers::SHIFT, Key::Delete);
pub const COPY: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('c'));
pub const CUT: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('x'));
pub const PASTE: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('v'));
pub const RENAME: Chord = Chord::new(Modifiers::NONE, Key::Function(2));
pub const THROW_AWAY: Chord = Chord::new(Modifiers::NONE, Key::Delete);
pub const PROPERTIES: Chord = Chord::new(Modifiers::ALT, Key::Enter);
pub const NEW_TAB: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('t'));
pub const HIDDEN: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('h'));
pub const ICONS: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('1'));
pub const LIST: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('2'));
pub const ABOVE: Chord = Chord::new(Modifiers::ALT, Key::Up);
