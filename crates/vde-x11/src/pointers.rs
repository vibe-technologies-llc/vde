use std::{collections::HashMap, fs::File, io::BufReader};

use x11rb::{
    NONE,
    cursor::Handle as Cursors,
    errors::ReplyError,
    protocol::{
        xfixes::{ConnectionExt as _, CursorNotifyMask},
        xproto::{Atom, ConnectionExt as _, Window},
    },
    resource_manager::Database,
    rust_connection::RustConnection,
};
use xcursor::{
    CursorTheme,
    parser::{Image, parse_xcursor_stream},
};

use crate::error::{Error, Result};

const THE_ONLY_SCREEN: usize = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Named {
    name: String,
    side: u32,
    has_been_enlarged: bool,
}

#[derive(Debug, Default)]
pub struct Pointers {
    resources: Vec<u8>,
    theme: String,
    size: u32,
    known: HashMap<Atom, Option<Named>>,
}

impl Named {
    fn is_to_be_enlarged(&mut self, shown: u32) -> bool {
        if self.has_been_enlarged {
            self.has_been_enlarged = false;
            self.side = self.side.min(shown);
        }

        shown < self.side
    }
}

impl Pointers {
    pub fn are_heard_of(x11: &RustConnection, root: Window) -> Result<()> {
        x11.xfixes_select_cursor_input(root, CursorNotifyMask::DISPLAY_CURSOR)?;
        Ok(())
    }

    pub fn worn(resources: Vec<u8>, theme: String, size: u32) -> Self {
        Self {
            resources,
            theme,
            size,
            known: HashMap::new(),
        }
    }

    pub fn load(&self, x11: &RustConnection, name: &str) -> Result<u32> {
        let resources = Database::new_from_data(&self.resources);

        Ok(Cursors::new(x11, THE_ONLY_SCREEN, &resources)?
            .reply()?
            .load_cursor(x11, name)?)
    }

    fn named(&self, x11: &RustConnection, atom: Atom) -> Result<Option<Named>> {
        let name = match x11.get_atom_name(atom)?.reply() {
            Ok(reply) => reply.name,
            Err(ReplyError::X11Error(_)) => return Ok(None),
            Err(ReplyError::ConnectionError(error)) => return Err(error.into()),
        };
        let name = String::from_utf8(name)
            .ok()
            .filter(|name| !name.contains('/'));

        Ok(name.and_then(|name| {
            let side = self.side_of(&name)?;

            Some(Named {
                name,
                side,
                has_been_enlarged: false,
            })
        }))
    }

    fn side_of(&self, name: &str) -> Option<u32> {
        let path = CursorTheme::load(&self.theme).load_icon(name)?;
        let images = parse_xcursor_stream(&mut BufReader::new(File::open(path).ok()?)).ok()?;

        side_nearest_to(self.size, &images)
    }

    pub fn is_shown(&mut self, x11: &RustConnection, atom: Atom) -> Result<()> {
        if atom == NONE {
            return Ok(());
        }

        if !self.known.contains_key(&atom) {
            let named = self.named(x11, atom)?;

            self.known.insert(atom, named);
        }

        let Some(Some(named)) = self.known.get_mut(&atom) else {
            return Ok(());
        };
        let shown = match x11.xfixes_get_cursor_image()?.reply() {
            Ok(shown) => shown,
            Err(ReplyError::X11Error(_)) => return Ok(()),
            Err(ReplyError::ConnectionError(error)) => return Err(error.into()),
        };
        let side = u32::from(shown.width.max(shown.height));

        if !named.is_to_be_enlarged(side) {
            return Ok(());
        }

        named.has_been_enlarged = true;

        let name = named.name.clone();

        match self.load(x11, &name) {
            Ok(NONE) | Err(Error::NoNames { .. } | Error::NotManaged { .. }) => {
                self.known.insert(atom, None);
            }

            Ok(larger) => {
                x11.xfixes_change_cursor_by_name(larger, name.as_bytes())?;
                x11.free_cursor(larger)?;
            }

            Err(error) => return Err(error),
        }

        Ok(())
    }
}

fn side_nearest_to(size: u32, images: &[Image]) -> Option<u32> {
    images
        .iter()
        .min_by_key(|image| image.size.abs_diff(size))
        .map(|image| image.width.max(image.height))
}

#[cfg(test)]
mod tests {
    use std::{
        process::{self, Child, Command, Stdio},
        thread,
        time::Duration,
    };

    use x11rb::{
        COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT,
        connection::Connection as _,
        protocol::{
            Event,
            xfixes::ConnectionExt as _,
            xproto::{ConnectionExt as _, CreateWindowAux, WindowClass},
        },
    };
    use xcursor::parser::Image;

    use super::{Named, Pointers, side_nearest_to};

    const FAR_FROM_REAL_ONES: u32 = 20_000;

    struct Server(Child);

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn drawn(size: u32, side: u32) -> Image {
        Image {
            size,
            width: side,
            height: side - 2,
            xhot: 0,
            yhot: 0,
            delay: 0,
            pixels_rgba: Vec::new(),
            pixels_argb: Vec::new(),
        }
    }

    #[test]
    fn a_pointer_is_as_large_as_the_theme_draws_it_nearest_to_the_wanted_size() {
        let images = [drawn(24, 32), drawn(48, 64), drawn(48, 64), drawn(96, 128)];

        assert_eq!(side_nearest_to(50, &images), Some(64));
        assert_eq!(side_nearest_to(8, &images), Some(32));
        assert_eq!(side_nearest_to(400, &images), Some(128));
        assert_eq!(side_nearest_to(24, &[]), None);
    }

    #[test]
    fn a_pointer_is_enlarged_where_it_is_too_small_and_never_for_ever() {
        let mut named = Named {
            name: "left_ptr".to_owned(),
            side: 64,
            has_been_enlarged: false,
        };

        assert!(!named.is_to_be_enlarged(64));
        assert!(!named.is_to_be_enlarged(128));
        assert!(named.is_to_be_enlarged(32));

        named.has_been_enlarged = true;

        assert!(!named.is_to_be_enlarged(48));
        assert!(named.is_to_be_enlarged(32));
    }

    #[test]
    #[ignore = "needs Xvfb and the pointers of Adwaita"]
    fn a_small_pointer_of_a_program_is_exchanged_for_a_large_one() {
        let resources = |size: u32| format!("Xcursor.theme: Adwaita\nXcursor.size: {size}\n");
        let worn =
            |size: u32| Pointers::worn(resources(size).into_bytes(), "Adwaita".to_owned(), size);

        let display = format!(":{}", FAR_FROM_REAL_ONES + process::id() % 10_000);
        let _server = Command::new("Xvfb")
            .args([&display, "-nolisten", "tcp"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Server)
            .unwrap();

        let x11 = (0..100)
            .find_map(|_| {
                thread::sleep(Duration::from_millis(50));

                x11rb::rust_connection::RustConnection::connect(Some(&display)).ok()
            })
            .unwrap()
            .0;
        let root = x11.setup().roots[0].root;

        x11.xfixes_query_version(6, 0).unwrap().reply().unwrap();

        let (program, _) = x11rb::rust_connection::RustConnection::connect(Some(&display)).unwrap();

        program.xfixes_query_version(6, 0).unwrap().reply().unwrap();

        let small = worn(24).load(&program, "left_ptr").unwrap();
        let window = program.generate_id().unwrap();

        program.xfixes_set_cursor_name(small, b"left_ptr").unwrap();
        Pointers::are_heard_of(&x11, root).unwrap();
        x11.flush().unwrap();
        x11.get_input_focus().unwrap().reply().unwrap();
        program
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                window,
                root,
                0,
                0,
                2000,
                2000,
                0,
                WindowClass::INPUT_OUTPUT,
                COPY_FROM_PARENT,
                &CreateWindowAux::new().override_redirect(1).cursor(small),
            )
            .unwrap();
        program.map_window(window).unwrap();
        program.flush().unwrap();
        program.get_input_focus().unwrap().reply().unwrap();

        let side = || {
            let image = x11.xfixes_get_cursor_image().unwrap().reply().unwrap();

            image.width.max(image.height)
        };
        let before = side();
        let mut pointers = worn(48);
        let mut heard = 0;

        for _ in 0..20 {
            x11.get_input_focus().unwrap().reply().unwrap();

            while let Some(event) = x11.poll_for_event().unwrap() {
                if let Event::XfixesCursorNotify(shown) = event {
                    heard += 1;
                    pointers.is_shown(&x11, shown.name).unwrap();
                }
            }
        }

        assert!(side() > before, "{before} {heard}");
        assert!(heard < 5, "{heard}");
    }
}
