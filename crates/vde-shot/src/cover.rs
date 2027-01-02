use std::{rc::Rc, sync::mpsc::Sender};

use vde_core::{Chord, Key, Modifiers, Picture};
use vde_toolkit::{
    Afloat, App, Command, Desk, Drawn, Element, Place, Stroke, Tone, page_head::parting,
    widgets::Icon,
};

use crate::{
    bar,
    loupe::{self, Told},
    part::colour_at,
    parts, words,
};

#[derive(Clone, Debug)]
pub enum Message {
    Stroke(Stroke),
    Nothing,
}

pub struct Cover {
    picture: Picture,
    says: Sender<Option<[u8; 3]>>,
    over: Option<(f32, f32)>,
}

impl Cover {
    pub const fn over(picture: Picture, says: Sender<Option<[u8; 3]>>) -> Self {
        Self {
            picture,
            says,
            over: None,
        }
    }

    fn colour(&self) -> Option<[u8; 3]> {
        let (x, y) = self.pixel()?;

        colour_at(&self.picture, (x, y))
    }

    fn pixel(&self) -> Option<(i32, i32)> {
        let (across, down) = self.over?;
        let size = self.picture.size;
        let along = |share: f32, length: i32| ((share * length as f32) as i32).min(length - 1);

        Some((along(across, size.width), along(down, size.height)))
    }

    fn say(&self, picked: Option<[u8; 3]>, desk: &mut Desk<Message>) {
        let _ = self.says.send(picked);

        desk.close();
    }
}

impl App for Cover {
    type Message = Message;

    fn title(&self) -> String {
        words::picture_of_the_screen().to_owned()
    }

    fn place(&self) -> Place {
        Place::Cover
    }

    fn view(&self) -> Element<Message> {
        let picture = self.picture.clone();
        let (over, pixel) = (self.over, self.pixel());

        Element::Drawn(Drawn {
            wide: None,
            tall: 0.0,
            draw: Rc::new(move |screen, on| {
                on.picture(screen, &picture);

                if let (Some((across, down)), Some(pixel)) = (over, pixel) {
                    let pointer = (
                        screen.x + across * screen.width,
                        screen.y + down * screen.height,
                    );

                    loupe::draw(
                        screen,
                        on,
                        (&picture, pixel),
                        pointer,
                        (pixel, Told::Colour),
                    );
                }
            }),
        })
        .stroked(Message::Stroke)
        .under(vec![Afloat {
            place: Rc::new(|screen, (width, _), measure| {
                const FROM_THE_TOP: f32 = 16.0;

                (
                    (screen.x + (screen.width - width) / 2.0).round(),
                    screen.y + measure.of(FROM_THE_TOP).round(),
                )
            }),
            inner: parts::top_bar(vec![
                parts::sign(Icon::Palette, 16.0, Tone::Accent),
                Element::blank(6.0, 1.0),
                Element::text(words::click_a_colour()),
                Element::blank(2.0, 1.0),
                parting(),
                bar::leaving(Message::Nothing),
            ]),
        }])
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Stroke(
                Stroke::Over { across, down }
                | Stroke::Begins { across, down }
                | Stroke::Goes { across, down },
            ) => self.over = Some((across, down)),

            Message::Stroke(Stroke::Ends) => {
                if let Some(colour) = self.colour() {
                    self.say(Some(colour), desk);
                }
            }

            Message::Nothing => self.say(None, desk),
        }
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.say(None, desk);
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, words::take_nothing(), Message::Nothing)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use vde_core::{Pixels, Size};
    use vde_toolkit::{App, Desk, Stroke};

    use super::{Cover, Message};

    #[test]
    fn a_colour_is_that_of_the_pixel_and_escape_takes_none() {
        let mut pixels = Pixels::clear(Size {
            width: 100,
            height: 100,
        });

        pixels.bytes.fill(9);

        let (says, said) = channel();
        let mut cover = Cover::over(pixels.into(), says);
        let mut desk = Desk::default();

        for stroke in [
            Stroke::Begins {
                across: 1.0,
                down: 1.0,
            },
            Stroke::Ends,
        ] {
            cover.update(Message::Stroke(stroke), &mut desk);
        }

        assert_eq!(said.try_recv(), Ok(Some([9, 9, 9])));

        cover.update(Message::Nothing, &mut desk);

        assert_eq!(said.try_recv(), Ok(None));
    }
}
