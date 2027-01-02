use zeno::{Mask, Transform};

use crate::Icon;

macro_rules! outlines {
    ($($icon:ident => $name:literal),* $(,)?) => {
        const fn outline_of(icon: Icon, is_bold: bool) -> &'static str {
            match (icon, is_bold) {
                $(
                    (Icon::$icon, false) => {
                        include_str!(concat!("../assets/phosphor/regular/", $name, ".svg"))
                    }

                    (Icon::$icon, true) => {
                        include_str!(concat!("../assets/phosphor/bold/", $name, ".svg"))
                    }
                )*

                (Icon::Blank, _) => "",
            }
        }
    };
}

outlines! {
    Film => "record",
    Close => "x",
    Plus => "plus",
    Minus => "minus",
    Minimize => "minus",
    Maximize => "square",
    Restore => "copy-simple",
    Settings => "gear-six",
    Search => "magnifying-glass",
    Up => "caret-up",
    Down => "caret-down",
    Left => "caret-left",
    Right => "caret-right",
    Check => "check",
    Undo => "arrow-u-up-left",
    Copy => "copy",
    Look => "circle-half",
    Font => "text-aa",
    Cursor => "cursor-text",
    Window => "app-window",
    Terminal => "terminal",
    Keys => "keyboard",
    Called => "exclamation-mark",
    NotEqual => "not-equals",
    Equals => "equals",
    Arrow => "arrow-right",
    Lock => "lock-simple",
    SignOut => "sign-out",
    Together => "broadcast",
    Grid => "grid-four",
    Rows => "list-bullets",
    Drive => "hard-drives",
    Network => "network",
    Eject => "eject",
    Heart => "heart",
    Paste => "clipboard",
    Open => "arrow-square-out",
    Folder => "folder",
    File => "file",
    SplitRight => "square-split-horizontal",
    SplitDown => "square-split-vertical",
    Globe => "globe",
    Pencil => "pencil-simple",
    Trash => "trash",
    Pointer => "cursor",
    Scroll => "mouse-scroll",
    Restart => "arrow-clockwise",
    TurnBack => "arrow-counter-clockwise",
    Silent => "speaker-slash",
    Quiet => "speaker-low",
    Loud => "speaker-high",
    Cable => "plugs-connected",
    Cut => "wifi-slash",
    Faint => "wifi-low",
    Fair => "wifi-medium",
    Strong => "wifi-high",
    Charging => "battery-charging",
    Empty => "battery-empty",
    Low => "battery-low",
    Half => "battery-medium",
    Full => "battery-full",
    Fetch => "download-simple",
    Start => "squares-four",
    Bell => "bell",
    Hushed => "bell-slash",
    Microphone => "microphone",
    Sun => "sun",
    Power => "power",
    Bluetooth => "bluetooth",
    Phone => "device-mobile",
    Pin => "push-pin",
    Play => "play",
    Pause => "pause",
    Next => "skip-forward",
    Previous => "skip-back",
    Fill => "corners-out",
    Camera => "camera",
    Scissors => "scissors",
    Palette => "palette",
    Screen => "monitor",
    Windows => "browsers",
    Moon => "moon",
    Command => "command",
    Mouse => "mouse-simple",
    Reaching => "person-arms-spread",
    Person => "user-circle",
    Back => "arrow-left",
    Above => "arrow-up",
    Games => "game-controller",
    Headphones => "headphones",
    Speaker => "speaker-hifi",
    House => "house",
    Image => "image",
    Music => "music-notes",
    Strip => "film-strip",
    Usb => "usb",
    Sliders => "sliders-horizontal",
    Sort => "sort-ascending",
    Shield => "shield-check",
    Code => "code",
    Page => "file-text",
    Halves => "columns",
    List => "list",
    Clock => "clock",
    Crop => "crop",
    Marker => "highlighter",
    Segment => "line-segment",
    Ellipse => "circle",
    Numbered => "number-circle-one",
    Redo => "arrow-u-up-right",
    Save => "floppy-disk",
    Info => "info",
    SaveAs => "floppy-disk-back",
    Aimed => "arrow-up-right",
    Letters => "text-t",
    Checkers => "checkerboard",
    Drop => "drop",
    More => "dots-three",
    Timer => "timer",
    Filled => "square-fill",
    TrashFull => "trash-fill",
    HalfFilled => "square-half",
    Bold => "text-b",
    Backed => "highlighter-circle",
    Edit => "note-pencil",
    Dashes => "dashes",
    SharpCorner => "corner-sharp",
    RoundCorner => "corner-round",
    SmallDot => "dot-small",
    MiddleDot => "dot-middle",
    BigDot => "dot-big",
    CornerMark => "corner-mark",
    FolderOpen => "folder-open",
    Bend => "arrow-bend-down-right",
    Warning => "warning",
    Below => "arrow-down",
    Broom => "broom",
    Link => "link",
    Paragraph => "text-align-left",
    BatteryWarning => "battery-warning",
    Send => "paper-plane-right",
    MicrophoneOff => "microphone-slash",
    Airplane => "airplane-tilt",
    NoBluetooth => "bluetooth-slash",
    Eye => "eye",
    EyeShut => "eye-slash",
    Leaf => "leaf",
    Scales => "scales",
    Gauge => "gauge",
    Trouble => "warning-circle",
    Unshielded => "shield",
    Playing => "play-fill",
    Paused => "pause-fill",
    Backward => "skip-back-fill",
    Forward => "skip-forward-fill",
    Key => "key",
    Hourglass => "hourglass",
    Unlocked => "lock-simple-open",
    History => "clock-counter-clockwise",
    Prohibited => "prohibit",
    Upload => "upload-simple",
    Exchange => "arrows-left-right",
    Smiley => "smiley",
    Hand => "hand",
    Paw => "paw-print",
    Meal => "fork-knife",
    Ball => "soccer-ball",
    Bulb => "lightbulb",
    Flag => "flag",
    Crosshair => "crosshair",
    Grip => "dots-six-vertical",
    Function => "function",
    Backspace => "backspace",
    UpAndDown => "arrows-down-up",
    Fingerprint => "fingerprint",
}

impl Icon {
    pub const fn of_a_charge(share: f32) -> Self {
        match share {
            ..=0.1 => Self::Empty,
            ..0.4 => Self::Low,
            ..0.8 => Self::Half,
            _ => Self::Full,
        }
    }

    pub fn drawn(self, side: u32) -> Vec<u8> {
        const LARGEST_IN_BOLD: u32 = 17;

        let outline = path_in(outline_of(self, side <= LARGEST_IN_BOLD));

        filled(outline, side)
    }
}

fn path_in(svg: &'static str) -> &'static str {
    svg.split_once(" d=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or("", |(path, _)| path)
}

fn filled(path: &str, side: u32) -> Vec<u8> {
    const BOX: f32 = 256.0;

    let mut pixels = vec![0; (side * side) as usize];

    if !path.is_empty() {
        let scale = side as f32 / BOX;

        Mask::new(path)
            .transform(Some(Transform::scale(scale, scale)))
            .size(side, side)
            .render_into(&mut pixels, None);
    }

    pixels
}

#[cfg(test)]
mod tests {
    use crate::Icon;

    #[test]
    fn a_battery_is_as_full_on_its_sign_as_it_is() {
        for (share, icon) in [
            (0.0, Icon::Empty),
            (0.1, Icon::Empty),
            (0.11, Icon::Low),
            (0.39, Icon::Low),
            (0.5, Icon::Half),
            (0.8, Icon::Full),
            (1.0, Icon::Full),
        ] {
            assert_eq!(Icon::of_a_charge(share), icon, "{share}");
        }
    }

    #[test]
    fn every_icon_is_seen_at_the_smallest_size_and_lies_within_its_box() {
        for icon in [
            Icon::Start,
            Icon::Bell,
            Icon::Hushed,
            Icon::Microphone,
            Icon::Sun,
            Icon::Film,
            Icon::Power,
            Icon::Bluetooth,
            Icon::Play,
            Icon::Pause,
            Icon::Next,
            Icon::Previous,
            Icon::Fill,
            Icon::Camera,
            Icon::Scissors,
            Icon::Palette,
            Icon::Screen,
            Icon::Windows,
            Icon::Moon,
            Icon::Command,
            Icon::Mouse,
            Icon::Person,
            Icon::Back,
            Icon::Above,
            Icon::Games,
            Icon::Headphones,
            Icon::Speaker,
            Icon::House,
            Icon::Image,
            Icon::Music,
            Icon::Strip,
            Icon::Usb,
            Icon::Sliders,
            Icon::Sort,
            Icon::Shield,
            Icon::Code,
            Icon::Page,
            Icon::Halves,
            Icon::List,
            Icon::Clock,
            Icon::Phone,
            Icon::Pin,
            Icon::Close,
            Icon::Plus,
            Icon::Minus,
            Icon::Minimize,
            Icon::Maximize,
            Icon::Restore,
            Icon::Settings,
            Icon::Search,
            Icon::Up,
            Icon::Down,
            Icon::Check,
            Icon::Undo,
            Icon::Copy,
            Icon::Left,
            Icon::Right,
            Icon::Look,
            Icon::Font,
            Icon::Cursor,
            Icon::Window,
            Icon::Terminal,
            Icon::Keys,
            Icon::Called,
            Icon::NotEqual,
            Icon::Equals,
            Icon::Arrow,
            Icon::Lock,
            Icon::SignOut,
            Icon::Together,
            Icon::Grid,
            Icon::Rows,
            Icon::Drive,
            Icon::Network,
            Icon::Eject,
            Icon::Heart,
            Icon::Paste,
            Icon::Open,
            Icon::Folder,
            Icon::File,
            Icon::SplitRight,
            Icon::SplitDown,
            Icon::Globe,
            Icon::Pencil,
            Icon::Trash,
            Icon::Pointer,
            Icon::Scroll,
            Icon::Restart,
            Icon::TurnBack,
            Icon::Fetch,
            Icon::Silent,
            Icon::Quiet,
            Icon::Loud,
            Icon::Cable,
            Icon::Cut,
            Icon::Faint,
            Icon::Fair,
            Icon::Strong,
            Icon::Charging,
            Icon::Empty,
            Icon::Low,
            Icon::Half,
            Icon::Full,
            Icon::Crop,
            Icon::Marker,
            Icon::Segment,
            Icon::Ellipse,
            Icon::Numbered,
            Icon::Redo,
            Icon::Save,
            Icon::SaveAs,
            Icon::Info,
            Icon::Aimed,
            Icon::Letters,
            Icon::Checkers,
            Icon::Drop,
            Icon::More,
            Icon::Timer,
            Icon::Filled,
            Icon::HalfFilled,
            Icon::Bold,
            Icon::Backed,
            Icon::Edit,
            Icon::Dashes,
            Icon::SharpCorner,
            Icon::RoundCorner,
            Icon::SmallDot,
            Icon::MiddleDot,
            Icon::BigDot,
            Icon::CornerMark,
            Icon::FolderOpen,
            Icon::Bend,
            Icon::Warning,
            Icon::Below,
            Icon::Broom,
            Icon::Link,
            Icon::Paragraph,
            Icon::BatteryWarning,
            Icon::Send,
            Icon::MicrophoneOff,
            Icon::Airplane,
            Icon::NoBluetooth,
            Icon::Eye,
            Icon::EyeShut,
            Icon::Leaf,
            Icon::Scales,
            Icon::Gauge,
            Icon::Trouble,
            Icon::Unshielded,
            Icon::Playing,
            Icon::Paused,
            Icon::Backward,
            Icon::Forward,
            Icon::Key,
            Icon::Hourglass,
            Icon::Unlocked,
            Icon::History,
            Icon::Prohibited,
            Icon::Upload,
            Icon::Exchange,
            Icon::Smiley,
            Icon::Hand,
            Icon::Paw,
            Icon::Meal,
            Icon::Ball,
            Icon::Bulb,
            Icon::Flag,
            Icon::Crosshair,
            Icon::Grip,
            Icon::Function,
            Icon::Backspace,
            Icon::UpAndDown,
            Icon::Fingerprint,
        ] {
            for side in [12, 14, 56] {
                let pixels = icon.drawn(side);
                let side = side as usize;

                assert_eq!(pixels.len(), side * side);
                assert!(pixels.iter().any(|pixel| *pixel > 110), "{icon:?} {side}");
            }

            assert!(
                icon.drawn(56)[..56].iter().all(|pixel| *pixel == 0),
                "{icon:?}"
            );
        }
    }
}
