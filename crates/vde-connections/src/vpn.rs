use vde_status::{Aside, Pulse, Tunnel, TunnelAnswer};
use vde_toolkit::{Awaited, Tone};

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    pub told: &'static str,
    pub first: &'static str,
    pub then: &'static str,
    pub tone: Tone,
}

impl Standing {
    pub fn of(
        tunnel: &Tunnel,
        awaited: &Awaited,
        pulse: Option<&Pulse>,
        is_trusted_here: bool,
    ) -> Option<Self> {
        let is = |told, tone| {
            Some(Self {
                told,
                first: told,
                then: "",
                tone,
            })
        };
        let is_blocked = |told, first| {
            Some(Self {
                told,
                first,
                then: words::vpn_traffic_is_blocked(),
                tone: Tone::Warning,
            })
        };
        let is_on = awaited.is_on(tunnel.is_on());
        let blocks = tunnel.block.is_some();

        if awaited.failed().is_some() {
            return is(awaited.word_or_what_failed()?, Tone::Danger);
        }

        if awaited.is_working() || tunnel.is_opening {
            return match is_on || tunnel.is_opening {
                true if tunnel.waits_for_the_person => {
                    is(words::waiting_for_sign_in(), Tone::Faint)
                }

                true => is(words::connecting(), Tone::Faint),
                false => is(words::disconnecting(), Tone::Faint),
            };
        }

        if !is_on {
            return match tunnel.stands_aside() {
                Some(Aside::SigningIn) => is(words::vpn_aside_to_sign_in(), Tone::Warning),
                Some(Aside::Trusted) => is(words::vpn_aside_where_trusted(), Tone::Faint),

                None if tunnel.by_itself && is_trusted_here => {
                    is(words::vpn_aside_where_trusted(), Tone::Faint)
                }

                None => None,
            };
        }

        if !tunnel.is_open {
            return is_blocked(words::vpn_blocked(), words::vpn_not_connected());
        }

        match pulse.map(|pulse| pulse.answer) {
            None | Some(TunnelAnswer::Works) => is(words::connected(), Tone::Accent),
            Some(TunnelAnswer::Waits) => is(words::vpn_waits(), Tone::Faint),

            Some(TunnelAnswer::NeverAnswered) if blocks => {
                is_blocked(words::vpn_no_answer_and_blocked(), words::vpn_no_answer())
            }

            Some(TunnelAnswer::NeverAnswered) => is(words::vpn_no_answer(), Tone::Warning),

            Some(TunnelAnswer::StoppedAnswering) if blocks => {
                is_blocked(words::vpn_stopped_and_blocked(), words::vpn_stopped())
            }

            Some(TunnelAnswer::StoppedAnswering) => is(words::vpn_stopped(), Tone::Warning),
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_status::{Aside, Block, Pulse, Tunnel, TunnelAnswer};
    use vde_toolkit::{Awaited, Tone};

    use super::Standing;

    fn tunnel(is_open: bool) -> Tunnel {
        let mut tunnel = Tunnel::unknown("Office");

        tunnel.is_wireguard = true;
        tunnel.is_open = is_open;
        tunnel
    }

    fn told(tunnel: &Tunnel, answer: TunnelAnswer, is_trusted_here: bool) -> Option<&'static str> {
        let pulse = Pulse {
            answer,
            ..Pulse::default()
        };

        Standing::of(tunnel, &Awaited::default(), Some(&pulse), is_trusted_here)
            .map(|standing| standing.told)
    }

    #[test]
    fn a_tunnel_is_connected_only_once_its_server_answers() {
        let open = tunnel(true);

        for (answer, says) in [
            (TunnelAnswer::Waits, "Waiting for the server…"),
            (TunnelAnswer::Works, "Connected"),
            (TunnelAnswer::NeverAnswered, "No answer from the server"),
            (
                TunnelAnswer::StoppedAnswering,
                "The server stopped answering",
            ),
        ] {
            assert_eq!(told(&open, answer, false), Some(says));
        }

        assert_eq!(told(&tunnel(false), TunnelAnswer::Waits, false), None);
    }

    #[test]
    fn what_is_held_back_is_said_where_nothing_goes_through() {
        let mut blocking = tunnel(true);

        blocking.block = Some(Block::unknown(true, true));

        assert_eq!(
            told(&blocking, TunnelAnswer::StoppedAnswering, false),
            Some("The server stopped answering. Traffic is blocked.")
        );

        blocking.is_open = false;

        assert_eq!(
            told(&blocking, TunnelAnswer::Waits, false),
            Some("Not connected. Traffic is blocked.")
        );
    }

    #[test]
    fn why_a_tunnel_is_off_by_itself_is_told() {
        let mut by_itself = tunnel(false);

        by_itself.by_itself = true;

        assert_eq!(told(&by_itself, TunnelAnswer::Waits, false), None);
        assert_eq!(
            told(&by_itself, TunnelAnswer::Waits, true),
            Some("Off on this trusted network")
        );

        let mut block = Block::unknown(false, true);

        block.stands_aside = Some(Aside::SigningIn);
        by_itself.block = Some(block);

        assert_eq!(
            told(&by_itself, TunnelAnswer::Waits, false),
            Some("Paused for network sign-in")
        );
    }

    #[test]
    fn what_did_not_turn_on_is_told_before_anything_else() {
        let mut awaited = Awaited::default();

        awaited.begin(true, false);
        awaited.fail_now("no");

        let standing = Standing::of(&tunnel(false), &awaited, None, false).unwrap();

        assert_eq!(standing.tone, Tone::Danger);
    }
}
