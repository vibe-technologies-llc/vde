use crate::{
    coding::{Few, Text, said},
    keys::PictureId,
};

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Notice {
        1 key: Text<256>,
        2 app: Text<128>,
        3 app_id: Text<256>,
        4 app_picture: Option<PictureId>,
        5 title: Text<1024>,
        6 text: Text<16384>,
        7 posted_at_ms: u64,
        8 can_be_put_away: bool,
        9 is_secret: bool,
        10 is_silent: bool,
        11 picture: Option<PictureId>,
        12 buttons: Few<Button, 8>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Button {
        1 number: u32,
        2 label: Text<128>,
        3 answer_hint: Option<Text<128>>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct NoticeEnded {
        1 key: Text<256>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct NoticePress {
        1 key: Text<256>,
        2 button: Option<u32>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct NoticeAnswered {
        1 key: Text<256>,
        2 button: u32,
        3 answer: Text<16384>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct NoticePutAway {
        1 key: Text<256>,
    }
}
