use object::write::Result;
use vde_bpf::asm::{
    EIGHTH, FIRST, FOURTH, Helper, MAP_LRU_HASH, MapSpec, ProgramSpec, RESULT, SECOND, SIXTH,
    STACK, Step, THIRD, Written, build_elf,
};

pub const MAP: &str = "moved";
pub const INWARD: &str = "inward";
pub const OUTWARD: &str = "outward";

const PACKET: u8 = SIXTH;
const LENGTH: u8 = EIGHTH;

const GROUP_AT: i16 = -16;
const SOCKET_AT: i16 = -8;
const NOTHING_AT: i16 = -32;

fn that_adds_the_length_at(place: i16) -> Written {
    const LENGTH_OF_A_PACKET: i16 = 0;
    const CARD_OF_A_PACKET: i16 = 40;
    const LOOPBACK: i32 = 1;
    const ONLY_IF_IT_IS_NEW: i32 = 1;
    const LETS_IT_THROUGH: i32 = 1;

    let mut all = Written::default();

    all.does([
        Step::copies(PACKET, FIRST),
        Step::reads_32_bits(FIRST, PACKET, CARD_OF_A_PACKET),
    ]);

    let stays_here = all.jumps(Step::goes_on_later_if_it_is(FIRST, LOOPBACK));

    all.does([
        Step::reads_32_bits(LENGTH, PACKET, LENGTH_OF_A_PACKET),
        Step::copies(FIRST, PACKET),
        Step::calls(Helper::TellsTheGroup),
        Step::writes(STACK, GROUP_AT, RESULT),
        Step::copies(FIRST, PACKET),
        Step::calls(Helper::TellsTheSocket),
        Step::writes(STACK, SOCKET_AT, RESULT),
    ]);
    looks_it_up(&mut all);

    let is_known = all.jumps(Step::goes_on_later_unless_it_is(RESULT, 0));

    all.does([
        Step::writes_nothing(STACK, NOTHING_AT),
        Step::writes_nothing(STACK, NOTHING_AT + 8),
    ]);
    points_at_the_entry(&mut all);
    all.does([
        Step::copies(THIRD, STACK),
        Step::adds(THIRD, i32::from(NOTHING_AT)),
        Step::sets(FOURTH, ONLY_IF_IT_IS_NEW),
        Step::calls(Helper::PutsIn),
    ]);
    looks_it_up(&mut all);

    let has_no_room = all.jumps(Step::goes_on_later_if_it_is(RESULT, 0));

    all.lands(&is_known);
    all.does([Step::adds_at_once_with_others(RESULT, place, LENGTH)]);
    all.lands(&stays_here);
    all.lands(&has_no_room);
    all.does([Step::sets(RESULT, LETS_IT_THROUGH), Step::ends()]);
    all
}

fn points_at_the_entry(all: &mut Written) {
    all.loads_map(FIRST, MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(GROUP_AT)),
    ]);
}

fn looks_it_up(all: &mut Written) {
    points_at_the_entry(all);
    all.does([Step::calls(Helper::LooksUp)]);
}

pub fn object_that_counts() -> Result<Vec<u8>> {
    const TWO_NUMBERS: u32 = 16;
    const MOST_SOCKETS: u32 = 16_384;

    let maps = [MapSpec {
        name: MAP,
        kind: MAP_LRU_HASH,
        key_size: TWO_NUMBERS,
        value_size: TWO_NUMBERS,
        max_entries: MOST_SOCKETS,
        flags: 0,
    }];
    let programs = [
        ProgramSpec {
            name: INWARD,
            section: "cgroup_skb/ingress",
            written: that_adds_the_length_at(0),
        },
        ProgramSpec {
            name: OUTWARD,
            section: "cgroup_skb/egress",
            written: that_adds_the_length_at(8),
        },
    ];

    build_elf(&maps, &programs)
}

#[cfg(test)]
mod tests {
    use vde_bpf::asm::Step;

    use super::{object_that_counts, that_adds_the_length_at};

    #[test]
    fn every_jump_goes_forward_and_lands_within_the_program() {
        let written = that_adds_the_length_at(8);
        let jumps: Vec<usize> = written
            .steps
            .iter()
            .enumerate()
            .filter(|(_, step)| [0x15, 0x55].contains(&step.code))
            .map(|(at, step)| at + 1 + usize::try_from(step.offset).unwrap())
            .collect();
        let last = written.steps.len() - 2;

        assert_eq!(written.steps.last(), Some(&Step::ends()));
        assert_eq!(jumps, [last, last - 1, last]);
        assert_eq!(written.map_refs.len(), 3);
    }

    #[test]
    fn what_is_given_to_the_kernel_is_an_object_of_its_own_kind() {
        const MACHINE_AT: usize = 18;
        const BPF: u16 = 247;

        let object = object_that_counts().unwrap();

        assert!(object.starts_with(b"\x7fELF"));
        assert_eq!(
            object[MACHINE_AT..MACHINE_AT + 2],
            BPF.to_ne_bytes(),
            "{object:?}"
        );
    }
}
