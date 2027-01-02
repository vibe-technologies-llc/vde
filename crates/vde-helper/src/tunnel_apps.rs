use std::{io, path::Path};

use vde_bpf::{
    Flags, SteeringConfig, all_pins_present, attach_and_pin_into, cleanup_other_pins,
    next_gen_name, unpin_all, update_pinned,
};
use vde_work::{
    SteerMode, TUNNEL_APPS_BPF_PIN_ROOT, TUNNEL_APPS_STATE_ROOT, TunnelAppsOutcome,
    TunnelAppsTrouble, ValidatedAction, cgroup_file_of, read_tunnel_apps_state,
    remove_tunnel_apps_state, serve_tunnel_apps, serve_tunnel_apps_access, tunnel_apps_pin_dir,
    verify_cgroup_still_present, write_tunnel_apps_state,
};

pub fn access() -> vde_work::Result<()> {
    serve_tunnel_apps_access(io::stdin(), io::stdout(), clear_for_person)
}

pub fn steered() -> vde_work::Result<()> {
    serve_tunnel_apps(io::stdin(), io::stdout(), |action| {
        let pin_root = Path::new(TUNNEL_APPS_BPF_PIN_ROOT);
        let state_root = Path::new(TUNNEL_APPS_STATE_ROOT);

        match action {
            ValidatedAction::Clear { person } => {
                clear_for_person(person)?;
                Ok(TunnelAppsOutcome::Cleared)
            }

            ValidatedAction::Apply(validated) => {
                let uid_dir = tunnel_apps_pin_dir(pin_root, validated.person);
                let config = SteeringConfig {
                    mark: validated.rule.mark,
                    flags: Flags {
                        rewrite_all_dns: validated.rule.mode == SteerMode::Only,
                        block_loopback_dns_v4: validated.rule.mode == SteerMode::Only
                            && validated.rule.target_v4.is_none(),
                        block_loopback_dns_v6: validated.rule.mode == SteerMode::Only
                            && validated.rule.target_v6.is_none(),
                    },
                    target_v4: validated.rule.target_v4,
                    target_v6: validated.rule.target_v6,
                    match_v4: validated.rule.match_v4.clone(),
                    match_v6: validated.rule.match_v6.clone(),
                };

                if let Some(existing) = read_tunnel_apps_state(state_root, validated.person)
                    && existing.inode == validated.cgroup_ino
                {
                    let existing_dir = uid_dir.join(&existing.generation);

                    if all_pins_present(&existing_dir)
                        && update_pinned(&existing_dir, &config).is_ok()
                    {
                        if let Err(trouble) = verify_cgroup_still_present(&validated) {
                            let _ = clear_for_person(validated.person);

                            return Err(trouble);
                        }

                        if let Err(trouble) =
                            write_tunnel_apps_state(state_root, &validated, &existing.generation)
                        {
                            let _ = clear_for_person(validated.person);

                            return Err(trouble);
                        }

                        return Ok(TunnelAppsOutcome::Applied {
                            cgroup_ino: validated.cgroup_ino,
                        });
                    }
                }

                let gen_name = next_gen_name(&uid_dir);
                let gen_dir = uid_dir.join(&gen_name);
                let cgroup_file = cgroup_file_of(&validated.cgroup_fd);

                attach_and_pin_into(&cgroup_file, &gen_dir, &config).map_err(|why| {
                    eprintln!("vde-helper: tunnel apps could not be attached: {why:?}");
                    TunnelAppsTrouble::KernelRefused
                })?;

                if let Err(trouble) = verify_cgroup_still_present(&validated) {
                    let _ = unpin_all(&gen_dir);

                    return Err(trouble);
                }

                if let Err(trouble) = write_tunnel_apps_state(state_root, &validated, &gen_name) {
                    let _ = unpin_all(&gen_dir);

                    return Err(trouble);
                }

                if let Err(why) = cleanup_other_pins(&uid_dir, &gen_name) {
                    eprintln!("vde-helper: old tunnel app pins could not be cleaned: {why:?}");
                }

                Ok(TunnelAppsOutcome::Applied {
                    cgroup_ino: validated.cgroup_ino,
                })
            }
        }
    })
}

fn clear_for_person(person: u32) -> Result<(), TunnelAppsTrouble> {
    let pin_root = Path::new(TUNNEL_APPS_BPF_PIN_ROOT);
    let state_root = Path::new(TUNNEL_APPS_STATE_ROOT);
    let uid_dir = tunnel_apps_pin_dir(pin_root, person);

    unpin_all(&uid_dir).map_err(|why| {
        eprintln!("vde-helper: tunnel apps could not be unpinned: {why:?}");
        TunnelAppsTrouble::KernelRefused
    })?;
    remove_tunnel_apps_state(state_root, person)
}
