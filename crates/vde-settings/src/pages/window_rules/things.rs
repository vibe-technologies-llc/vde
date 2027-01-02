use vde_config::{Allowed, Bar, Large, OnDesktop, OpensAs, OpensAt, Ruled};
use vde_toolkit::widgets::Icon;

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    OnTop,
    Desktop,
    Screen,
    OpensAs,
    Place,
    Size,
    Keyboard,
    Taskbar,
    Switcher,
    TitleBar,
    SeeThrough,
    Unused,
    Animations,
    Front,
    AllKeys,
    Awake,
    Black,
    Refresh,
    Tearing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Opens,
    Games,
    Always,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub desktop: Option<OnDesktop>,
    pub size: Option<Large>,
    pub place: Option<(i32, i32)>,
    pub screen: Option<String>,
}

impl Thing {
    pub const ALL: [Self; 19] = [
        Self::OnTop,
        Self::Desktop,
        Self::Screen,
        Self::OpensAs,
        Self::Place,
        Self::Size,
        Self::Keyboard,
        Self::Taskbar,
        Self::Switcher,
        Self::TitleBar,
        Self::SeeThrough,
        Self::Unused,
        Self::Animations,
        Self::Front,
        Self::AllKeys,
        Self::Awake,
        Self::Black,
        Self::Refresh,
        Self::Tearing,
    ];

    pub const fn of(group: Group) -> &'static [Self] {
        match group {
            Group::Opens => &[
                Self::OpensAs,
                Self::Size,
                Self::Place,
                Self::Screen,
                Self::Desktop,
                Self::Keyboard,
            ],
            Group::Games => &[Self::Refresh, Self::Tearing],
            Group::Always => &[
                Self::OnTop,
                Self::Taskbar,
                Self::Switcher,
                Self::TitleBar,
                Self::SeeThrough,
                Self::Unused,
                Self::Animations,
                Self::Front,
                Self::AllKeys,
                Self::Awake,
                Self::Black,
            ],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::OnTop => words::rules_on_top(),
            Self::Desktop => words::rules_desktop(),
            Self::Screen => words::rules_screen(),
            Self::OpensAs => words::rules_opens_as(),
            Self::Place => words::rules_place(),
            Self::Size => words::rules_size(),
            Self::Keyboard => words::rules_keyboard(),
            Self::Taskbar => words::rules_no_taskbar(),
            Self::Switcher => words::rules_no_switcher(),
            Self::TitleBar => words::rules_title_bar(),
            Self::SeeThrough => words::rules_see_through(),
            Self::Unused => words::rules_see_through_unused(),
            Self::Animations => words::rules_animations(),
            Self::Front => words::rules_front(),
            Self::AllKeys => words::rules_all_keys(),
            Self::Awake => words::rules_awake(),
            Self::Black => words::rules_black(),
            Self::Refresh => words::rules_refresh(),
            Self::Tearing => words::rules_tearing(),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::OnTop => words::rules_on_top_about(),
            Self::Desktop => words::rules_desktop_about(),
            Self::Screen => words::rules_screen_about(),
            Self::OpensAs => words::rules_opens_as_about(),
            Self::Place => words::rules_place_about(),
            Self::Size => words::rules_size_about(),
            Self::Keyboard => words::rules_keyboard_about(),
            Self::Taskbar => words::rules_no_taskbar_about(),
            Self::Switcher => words::rules_no_switcher_about(),
            Self::TitleBar => words::rules_title_bar_about(),
            Self::SeeThrough => words::rules_see_through_about(),
            Self::Unused => words::rules_see_through_unused_about(),
            Self::Animations => words::rules_animations_about(),
            Self::Front => words::rules_front_about(),
            Self::AllKeys => words::rules_all_keys_about(),
            Self::Awake => words::rules_awake_about(),
            Self::Black => words::rules_black_about(),
            Self::Refresh => words::rules_refresh_about(),
            Self::Tearing => words::rules_tearing_about(),
        }
    }

    pub fn is_found_by(self, sought: &[String]) -> bool {
        let more = match self {
            Self::SeeThrough | Self::Unused => words::rules_see_through_search(),
            Self::AllKeys => words::rules_all_keys_search(),
            Self::Awake => words::rules_awake_search(),
            Self::Black => words::rules_black_search(),
            Self::Refresh => words::rules_refresh_search(),
            Self::Tearing => words::rules_tearing_search(),
            _ => "",
        };
        let said = format!("{} {more}", self.name()).to_lowercase();

        sought.iter().all(|word| said.contains(word))
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::OnTop => Icon::Pin,
            Self::Desktop => Icon::Start,
            Self::Screen => Icon::Screen,
            Self::OpensAs => Icon::Window,
            Self::Place => Icon::Crosshair,
            Self::Size => Icon::Fill,
            Self::Keyboard => Icon::Keys,
            Self::Taskbar => Icon::Maximize,
            Self::Switcher => Icon::Windows,
            Self::TitleBar => Icon::SplitDown,
            Self::SeeThrough => Icon::Look,
            Self::Unused => Icon::Drop,
            Self::Animations => Icon::Play,
            Self::Front => Icon::Above,
            Self::AllKeys => Icon::Command,
            Self::Awake => Icon::Sun,
            Self::Black => Icon::EyeShut,
            Self::Refresh => Icon::Gauge,
            Self::Tearing => Icon::Exchange,
        }
    }

    pub const fn is_set(self, ruled: &Ruled) -> bool {
        match self {
            Self::OnTop => ruled.stays_on_top.is_some(),
            Self::Desktop => ruled.desktop.is_some(),
            Self::Screen => ruled.screen.is_some(),
            Self::OpensAs => ruled.opens_as.is_some(),
            Self::Place => ruled.opens_at.is_some(),
            Self::Size => ruled.size.is_some(),
            Self::Keyboard => ruled.takes_the_keyboard.is_some(),
            Self::Taskbar => ruled.in_the_taskbar.is_some(),
            Self::Switcher => ruled.in_the_switcher.is_some(),
            Self::TitleBar => ruled.title_bar.is_some(),
            Self::SeeThrough => ruled.opacity.is_some(),
            Self::Unused => ruled.opacity_unused.is_some(),
            Self::Animations => ruled.animated.is_some(),
            Self::Front => ruled.comes_forward.is_some(),
            Self::AllKeys => ruled.gets_all_keys.is_some(),
            Self::Awake => ruled.keeps_awake.is_some(),
            Self::Black => ruled.hidden_from_captures.is_some(),
            Self::Refresh => ruled.variable_refresh.is_some(),
            Self::Tearing => ruled.tearing.is_some(),
        }
    }

    pub fn take_out_of(self, ruled: &mut Ruled) {
        match self {
            Self::OnTop => ruled.stays_on_top = None,
            Self::Desktop => ruled.desktop = None,
            Self::Screen => ruled.screen = None,
            Self::OpensAs => ruled.opens_as = None,
            Self::Place => ruled.opens_at = None,
            Self::Size => ruled.size = None,
            Self::Keyboard => ruled.takes_the_keyboard = None,
            Self::Taskbar => ruled.in_the_taskbar = None,
            Self::Switcher => ruled.in_the_switcher = None,
            Self::TitleBar => ruled.title_bar = None,
            Self::SeeThrough => ruled.opacity = None,
            Self::Unused => ruled.opacity_unused = None,
            Self::Animations => ruled.animated = None,
            Self::Front => ruled.comes_forward = None,
            Self::AllKeys => ruled.gets_all_keys = None,
            Self::Awake => ruled.keeps_awake = None,
            Self::Black => ruled.hidden_from_captures = None,
            Self::Refresh => ruled.variable_refresh = None,
            Self::Tearing => ruled.tearing = None,
        }
    }

    pub fn put_into(self, ruled: &mut Ruled, now: &Now) {
        const SEE_THROUGH: u8 = 90;
        const SIZE: Large = Large {
            width: 800,
            height: 600,
        };

        match self {
            Self::OnTop => ruled.stays_on_top = Some(true),
            Self::Desktop => ruled.desktop = Some(now.desktop.unwrap_or(OnDesktop::One(1))),
            Self::Screen => ruled.screen.clone_from(&now.screen),
            Self::OpensAs => ruled.opens_as = Some(OpensAs::Maximized),

            Self::Place => {
                ruled.opens_at = Some(
                    now.place
                        .map_or(OpensAt::TheMiddle, |(x, y)| OpensAt::Place { x, y }),
                );
            }

            Self::Size => ruled.size = Some(now.size.unwrap_or(SIZE)),
            Self::Keyboard => ruled.takes_the_keyboard = Some(false),
            Self::Taskbar => ruled.in_the_taskbar = Some(false),
            Self::Switcher => ruled.in_the_switcher = Some(false),
            Self::TitleBar => ruled.title_bar = Some(Bar::Never),
            Self::SeeThrough => ruled.opacity = Some(SEE_THROUGH),
            Self::Unused => ruled.opacity_unused = Some(SEE_THROUGH),
            Self::Animations => ruled.animated = Some(false),
            Self::Front => ruled.comes_forward = Some(false),
            Self::AllKeys => ruled.gets_all_keys = Some(true),
            Self::Awake => ruled.keeps_awake = Some(true),
            Self::Black => ruled.hidden_from_captures = Some(true),
            Self::Refresh => ruled.variable_refresh = Some(Allowed::Always),
            Self::Tearing => ruled.tearing = Some(Allowed::Always),
        }
    }
}
