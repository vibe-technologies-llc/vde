use std::os::fd::{AsFd, BorrowedFd};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use vde_config::{Settings, Watch, gtk};
use x11rb::{
    CURRENT_TIME,
    connection::Connection as _,
    protocol::xproto::{
        Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
        EventMask, PropMode, Window,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use crate::{atoms::Atoms, error::Result, pointers::Pointers};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Number(i32),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Looks {
    settings: Vec<(&'static str, Value)>,
    resources: Vec<(&'static str, String)>,
}

#[derive(Debug)]
pub struct Dress {
    watch: Option<Watch>,
    settings: Settings,
    worn: Option<Looks>,
    pointers: Pointers,
    serial: u32,
}

impl Looks {
    fn of(settings: &Settings, density: u32) -> Self {
        const PARTS_OF_ONE: u32 = 120;
        const MOST_PARTS: u32 = 8 * PARTS_OF_ONE;
        const DOTS_OF_AN_INCH: f64 = 96.0;
        const PARTS_OF_A_DOT: f64 = 1024.0;
        const HINTING: &str = "hintslight";
        const NO_ORDER_OF_COLOURS: &str = "none";

        let factor = f64::from(density.clamp(PARTS_OF_ONE, MOST_PARTS)) / f64::from(PARTS_OF_ONE);
        let whole = factor.floor();
        let dots = DOTS_OF_AN_INCH * settings.text.share() * factor;
        let number = |number: f64| Value::Number(number.round() as i32);
        let text = |text: &str| Value::Text(told(text));

        let pointer = told(&settings.pointer.worn());
        let pointer_size = (f64::from(gtk::pointer_size(settings)) * factor).round();

        let mut said = vec![
            ("Net/ThemeName", text(&gtk::theme(settings))),
            ("Gtk/FontName", text(&gtk::interface_font(settings))),
            ("Gtk/CursorThemeName", Value::Text(pointer.clone())),
            ("Gtk/CursorThemeSize", number(pointer_size)),
            (
                "Gtk/EnableAnimations",
                Value::Number(settings.motion.is_on.into()),
            ),
            ("Gdk/WindowScalingFactor", number(whole)),
            ("Gdk/UnscaledDPI", number(dots / whole * PARTS_OF_A_DOT)),
            ("Xft/DPI", number(dots * PARTS_OF_A_DOT)),
            ("Xft/Antialias", Value::Number(1)),
            ("Xft/Hinting", Value::Number(1)),
            ("Xft/HintStyle", text(HINTING)),
            ("Xft/RGBA", text(NO_ORDER_OF_COLOURS)),
        ];

        if let Some(icons) = &settings.icons.theme {
            said.push(("Net/IconThemeName", text(icons)));
        }

        Self {
            settings: said,
            resources: vec![
                ("Xft.dpi", format!("{}", dots.round())),
                ("Xft.antialias", "1".to_owned()),
                ("Xft.hinting", "1".to_owned()),
                ("Xft.hintstyle", HINTING.to_owned()),
                ("Xft.rgba", NO_ORDER_OF_COLOURS.to_owned()),
                ("Xcursor.theme", pointer),
                ("Xcursor.size", format!("{pointer_size}")),
            ],
        }
    }

    fn pointers(&self) -> Pointers {
        let said = |wanted: &str| {
            self.resources
                .iter()
                .find(|(name, _)| *name == wanted)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };

        Pointers::worn(
            self.resources_over(&[]),
            said("Xcursor.theme"),
            said("Xcursor.size").parse().unwrap_or_default(),
        )
    }

    fn xsettings(&self, serial: u32) -> Vec<u8> {
        const LEAST_FIRST: u8 = 0;
        const IS_A_NUMBER: u8 = 0;
        const IS_A_TEXT: u8 = 1;

        let padded = |bytes: &mut Vec<u8>| bytes.resize(bytes.len().next_multiple_of(4), 0);
        let mut bytes = vec![LEAST_FIRST, 0, 0, 0];

        bytes.extend(serial.to_le_bytes());
        bytes.extend((self.settings.len() as u32).to_le_bytes());

        for (name, value) in &self.settings {
            let kind = match value {
                Value::Number(_) => IS_A_NUMBER,
                Value::Text(_) => IS_A_TEXT,
            };

            bytes.extend([kind, 0]);
            bytes.extend((name.len() as u16).to_le_bytes());
            bytes.extend(name.as_bytes());
            padded(&mut bytes);
            bytes.extend(serial.to_le_bytes());

            match value {
                Value::Number(number) => bytes.extend(number.to_le_bytes()),

                Value::Text(text) => {
                    bytes.extend((text.len() as u32).to_le_bytes());
                    bytes.extend(text.as_bytes());
                    padded(&mut bytes);
                }
            }
        }

        bytes
    }

    fn resources_over(&self, theirs: &[u8]) -> Vec<u8> {
        let mut merged = Vec::with_capacity(theirs.len());
        let mut goes_on = None;

        for line in theirs
            .split_inclusive(|byte| *byte == b'\n')
            .filter(|line| !line.trim_ascii().is_empty())
        {
            let is_ours = goes_on.unwrap_or_else(|| {
                let name = line.split(|byte| *byte == b':').next().unwrap_or_default();

                self.resources
                    .iter()
                    .any(|(ours, _)| ours.as_bytes() == name.trim_ascii())
            });

            goes_on = line.trim_ascii_end().ends_with(b"\\").then_some(is_ours);

            if !is_ours {
                merged.extend_from_slice(line);

                if !line.ends_with(b"\n") {
                    merged.push(b'\n');
                }
            }
        }

        for (name, value) in &self.resources {
            merged.extend(format!("{name}:\t{value}\n").into_bytes());
        }

        merged
    }
}

impl Dress {
    pub fn new() -> Self {
        let watch = Watch::new()
            .inspect_err(|error| {
                tracing::warn!(
                    error = error as &dyn std::error::Error,
                    "X11 programs are told of changed settings only once the X server starts anew"
                );
            })
            .ok();

        Self {
            watch,
            settings: loaded().unwrap_or_default(),
            worn: None,
            pointers: Pointers::default(),
            serial: 0,
        }
    }

    pub fn waits_for(&self) -> Option<(BorrowedFd<'_>, PollFlags)> {
        self.watch
            .as_ref()
            .map(|watch| (watch.as_fd(), PollFlags::IN))
    }

    pub fn heeds_the_settings(&mut self) -> bool {
        let Some(watch) = &self.watch else {
            return false;
        };
        let mut polled = [PollFd::new(watch, PollFlags::IN)];

        if !matches!(poll(&mut polled, Some(&Timespec::default())), Ok(1..)) {
            return false;
        }

        match watch.look() {
            Ok(true) => {}
            Ok(false) => return false,

            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "the settings are no longer watched"
                );
                self.watch = None;
                return false;
            }
        }

        let Some(settings) = loaded().filter(|settings| *settings != self.settings) else {
            return false;
        };

        self.settings = settings;
        true
    }

    pub fn takes_over(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        root: Window,
        sign: Window,
        density: u32,
    ) -> Result<()> {
        self.puts_on(x11, atoms, root, sign, density)?;
        Pointers::are_heard_of(x11, root)?;
        x11.set_selection_owner(sign, atoms._XSETTINGS_S0, CURRENT_TIME)?;

        let message = ClientMessageEvent::new(
            32,
            root,
            atoms.MANAGER,
            [CURRENT_TIME, atoms._XSETTINGS_S0, sign, 0, 0],
        );

        x11.send_event(false, root, EventMask::STRUCTURE_NOTIFY, message)?;
        x11.flush()?;
        Ok(())
    }

    pub fn puts_on(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        root: Window,
        sign: Window,
        density: u32,
    ) -> Result<()> {
        const MOST_OF_THEIRS: u32 = 1 << 14;

        let looks = Looks::of(&self.settings, density);

        if self.worn.as_ref() == Some(&looks) {
            return Ok(());
        }

        let theirs = x11
            .get_property(
                false,
                root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                MOST_OF_THEIRS,
            )?
            .reply()?;
        let (mode, theirs) = if theirs.bytes_after > 0 {
            (PropMode::APPEND, Vec::new())
        } else if theirs.format == 8 {
            (PropMode::REPLACE, theirs.value)
        } else {
            (PropMode::REPLACE, Vec::new())
        };

        x11.change_property8(
            mode,
            root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            &looks.resources_over(&theirs),
        )?;

        self.serial = self.serial.wrapping_add(1);

        x11.change_property8(
            PropMode::REPLACE,
            sign,
            atoms._XSETTINGS_SETTINGS,
            atoms._XSETTINGS_SETTINGS,
            &looks.xsettings(self.serial),
        )?;
        self.pointers = looks.pointers();
        shows_an_arrow(x11, root, &self.pointers)?;
        self.worn = Some(looks);
        Ok(())
    }

    pub fn a_pointer_is_shown(&mut self, x11: &RustConnection, name: Atom) -> Result<()> {
        self.pointers.is_shown(x11, name)
    }
}

fn shows_an_arrow(x11: &RustConnection, root: Window, pointers: &Pointers) -> Result<()> {
    const ARROW: &str = "left_ptr";

    let arrow = pointers.load(x11, ARROW)?;

    x11.change_window_attributes(root, &ChangeWindowAttributesAux::new().cursor(arrow))?;
    x11.free_cursor(arrow)?;
    Ok(())
}

fn loaded() -> Option<Settings> {
    Settings::load()
        .inspect_err(|error| {
            tracing::warn!(
                error = error as &dyn std::error::Error,
                "X11 programs are not told of the settings that cannot be read"
            );
        })
        .ok()
}

fn told(text: &str) -> String {
    const MOST_LETTERS: usize = 200;

    text.chars()
        .filter(|letter| !letter.is_control() && *letter != '\\')
        .take(MOST_LETTERS)
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_config::{Settings, gtk};

    use super::{Looks, Value};

    fn chosen() -> Settings {
        let mut settings = Settings::default();

        settings.pointer.theme = Some("Fine".to_owned());
        settings.pointer.size = Some(32);
        settings.text.font = Some("Plain Sans".to_owned());
        settings
    }

    fn said<'a>(looks: &'a Looks, name: &str) -> Option<&'a Value> {
        looks
            .settings
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| value)
    }

    #[test]
    fn programs_are_told_to_draw_as_large_as_the_x_server_is_dense() {
        let looks = Looks::of(&chosen(), 240);

        assert_eq!(said(&looks, "Xft/DPI"), Some(&Value::Number(192 * 1024)));
        assert_eq!(
            said(&looks, "Gdk/UnscaledDPI"),
            Some(&Value::Number(96 * 1024))
        );
        assert_eq!(
            said(&looks, "Gdk/WindowScalingFactor"),
            Some(&Value::Number(2))
        );
        assert_eq!(
            said(&looks, "Gtk/CursorThemeSize"),
            Some(&Value::Number(64))
        );
        assert_eq!(
            said(&looks, "Gtk/CursorThemeName"),
            Some(&Value::Text("Fine".to_owned()))
        );
        assert_eq!(
            said(&looks, "Gtk/FontName"),
            Some(&Value::Text("Plain Sans 11".to_owned()))
        );
        assert_eq!(
            said(&looks, "Net/ThemeName"),
            Some(&Value::Text(gtk::theme(&chosen())))
        );
        assert!(looks.resources.contains(&("Xft.dpi", "192".to_owned())));
        assert!(looks.resources.contains(&("Xcursor.size", "64".to_owned())));
    }

    #[test]
    fn a_scale_that_is_not_whole_makes_only_the_letters_larger() {
        let looks = Looks::of(&chosen(), 180);

        assert_eq!(
            said(&looks, "Gdk/WindowScalingFactor"),
            Some(&Value::Number(1))
        );
        assert_eq!(
            said(&looks, "Gdk/UnscaledDPI"),
            Some(&Value::Number(144 * 1024))
        );
        assert_eq!(said(&looks, "Xft/DPI"), Some(&Value::Number(144 * 1024)));
        assert_eq!(
            said(&looks, "Gtk/CursorThemeSize"),
            Some(&Value::Number(48))
        );
        assert_eq!(Looks::of(&chosen(), 0), Looks::of(&chosen(), 120));
    }

    #[test]
    fn settings_are_written_as_xsettings_asks_for_them() {
        let looks = Looks {
            settings: vec![
                ("Xft/DPI", Value::Number(7)),
                ("Net/ThemeName", Value::Text("Ab".to_owned())),
            ],
            resources: Vec::new(),
        };
        let mut expected = vec![0, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0];

        expected.extend([0, 0, 7, 0]);
        expected.extend(*b"Xft/DPI\0");
        expected.extend([3, 0, 0, 0, 7, 0, 0, 0]);
        expected.extend([1, 0, 13, 0]);
        expected.extend(*b"Net/ThemeName\0\0\0");
        expected.extend([3, 0, 0, 0, 2, 0, 0, 0]);
        expected.extend(*b"Ab\0\0");

        assert_eq!(looks.xsettings(3), expected);
    }

    #[test]
    fn what_the_person_added_to_the_resources_stays_and_ours_are_not_doubled() {
        let looks = Looks {
            settings: Vec::new(),
            resources: vec![("Xft.dpi", "192".to_owned())],
        };
        let theirs = b"Xft.dpi:\t96\nXTerm*font: fixed\nXft.dpi : 1 \\\n2\nlast: one";

        assert_eq!(
            looks.resources_over(theirs),
            b"XTerm*font: fixed\nlast: one\nXft.dpi:\t192\n"
        );
        assert_eq!(looks.resources_over(b""), b"Xft.dpi:\t192\n");
    }

    #[test]
    fn a_name_of_the_settings_cannot_add_a_resource_of_its_own() {
        let mut settings = chosen();

        settings.pointer.theme = Some("Fine\nXterm*loginShell: true".to_owned());

        let looks = Looks::of(&settings, 120);
        let written = looks.resources_over(b"");

        assert_eq!(
            written.iter().filter(|byte| **byte == b'\n').count(),
            looks.resources.len()
        );
    }
}
