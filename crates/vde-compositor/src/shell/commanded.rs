use vde_config::{THE_COLOR_PICKER, THE_SCREEN_KEYBOARD, THE_SECOND_SCREEN, THE_TASK_MANAGER};
use vde_input::{Command, Shortcuts};
use vde_wm::Placement;

use super::{Shell, switching::Stride};

impl Shell {
    pub fn is_commanded_from_afar_by(&mut self, shortcuts: &Shortcuts) {
        self.remotes.are_bound_as(shortcuts);
    }

    pub fn does_as_told(&mut self, command: Command) -> bool {
        match command {
            Command::OpenTheLauncher => self.open_the_launcher(),

            Command::ShowWhatWasCopied => {
                if self.walks_what_was_copied() {
                    return false;
                }

                self.show_what_was_copied();
            }

            Command::PickAnEmoji => self.pick_an_emoji(),
            Command::Lock => self.ask_to_lock(),
            Command::Search => self.search(),
            Command::CloseTheWindow => self.close_the_focused(),
            Command::MinimizeTheWindow => self.minimize_the_focused(),
            Command::MaximizeTheWindow => self.turn_the_focused(Placement::Maximized),
            Command::FillTheScreen => self.turn_the_focused(Placement::Fullscreen),
            Command::StayOnTop => self.keep_the_focused_on_top_or_not(),
            Command::FloatTheWindow => self.float_the_focused_or_not(),
            Command::TurnTheSplit => self.turn_the_focused_around(),
            Command::SendTheWindowBehind => self.send_the_focused_behind(),
            Command::ArrangeTheDesk => self.arrange_the_desk_or_not(),
            Command::ShowTheDesk => self.show_the_desk_or_the_windows(),
            Command::ShowAllWindows => self.show_all_windows_or_not(),
            Command::OpenTheFiles => self.begin_a_program("vde-files"),
            Command::OpenTheSettings => self.begin_a_program("vde-settings"),
            Command::OpenATerminal => self.begin_a_program(""),
            Command::PickAColor => self.begin_a_program(THE_COLOR_PICKER),
            Command::OpenTheTaskManager => self.begin_a_program(THE_TASK_MANAGER),
            Command::ChooseWhatTheScreensShow => self.begin_a_program(THE_SECOND_SCREEN),
            Command::StrikeAButton { place } => self.strike_a_button(place),
            Command::TurnTheScreenKeyboard => self.begin_a_program(THE_SCREEN_KEYBOARD),
            Command::TurnTheScreenReader => self.asks_for_the_screen_reader(),
            Command::StepTheWindow { toward } => self.step_the_focused(toward),
            Command::SendTheWindow { toward } => self.send_the_focused(toward),

            Command::GoToTheDesk {
                place,
                takes_the_window,
            } => self.go_straight_to(place, takes_the_window),

            Command::StepTheDesk {
                is_backwards,
                takes_the_window,
            } => self.step_the_desk(is_backwards, takes_the_window),

            Command::SwitchWindows { is_backwards } => self.switch_windows(is_backwards),

            Command::SwitchWindowsOfTheProgram { is_backwards } => {
                self.switch_windows_of_the_program(is_backwards);
            }

            Command::StrideToward { edge } => self.stride(Stride::Toward(edge)),
            Command::CloseTheChosen => self.close_the_switched(),
            Command::TakeTheWindow => self.stop_switching(true),
            Command::KeepTheWindow => self.stop_switching(false),

            Command::Turn { .. }
            | Command::SwitchTo { .. }
            | Command::Leave
            | Command::BeginAProgram { .. }
            | Command::StrikeForAProgram { .. }
            | Command::HearThemAgain
            | Command::StopMacros
            | Command::SteerThePointer { .. }
            | Command::Enlarge
            | Command::Reduce
            | Command::ShowTheUsualSize
            | Command::PressByLetters => return false,
        }

        true
    }
}
