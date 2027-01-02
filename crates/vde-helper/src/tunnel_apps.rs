use std::{io, path::Path};

use vde_bpf::{Flags, SteeringConfig, attach_and_pin, unpin_all};
use vde_work::{
    SteerMode, TUNNEL_APPS_BPF_PIN_ROOT, TUNNEL_APPS_STATE_ROOT, TunnelAppsOutcome,
    TunnelAppsTrouble, ValidatedAction, cgroup_file_of, remove_tunnel_apps_state,
    serve_tunnel_apps, tunnel_apps_pin_dir, verify_cgroup_still_present, write_tunnel_apps_state,
};

pub fn steered() -> vde_work::Result<()> {
    serve_tunnel_apps(io::stdin(), io::stdout(), |action| {
        let pin_root = Path::new(TUNNEL_APPS_BPF_PIN_ROOT);
        let state_root = Path::new(TUNNEL_APPS_STATE_ROOT);

        match action {
            ValidatedAction::Clear { person } => {
                let pin_dir = tunnel_apps_pin_dir(pin_root, person);

                unpin_all(&pin_dir).map_err(|why| {
                    eprintln!("vde-helper: tunnel apps could not be unpinned: {why:?}");
                    TunnelAppsTrouble::KernelRefused
                })?;
                remove_tunnel_apps_state(state_root, person)?;
                Ok(TunnelAppsOutcome::Cleared)
            }

            ValidatedAction::Apply(validated) => {
                let pin_dir = tunnel_apps_pin_dir(pin_root, validated.person);
                let config = SteeringConfig {
                    mark: validated.rule.mark,
                    flags: Flags {
                        rewrite_all_dns: validated.rule.mode == SteerMode::Only,
                        block_loopback_dns: validated.rule.mode == SteerMode::Only
                            && validated.rule.target_v4.is_none(),
                    },
                    target_v4: validated.rule.target_v4,
                    target_v6: validated.rule.target_v6,
                    match_v4: validated.rule.match_v4.clone(),
                    match_v6: validated.rule.match_v6.clone(),
                };
                let cgroup_file = cgroup_file_of(&validated.cgroup_fd);

                attach_and_pin(&cgroup_file, &pin_dir, &config).map_err(|why| {
                    eprintln!("vde-helper: tunnel apps could not be attached: {why:?}");
                    TunnelAppsTrouble::KernelRefused
                })?;

                if let Err(trouble) = verify_cgroup_still_present(&validated) {
                    let _ = unpin_all(&pin_dir);
                    let _ = remove_tunnel_apps_state(state_root, validated.person);

                    return Err(trouble);
                }

                if let Err(trouble) = write_tunnel_apps_state(state_root, &validated) {
                    let _ = unpin_all(&pin_dir);

                    return Err(trouble);
                }

                Ok(TunnelAppsOutcome::Applied {
                    cgroup_ino: validated.cgroup_ino,
                })
            }
        }
    })
}
