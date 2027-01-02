use crate::coding::said;

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct BrowseWanted {
        1 session: u64,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct BrowseRefused {
        1 session: u64,
    }
}
