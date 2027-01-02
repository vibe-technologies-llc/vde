use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{administrator::Administrator, powers::Powers, words};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Offered {
    #[default]
    Everybody,
    OutsideSandboxes,
    Nobody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Needed,
    Harmless,
    Power,
}

#[derive(Clone, Copy, Debug)]
pub struct Protocol {
    pub interface: &'static str,
    name: fn() -> &'static str,
    about: fn() -> &'static str,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithoutEffect {
    Unknown,
    Needed,
}

#[derive(Debug, Default)]
pub struct Permitted {
    pub person: BTreeMap<String, Offered>,
    pub administrator: Administrator,
    pub powers: Powers,
}

const fn power(
    interface: &'static str,
    name: fn() -> &'static str,
    about: fn() -> &'static str,
) -> Protocol {
    Protocol {
        interface,
        name,
        about,
        kind: Kind::Power,
    }
}

const fn harmless(
    interface: &'static str,
    name: fn() -> &'static str,
    about: fn() -> &'static str,
) -> Protocol {
    Protocol {
        interface,
        name,
        about,
        kind: Kind::Harmless,
    }
}

const fn needed(
    interface: &'static str,
    name: fn() -> &'static str,
    about: fn() -> &'static str,
) -> Protocol {
    Protocol {
        interface,
        name,
        about,
        kind: Kind::Needed,
    }
}

pub const PROTOCOLS: [Protocol; 74] = [
    power(
        "ext_image_copy_capture_manager_v1",
        words::protocol_pictures_of_the_screen,
        words::protocol_pictures_of_the_screen_about,
    ),
    power(
        "zwlr_screencopy_manager_v1",
        words::protocol_pictures_the_older_way,
        words::protocol_pictures_the_older_way_about,
    ),
    power(
        "ext_output_image_capture_source_manager_v1",
        words::protocol_screens_captured,
        words::protocol_screens_captured_about,
    ),
    power(
        "ext_foreign_toplevel_image_capture_source_manager_v1",
        words::protocol_windows_captured,
        words::protocol_windows_captured_about,
    ),
    power(
        "ext_foreign_toplevel_list_v1",
        words::protocol_list_of_windows,
        words::protocol_list_of_windows_about,
    ),
    power(
        "ext_data_control_manager_v1",
        words::protocol_clipboard_any_time,
        words::protocol_clipboard_any_time_about,
    ),
    power(
        "zwlr_data_control_manager_v1",
        words::protocol_clipboard_the_older_way,
        words::protocol_clipboard_the_older_way_about,
    ),
    power(
        "zwlr_foreign_toplevel_manager_v1",
        words::protocol_control_of_windows,
        words::protocol_control_of_windows_about,
    ),
    power(
        "zwlr_virtual_pointer_manager_v1",
        words::protocol_steering_the_pointer,
        words::protocol_steering_the_pointer_about,
    ),
    power(
        "zwlr_layer_shell_v1",
        words::protocol_lying_over_the_desktop,
        words::protocol_lying_over_the_desktop_about,
    ),
    power(
        "ext_session_lock_manager_v1",
        words::protocol_locking_the_screen,
        words::protocol_locking_the_screen_about,
    ),
    power(
        "zwlr_output_manager_v1",
        words::protocol_arranging_the_screens,
        words::protocol_arranging_the_screens_about,
    ),
    power(
        "zwlr_output_power_manager_v1",
        words::protocol_darkening_the_screens,
        words::protocol_darkening_the_screens_about,
    ),
    power(
        "zwlr_gamma_control_manager_v1",
        words::protocol_colouring_the_screens,
        words::protocol_colouring_the_screens_about,
    ),
    power(
        "zwp_input_method_manager_v2",
        words::protocol_input_methods,
        words::protocol_input_methods_about,
    ),
    power(
        "zwp_virtual_keyboard_manager_v1",
        words::protocol_typing_into_programs,
        words::protocol_typing_into_programs_about,
    ),
    power(
        "ext_workspace_manager_v1",
        words::protocol_desktops_listed,
        words::protocol_desktops_listed_about,
    ),
    power(
        "wp_drm_lease_device_v1",
        words::protocol_headsets,
        words::protocol_headsets_about,
    ),
    harmless(
        "zwp_primary_selection_device_manager_v1",
        words::protocol_paste_by_middle_click,
        words::protocol_paste_by_middle_click_about,
    ),
    harmless(
        "zwp_keyboard_shortcuts_inhibit_manager_v1",
        words::protocol_keys_of_the_desktop,
        words::protocol_keys_of_the_desktop_about,
    ),
    harmless(
        "zwp_text_input_manager_v3",
        words::protocol_text_fields_for_input,
        words::protocol_text_fields_for_input_about,
    ),
    harmless(
        "zwp_pointer_constraints_v1",
        words::protocol_holding_the_pointer,
        words::protocol_holding_the_pointer_about,
    ),
    harmless(
        "zwp_relative_pointer_manager_v1",
        words::protocol_movement_of_the_mouse,
        words::protocol_movement_of_the_mouse_about,
    ),
    harmless(
        "wp_pointer_warp_v1",
        words::protocol_moving_the_pointer,
        words::protocol_moving_the_pointer_about,
    ),
    harmless(
        "zwp_pointer_gestures_v1",
        words::protocol_gestures_on_the_touchpad,
        words::protocol_gestures_on_the_touchpad_about,
    ),
    harmless(
        "zwp_tablet_manager_v2",
        words::protocol_drawing_tablets,
        words::protocol_drawing_tablets_about,
    ),
    harmless(
        "zwp_idle_inhibit_manager_v1",
        words::protocol_keeping_screens_lit,
        words::protocol_keeping_screens_lit_about,
    ),
    harmless(
        "ext_idle_notifier_v1",
        words::protocol_knowing_nobody_is_here,
        words::protocol_knowing_nobody_is_here_about,
    ),
    harmless(
        "xdg_activation_v1",
        words::protocol_coming_to_the_front,
        words::protocol_coming_to_the_front_about,
    ),
    harmless(
        "xdg_toplevel_icon_manager_v1",
        words::protocol_icons_of_windows,
        words::protocol_icons_of_windows_about,
    ),
    harmless(
        "xdg_system_bell_v1",
        words::protocol_the_bell,
        words::protocol_the_bell_about,
    ),
    harmless(
        "xdg_wm_dialog_v1",
        words::protocol_dialogs,
        words::protocol_dialogs_about,
    ),
    harmless(
        "xdg_session_manager_v1",
        words::protocol_windows_found_again,
        words::protocol_windows_found_again_about,
    ),
    harmless(
        "zxdg_exporter_v2",
        words::protocol_lending_a_window,
        words::protocol_lending_a_window_about,
    ),
    harmless(
        "zxdg_importer_v2",
        words::protocol_using_a_lent_window,
        words::protocol_using_a_lent_window_about,
    ),
    harmless(
        "xdg_toplevel_drag_manager_v1",
        words::protocol_tabs_dragged_into_windows,
        words::protocol_tabs_dragged_into_windows_about,
    ),
    harmless(
        "zxdg_decoration_manager_v1",
        words::protocol_title_bars_by_the_desktop,
        words::protocol_title_bars_by_the_desktop_about,
    ),
    harmless(
        "zxdg_output_manager_v1",
        words::protocol_places_of_the_screens,
        words::protocol_places_of_the_screens_about,
    ),
    harmless(
        "wp_cursor_shape_manager_v1",
        words::protocol_shapes_of_the_pointer,
        words::protocol_shapes_of_the_pointer_about,
    ),
    harmless(
        "wp_viewporter",
        words::protocol_scaled_pictures,
        words::protocol_scaled_pictures_about,
    ),
    harmless(
        "wp_fractional_scale_manager_v1",
        words::protocol_sharp_text_between_sizes,
        words::protocol_sharp_text_between_sizes_about,
    ),
    harmless(
        "wp_color_manager_v1",
        words::protocol_colours_and_hdr,
        words::protocol_colours_and_hdr_about,
    ),
    harmless(
        "wp_color_representation_manager_v1",
        words::protocol_how_colours_are_written,
        words::protocol_how_colours_are_written_about,
    ),
    harmless(
        "wp_presentation",
        words::protocol_when_a_picture_was_seen,
        words::protocol_when_a_picture_was_seen_about,
    ),
    harmless(
        "wp_fifo_manager_v1",
        words::protocol_waiting_for_the_screen,
        words::protocol_waiting_for_the_screen_about,
    ),
    harmless(
        "wp_commit_timing_manager_v1",
        words::protocol_pictures_at_a_time,
        words::protocol_pictures_at_a_time_about,
    ),
    harmless(
        "wp_content_type_manager_v1",
        words::protocol_what_a_window_shows,
        words::protocol_what_a_window_shows_about,
    ),
    harmless(
        "wp_alpha_modifier_v1",
        words::protocol_fading,
        words::protocol_fading_about,
    ),
    harmless(
        "ext_background_effect_manager_v1",
        words::protocol_blurring,
        words::protocol_blurring_about,
    ),
    harmless(
        "org_kde_kwin_blur_manager",
        words::protocol_blurring_of_kde,
        words::protocol_blurring_of_kde_about,
    ),
    harmless(
        "wp_tearing_control_manager_v1",
        words::protocol_tearing,
        words::protocol_tearing_about,
    ),
    harmless(
        "wp_single_pixel_buffer_manager_v1",
        words::protocol_areas_of_one_colour,
        words::protocol_areas_of_one_colour_about,
    ),
    harmless(
        "wp_linux_drm_syncobj_manager_v1",
        words::protocol_explicit_sync,
        words::protocol_explicit_sync_about,
    ),
    needed(
        "wl_compositor",
        words::protocol_surfaces,
        words::protocol_surfaces_about,
    ),
    needed(
        "wl_subcompositor",
        words::protocol_parts_of_surfaces,
        words::protocol_parts_of_surfaces_about,
    ),
    needed(
        "wl_shm",
        words::protocol_pictures_in_memory,
        words::protocol_pictures_in_memory_about,
    ),
    needed(
        "zwp_linux_dmabuf_v1",
        words::protocol_pictures_of_the_graphics_card,
        words::protocol_pictures_of_the_graphics_card_about,
    ),
    needed(
        "xdg_wm_base",
        words::protocol_windows_made,
        words::protocol_windows_made_about,
    ),
    needed(
        "wl_seat",
        words::protocol_keyboard_and_pointer,
        words::protocol_keyboard_and_pointer_about,
    ),
    needed(
        "wl_output",
        words::protocol_screens_there_are,
        words::protocol_screens_there_are_about,
    ),
    needed(
        "wl_data_device_manager",
        words::protocol_clipboard_and_drops,
        words::protocol_clipboard_and_drops_about,
    ),
    needed(
        "wp_security_context_manager_v1",
        words::protocol_sandboxes,
        words::protocol_sandboxes_about,
    ),
    needed(
        "vde_shell_v1",
        words::protocol_vdes_own_shell,
        words::protocol_vdes_own_shell_about,
    ),
    needed(
        "vde_lookout_v1",
        words::protocol_which_windows,
        words::protocol_which_windows_about,
    ),
    needed(
        "vde_asking_v1",
        words::protocol_questions,
        words::protocol_questions_about,
    ),
    needed(
        "vde_macros_v1",
        words::protocol_macros,
        words::protocol_macros_about,
    ),
    needed(
        "vde_hands_v1",
        words::protocol_hands,
        words::protocol_hands_about,
    ),
    needed(
        "vde_passes_v1",
        words::protocol_passes,
        words::protocol_passes_about,
    ),
    needed(
        "vde_film_frames_v1",
        words::protocol_frames_around_films,
        words::protocol_frames_around_films_about,
    ),
    needed(
        "vde_regions_v1",
        words::protocol_regions,
        words::protocol_regions_about,
    ),
    needed(
        "vde_film_colours_v1",
        words::protocol_colours_of_films,
        words::protocol_colours_of_films_about,
    ),
    needed(
        "vde_x11_v1",
        words::protocol_windows_of_x11_programs,
        words::protocol_windows_of_x11_programs_about,
    ),
    needed(
        "xwayland_shell_v1",
        words::protocol_pictures_of_x11_programs,
        words::protocol_pictures_of_x11_programs_about,
    ),
    harmless(
        "vde_window_actions_v1",
        words::protocol_window_actions,
        words::protocol_window_actions_about,
    ),
];

impl Protocol {
    pub fn named(interface: &str) -> Option<&'static Self> {
        PROTOCOLS
            .iter()
            .find(|protocol| protocol.interface == interface)
    }

    pub fn name(&self) -> &'static str {
        (self.name)()
    }

    pub fn about(&self) -> &'static str {
        (self.about)()
    }

    pub const fn usually_offered(&self) -> Offered {
        match self.kind {
            Kind::Power => Offered::OutsideSandboxes,
            Kind::Needed | Kind::Harmless => Offered::Everybody,
        }
    }

    pub const fn choices(&self) -> &'static [Offered] {
        match self.kind {
            Kind::Needed => &[],
            Kind::Harmless => &[
                Offered::Everybody,
                Offered::OutsideSandboxes,
                Offered::Nobody,
            ],
            Kind::Power => &[Offered::OutsideSandboxes, Offered::Nobody],
        }
    }
}

impl Permitted {
    pub fn offered(&self, protocol: &Protocol) -> Offered {
        let usual = protocol.usually_offered();

        if protocol.kind == Kind::Needed {
            return usual;
        }

        let wished = self
            .person
            .get(protocol.interface)
            .copied()
            .unwrap_or_default();

        usual.max(wished).max(self.administrator.offered(protocol))
    }
}

pub fn without_effect(
    rules: &BTreeMap<String, Offered>,
) -> impl Iterator<Item = (&str, WithoutEffect)> {
    rules.keys().filter_map(|interface| {
        let why = match Protocol::named(interface) {
            None => WithoutEffect::Unknown,
            Some(protocol) if protocol.kind == Kind::Needed => WithoutEffect::Needed,
            Some(_) => return None,
        };

        Some((interface.as_str(), why))
    })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{Kind, Offered, PROTOCOLS, Permitted, Protocol, WithoutEffect, without_effect};
    use crate::administrator::Administrator;

    fn rules(named: &[(&str, Offered)]) -> BTreeMap<String, Offered> {
        named
            .iter()
            .map(|(interface, offered)| ((*interface).to_owned(), *offered))
            .collect()
    }

    fn known(interface: &str) -> &'static Protocol {
        Protocol::named(interface).unwrap()
    }

    #[test]
    fn every_protocol_is_named_once_and_said_in_a_sentence() {
        let interfaces: BTreeSet<&str> = PROTOCOLS.iter().map(|known| known.interface).collect();
        let names: BTreeSet<&str> = PROTOCOLS.iter().map(Protocol::name).collect();

        assert_eq!(interfaces.len(), PROTOCOLS.len());
        assert_eq!(names.len(), PROTOCOLS.len());
        assert!(PROTOCOLS.iter().all(|known| known.about().ends_with('.')));
    }

    #[test]
    fn nothing_said_is_as_it_always_was_and_no_word_gives_a_sandbox_a_power() {
        let said = Permitted {
            person: rules(&[("zwlr_layer_shell_v1", Offered::Everybody)]),
            administrator: Administrator::Ruled(rules(&[(
                "ext_data_control_manager_v1",
                Offered::Everybody,
            )])),
            ..Permitted::default()
        };

        for protocol in PROTOCOLS {
            let usual = if protocol.kind == Kind::Power {
                Offered::OutsideSandboxes
            } else {
                Offered::Everybody
            };

            assert_eq!(Permitted::default().offered(&protocol), usual);
            assert_eq!(said.offered(&protocol), usual, "{}", protocol.interface);
        }
    }

    #[test]
    fn the_stricter_of_the_person_and_the_administrator_holds() {
        const FIFO: &str = "wp_fifo_manager_v1";

        let words = [
            Offered::Everybody,
            Offered::OutsideSandboxes,
            Offered::Nobody,
        ];

        for person in words {
            for administrator in words {
                let permitted = Permitted {
                    person: rules(&[(FIFO, person)]),
                    administrator: Administrator::Ruled(rules(&[(FIFO, administrator)])),
                    ..Permitted::default()
                };

                assert_eq!(
                    permitted.offered(known(FIFO)),
                    person.max(administrator),
                    "{person:?} and {administrator:?}"
                );
            }
        }
    }

    #[test]
    fn what_cannot_be_done_without_is_not_turned_off_and_said_to_be_named_for_nothing() {
        let named = rules(&[
            ("wl_compositor", Offered::Nobody),
            ("wp_security_context_manager_v1", Offered::Nobody),
            ("no_such_protocol_v1", Offered::Nobody),
            ("wp_fifo_manager_v1", Offered::Nobody),
        ]);
        let permitted = Permitted {
            person: named.clone(),
            administrator: Administrator::Ruled(named.clone()),
            ..Permitted::default()
        };

        for interface in ["wl_compositor", "wp_security_context_manager_v1"] {
            assert_eq!(permitted.offered(known(interface)), Offered::Everybody);
            assert!(known(interface).choices().is_empty());
        }

        assert_eq!(
            without_effect(&named).collect::<Vec<_>>(),
            [
                ("no_such_protocol_v1", WithoutEffect::Unknown),
                ("wl_compositor", WithoutEffect::Needed),
                ("wp_security_context_manager_v1", WithoutEffect::Needed),
            ]
        );
    }
}
