mod about;
mod album;
mod alone;
mod app;
mod awaited;
mod calendar;
mod card;
#[cfg(test)]
mod cost;
mod crew;
mod desk;
mod desktop;
mod dock;
mod editor;
mod element;
mod error;
mod extent;
mod face;
mod framing;
mod glazing;
mod greeting;
mod grid;
mod heard;
mod house;
pub mod in_a_card;
pub mod launched;
mod listening;
pub mod machine;
mod mirror;
mod mixer;
mod news;
mod offscreen;
mod own;
mod page;
pub mod page_head;
mod picking;
#[cfg(test)]
mod pictures;
mod plane;
mod plea;
mod previews;
mod prompt;
mod quick;
mod raised;
mod resting;
pub mod sheet;
mod sheets;
mod slip;
pub mod soft_graph;
mod stage;
mod starting;
mod stepping;
mod touch;
mod want;
mod window;
mod words;

pub use vde_aloud as aloud;
pub use vde_config as config;
pub use vde_document as document;
pub use vde_render as render;
pub use vde_syntax as syntax;
pub use vde_theme as theme;
pub use vde_wayland as wayland;
pub use vde_widgets as widgets;

pub use crate::{
    about::{About, VERSION},
    album::{Album, Day},
    alone::{Alone, AskedAgain, Started, bound_for_the_same_person, of_the_same_person},
    app::{
        App, Asking, Command, Heeded, Input, Looking, Place, Ready, SettingsTab, TabAsked,
        TitleButton, TitleWord, Voiced, once_there_is_a_screen, own_name, reached, run,
        run_on_each_named_screen, run_on_each_screen, run_on_every_screen,
    },
    awaited::Awaited,
    crew::{Crew, Seat},
    desk::{Desk, Fitted, Keys, Post, Wish},
    dock::{
        Block, CarriedSign, DeskTile, Desktops, Dock, Docked, Half, Knob, LeafOfAModel, Lines,
        Model, Music, OnAMap, Ordered, Running, Small, THE_PARTS, THE_PROGRAMS, Tile, Told,
    },
    editor::{
        Between, EdgeMark, Hung as HungByALine, Margin, Moved, Noted, Notes, Noting,
        Tint as LineTint,
    },
    element::{
        Afloat, Area, Aside, BarButton, Before, Branch, Brought, Button, Calendar, Canvas, Cell,
        Choice, Closeness, Closer, Column, Crumb, Dialog, Drawn, DropDown, Drops, Editor, Element,
        End, FieldEnd, Flies, Fold, Folded, Footed, Frame, Gathered, Ground, Halves, Hand, Head,
        Heading, Item, Keyword, Leads, Leaf, Lettered, LiesIn, Line, LineEnd, Look, Many, Menus,
        Nearness, Offer, Offers, Pad, Paged, PagesLie, Parted, Pen, Photo, Piece, Placing, Plate,
        Room, Ruled, Said, Sample, SecretTyping, Setting, Shown, Shuffle, Sight, Sign, Slab,
        SlabGround, Spot, Steer, Steered, Stepper, Stretches, Stroke, Swatch, TableCells, Takes,
        Text, Tick, Ticked, Toggle, Tone, Tool, Tools, Towards, Trail, Turned, TypedBy, TypedLine,
        Typing, Way, Wide, Words, Written, Zoom,
    },
    error::{Error, Result},
    extent::Extent,
    face::key_of_a_tab_at_the_side,
    framing::draw_a_frame_over,
    greeting::{Face, Greeting, Guest, Hangs, Hung, Offered, PasswordPill, Song, Tag, Tried, Word},
    grid::{
        Grid, GridAloud, GridAt, GridDown, GridFit, GridLaid, GridLine, GridPen, GridSaid,
        GridScroll,
    },
    house::{Arrival, Door, Parcel, Stay, paths_as_said, paths_heard, run_in_a_house},
    mirror::is_leftward_now,
    mixer::{Mixer, MixerPart, Mixing},
    news::{Act, Art, Caption, Cut, Level, Lies, Lift, Lifting, News, Pile, Reply, Weight},
    offscreen::{
        BESIDE_WHAT_IS_RAISED, Checked, Exception, ExceptionKind, Film, Finding, FindingKind,
        Offscreen, TextSize, ThemeChecked, Walked, target_meets_size,
    },
    own::{Neighbour, OwnAsked, OwnSettings, Rows},
    page::columns_within,
    picking::{Carried, Chosen, Gives, Pick, Picks, TypedAhead},
    plane::{Plane, PlaneFit, PlaneMoved, PlaneSpan},
    plea::{Plea, spaced},
    previews::{Arranged, Peek, Preview, Previews},
    prompt::{Answer, AnswerKind, Answered, Emblem, OnTheFoot, Prompt},
    quick::{
        Beside, Blank, Chip, Heed, Lead, Mark, Named, Password, Quick, Row, RowEnd, Seek, Slider,
        Square, Switch, Title, Unlock,
    },
    resting::Resting,
    starting::said_to_a_new_program,
    stepping::{Stepping, Visited},
};
