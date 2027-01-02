use crate::coding::{Text, said};

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PointerMove {
        1 right: i32,
        2 down: i32,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PointerButton {
        1 button: u32,
        2 is_down: bool,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Scroll {
        1 right: i32,
        2 down: i32,
        3 is_over: bool,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KeyPress {
        1 key: u32,
        2 is_down: bool,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Typed {
        1 text: Text<256>,
    }
}
