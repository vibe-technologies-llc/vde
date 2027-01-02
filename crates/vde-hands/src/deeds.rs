use std::{rc::Rc, thread};

use vde_keys::Strike;
use vde_toolkit::{
    Post,
    wayland::{Click, ForTheHands, Hands},
};

use crate::error::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deed {
    Strikes(Strike),
    Writes(String),
    ClicksNext(Click),
}

pub type Does = Rc<dyn Fn(Deed)>;

pub fn taken() -> Result<(Does, Hands)> {
    let hands = Hands::taken().map_err(|source| Error::NoHands { source })?;
    let strikes = hands.strikes();

    let does: Does = Rc::new(move |deed| match deed {
        Deed::Strikes(Strike { code, is_pressed }) => strikes.strike(code, is_pressed),
        Deed::Writes(text) => strikes.write(&text),
        Deed::ClicksNext(click) => strikes.click_next(click),
    });

    Ok((does, hands))
}

pub fn hear<M: Send + 'static>(mut hands: Hands, post: Post<M>, told: fn(ForTheHands) -> M) {
    thread::spawn(move || {
        while let Ok(all) = hands.wait() {
            for one in all {
                if !post.send(told(one)) {
                    return;
                }
            }
        }
    });
}
