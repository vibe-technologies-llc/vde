use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use vde_core::Picture;
use vde_programs::{Dress, Entry, Shelf};
use vde_toolkit::{Drawn, Element, Post, in_a_card, widgets::Icon};

use crate::Message;

#[derive(Clone, Debug)]
pub struct Painted {
    dress: Dress,
    faces: Vec<(String, Option<Picture>)>,
}

#[derive(Debug, Default)]
pub struct Faces {
    dress: Dress,
    known: RefCell<HashMap<String, Option<Picture>>>,
    asked: Option<Sender<String>>,
}

impl Faces {
    pub fn painted_in(dress: Dress, post: Post<Message>) -> Self {
        let (asked, wanted) = mpsc::channel();
        let worn = dress.clone();

        thread::spawn(move || paint(&worn, &wanted, &post));

        Self {
            dress,
            known: RefCell::default(),
            asked: Some(asked),
        }
    }

    pub fn learn(&mut self, painted: Painted) {
        if painted.dress == self.dress {
            self.known.get_mut().extend(painted.faces);
        }
    }

    #[cfg(test)]
    pub fn knows(&mut self, icon: &str, picture: Picture) {
        self.known.get_mut().insert(icon.to_owned(), Some(picture));
    }

    pub fn of(&self, program: Option<&Entry>) -> Option<Picture> {
        const UNKNOWN: &str = "application-x-executable";

        let name = program.and_then(|program| program.icon.as_deref());

        name.and_then(|name| self.named(name))
            .or_else(|| self.named(UNKNOWN))
    }

    pub fn in_a_card_beside(
        &self,
        program: Option<&Entry>,
        row: Element<Message>,
    ) -> Element<Message> {
        const SIDE: f32 = 20.0;
        const BETWEEN: u16 = 12;

        let face = in_a_card::pictured(self.of(program), Icon::Window, SIDE);

        Element::apart(BETWEEN, vec![face, row])
    }

    pub fn beside(&self, program: Option<&Entry>, row: Element<Message>) -> Element<Message> {
        const SIDE: f32 = 24.0;

        let face = self.of(program).map_or_else(
            || {
                Element::Drawn(Drawn {
                    wide: Some(SIDE),
                    tall: SIDE,
                    draw: Rc::new(|_, _| {}),
                })
            },
            |picture| Element::Picture(picture, SIDE),
        );

        Element::row(vec![face, row])
    }

    pub fn named(&self, name: &str) -> Option<Picture> {
        if let Some(known) = self.known.borrow().get(name) {
            return known.clone();
        }

        let asked = self.asked.as_ref()?;

        self.known.borrow_mut().insert(name.to_owned(), None);

        let _ = asked.send(name.to_owned());

        None
    }
}

fn paint(dress: &Dress, wanted: &Receiver<String>, post: &Post<Message>) {
    const SIDE: u32 = 48;
    const AT_ONCE: usize = 24;

    let mut shelf = Shelf::default();

    while let Ok(first) = wanted.recv() {
        let icons = shelf.icons(dress);
        let faces = [first]
            .into_iter()
            .chain(wanted.try_iter())
            .take(AT_ONCE)
            .map(|name| {
                let picture = icons.drawn(&name, SIDE);

                (name, picture)
            })
            .collect();

        let painted = Painted {
            dress: dress.clone(),
            faces,
        };

        if !post.send(Message::Faces(painted)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Picture, Pixels, Size};
    use vde_programs::{Dress, Entry};

    use super::{Faces, Painted};

    #[test]
    fn a_program_shows_its_own_icon_or_the_usual_one_and_none_of_another_theme() {
        let picture = |side: u32| {
            Picture::from(Pixels {
                size: Size {
                    width: side as i32,
                    height: side as i32,
                },
                bytes: vec![0; (side * side * 4) as usize],
            })
        };
        let wide = |face: Option<Picture>| face.map(|face| face.size.width);
        let mut faces = Faces::default();
        let mut mail = Entry::of_a_command("mail".to_owned(), "mail".to_owned());

        mail.icon = Some("mail".to_owned());

        assert_eq!(wide(faces.of(Some(&mail))), None);

        faces.learn(Painted {
            dress: Dress::default(),
            faces: vec![
                ("mail".to_owned(), Some(picture(2))),
                ("application-x-executable".to_owned(), Some(picture(1))),
            ],
        });
        faces.learn(Painted {
            dress: Dress {
                is_on_dark: true,
                ..Dress::default()
            },
            faces: vec![("mail".to_owned(), Some(picture(3)))],
        });

        assert_eq!(wide(faces.of(Some(&mail))), Some(2));
        assert_eq!(wide(faces.of(None)), Some(1));
    }
}
