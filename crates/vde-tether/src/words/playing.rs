use crate::{
    coding::{Few, Text, picked, said},
    keys::PictureId,
};

picked! {
    pub enum PlayingState {
        1 Plays,
        2 Rests,
        3 Loads,
    } else Unknown
}

picked! {
    pub enum PlayerCommand {
        1 PlayOrPause,
        2 Play,
        3 Pause,
        4 Next,
        5 Previous,
        6 Stop,
        7 SeekTo,
        8 SetVolume,
    } else Unknown
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Playing {
        1 player: Text<256>,
        2 name: Text<128>,
        3 state: PlayingState,
        4 title: Text<1024>,
        5 artist: Text<1024>,
        6 album: Text<1024>,
        7 art: Option<PictureId>,
        8 position_ms: Option<u64>,
        9 position_age_ms: u32,
        10 length_ms: Option<u64>,
        11 volume_percent: Option<u8>,
        12 can: Few<PlayerCommand, 16>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PlayingEnded {
        1 player: Text<256>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PlayerOrder {
        1 player: Text<256>,
        2 command: PlayerCommand,
        3 value: Option<u64>,
    }
}
