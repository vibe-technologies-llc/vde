use std::sync::Arc;

use vde_core::Size;
use vde_toolkit::{App, Desk, Element, Lies, Pile, Place, Ready, widgets::GrowsFrom};
use vde_words::common;

use crate::{
    Message,
    board::{Board, Sort, Why},
    cards::level_of,
    error::Result,
};

pub(crate) struct Levels {
    pub board: Arc<Board>,
}

impl App for Levels {
    type Message = Message;

    fn title(&self) -> String {
        common::notifications().to_owned()
    }

    fn place(&self) -> Place {
        Place::Level
    }

    fn size(&self) -> Size {
        const LEVEL: i32 = 248;
        const AROUND: i32 = 12;

        Size {
            width: LEVEL + 2 * AROUND,
            height: 84,
        }
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        self.board.tells(Sort::Levels, move || {
            post.send(Message::Changed);
        });
        desk.post().send(Message::Changed);
    }

    fn view(&self) -> Element<Message> {
        Element::Pile(Pile {
            lies: Lies::Middle,
            grows_from: GrowsFrom::Below,
            all: self
                .board
                .shown(Sort::Levels)
                .iter()
                .map(|seen| Element::Level(level_of(&seen.notice)))
                .collect(),
        })
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Choose(id, action) => self.board.choose(id, &action),
            Message::Dismiss(id) => self.board.close(&[id], Why::Dismissed),
            _ => {}
        }

        if self.board.shown(Sort::Levels).is_empty() {
            desk.close();
        }
    }
}

pub fn shown(board: &Arc<Board>) -> Result<()> {
    let ready = Ready::new()?;

    loop {
        board.wait_for(Sort::Levels)?;
        ready.run(Levels {
            board: Arc::clone(board),
        })?;
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, mpsc::channel},
        time::{Duration, Instant},
    };

    use vde_toolkit::{App, Element, Pile};

    use super::Levels;
    use crate::{
        board::{Board, Sort},
        notice::{Notice, Share},
    };

    #[test]
    fn how_loud_it_is_stands_apart_from_the_notices() {
        let board = Arc::new(Board::new(channel().0));
        let soon = Some(Instant::now() + Duration::from_secs(60));
        let level = Notice {
            is_passing: true,
            is_a_level: true,
            share: Some(Share::of(85)),
            ..Notice::new("vde-panel", "Volume", "", &[])
        };

        board.pin(Notice::new("Mail", "News", "", &[]), 0, soon);

        let id = board.pin(level, 0, soon);
        let levels = Levels {
            board: Arc::clone(&board),
        };
        let Element::Pile(Pile { all, .. }) = levels.view() else {
            panic!("the levels are no pile");
        };

        assert!(matches!(all.as_slice(), [Element::Level(level)] if level.percent == Some(85)));
        assert_eq!(board.shown(Sort::Levels)[0].notice.id, id);
        assert_eq!(board.shown(Sort::Notices).len(), 1);
    }
}
