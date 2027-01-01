use std::rc::Rc;

use vde_toolkit::Leaf;

use crate::Message;

pub fn leaf(mixer: &vde_toolkit::Mixer) -> Leaf<Message> {
    const WIDE: f32 = 316.0;
    const TALLEST: f32 = 380.0;

    Leaf {
        view: mixer.view(
            "own colour",
            "#c4a7e7",
            Rc::new(|(part, stroke)| Message::OwnColour(part, stroke)),
            Message::WriteAColour,
        ),
        wide: WIDE,
        tallest: TALLEST,
    }
}
