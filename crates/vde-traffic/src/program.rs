use object::{
    Architecture, BinaryFormat, Endianness, RelocationEncoding, RelocationFlags, RelocationKind,
    SectionKind, SymbolFlags, SymbolKind, SymbolScope,
    write::{Object, Relocation, Result, SectionId, Symbol, SymbolSection},
};

pub const MAP: &str = "moved";
pub const INWARD: &str = "inward";
pub const OUTWARD: &str = "outward";

const RESULT: u8 = 0;
const FIRST: u8 = 1;
const SECOND: u8 = 2;
const THIRD: u8 = 3;
const FOURTH: u8 = 4;
const PACKET: u8 = 6;
const LENGTH: u8 = 8;
const STACK: u8 = 10;

const GROUP_AT: i16 = -16;
const SOCKET_AT: i16 = -8;
const NOTHING_AT: i16 = -32;

const STEP: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Helper {
    LooksUp = 1,
    PutsIn = 2,
    TellsTheSocket = 46,
    TellsTheGroup = 79,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    code: u8,
    to: u8,
    from: u8,
    offset: i16,
    number: i32,
}

#[derive(Debug)]
struct Jump {
    at: usize,
}

#[derive(Debug, Default)]
struct Written {
    steps: Vec<Step>,
    names_the_map: Vec<usize>,
}

impl Step {
    const fn of(code: u8, to: u8, from: u8, offset: i16, number: i32) -> Self {
        Self {
            code,
            to,
            from,
            offset,
            number,
        }
    }

    const fn sets(to: u8, number: i32) -> Self {
        Self::of(0xb7, to, 0, 0, number)
    }

    const fn copies(to: u8, from: u8) -> Self {
        Self::of(0xbf, to, from, 0, 0)
    }

    const fn adds(to: u8, number: i32) -> Self {
        Self::of(0x07, to, 0, 0, number)
    }

    const fn reads_32_bits(to: u8, from: u8, offset: i16) -> Self {
        Self::of(0x61, to, from, offset, 0)
    }

    const fn writes(to: u8, offset: i16, from: u8) -> Self {
        Self::of(0x7b, to, from, offset, 0)
    }

    const fn writes_nothing(to: u8, offset: i16) -> Self {
        Self::of(0x7a, to, 0, offset, 0)
    }

    const fn adds_at_once_with_others(to: u8, offset: i16, from: u8) -> Self {
        Self::of(0xdb, to, from, offset, 0)
    }

    const fn calls(helper: Helper) -> Self {
        Self::of(0x85, 0, 0, 0, helper as i32)
    }

    const fn goes_on_later_if_it_is(what: u8, number: i32) -> Self {
        Self::of(0x15, what, 0, 0, number)
    }

    const fn goes_on_later_unless_it_is(what: u8, number: i32) -> Self {
        Self::of(0x55, what, 0, 0, number)
    }

    const fn ends() -> Self {
        Self::of(0x95, 0, 0, 0, 0)
    }

    fn bytes(self) -> [u8; STEP as usize] {
        let registers = if cfg!(target_endian = "little") {
            self.to | self.from << 4
        } else {
            self.to << 4 | self.from
        };
        let [low, high] = self.offset.to_ne_bytes();
        let [one, two, three, four] = self.number.to_ne_bytes();

        [self.code, registers, low, high, one, two, three, four]
    }
}

impl Written {
    fn that_adds_the_length_at(place: i16) -> Self {
        const LENGTH_OF_A_PACKET: i16 = 0;
        const CARD_OF_A_PACKET: i16 = 40;
        const LOOPBACK: i32 = 1;
        const ONLY_IF_IT_IS_NEW: i32 = 1;
        const LETS_IT_THROUGH: i32 = 1;

        let mut all = Self::default();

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
        all.looks_it_up();

        let is_known = all.jumps(Step::goes_on_later_unless_it_is(RESULT, 0));

        all.does([
            Step::writes_nothing(STACK, NOTHING_AT),
            Step::writes_nothing(STACK, NOTHING_AT + 8),
        ]);
        all.points_at_the_entry();
        all.does([
            Step::copies(THIRD, STACK),
            Step::adds(THIRD, NOTHING_AT as i32),
            Step::sets(FOURTH, ONLY_IF_IT_IS_NEW),
            Step::calls(Helper::PutsIn),
        ]);
        all.looks_it_up();

        let has_no_room = all.jumps(Step::goes_on_later_if_it_is(RESULT, 0));

        all.lands(&is_known);
        all.does([Step::adds_at_once_with_others(RESULT, place, LENGTH)]);
        all.lands(&stays_here);
        all.lands(&has_no_room);
        all.does([Step::sets(RESULT, LETS_IT_THROUGH), Step::ends()]);
        all
    }

    fn does(&mut self, steps: impl IntoIterator<Item = Step>) {
        self.steps.extend(steps);
    }

    fn points_at_the_entry(&mut self) {
        const NAMES_A_MAP: u8 = 0x18;

        self.names_the_map.push(self.steps.len());
        self.does([
            Step::of(NAMES_A_MAP, FIRST, 0, 0, 0),
            Step::of(0, 0, 0, 0, 0),
            Step::copies(SECOND, STACK),
            Step::adds(SECOND, GROUP_AT as i32),
        ]);
    }

    fn looks_it_up(&mut self) {
        self.points_at_the_entry();
        self.does([Step::calls(Helper::LooksUp)]);
    }

    fn jumps(&mut self, step: Step) -> Jump {
        self.steps.push(step);
        Jump {
            at: self.steps.len() - 1,
        }
    }

    fn lands(&mut self, jump: &Jump) {
        self.steps[jump.at].offset = (self.steps.len() - jump.at - 1) as i16;
    }

    fn bytes(&self) -> Vec<u8> {
        self.steps.iter().flat_map(|step| step.bytes()).collect()
    }
}

pub fn object_that_counts() -> Result<Vec<u8>> {
    const LEAST_RECENTLY_USED_GIVES_WAY: u32 = 9;
    const TWO_NUMBERS: u32 = 16;
    const MOST_SOCKETS: u32 = 16_384;
    const LICENSE: &[u8] = b"GPL\0";

    let order = if cfg!(target_endian = "little") {
        Endianness::Little
    } else {
        Endianness::Big
    };
    let mut object = Object::new(BinaryFormat::Elf, Architecture::Bpf, order);

    let license = object.add_section(Vec::new(), b"license".to_vec(), SectionKind::Data);
    let maps = object.add_section(Vec::new(), b"maps".to_vec(), SectionKind::Data);
    let map: Vec<u8> = [
        LEAST_RECENTLY_USED_GIVES_WAY,
        TWO_NUMBERS,
        TWO_NUMBERS,
        MOST_SOCKETS,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_ne_bytes)
    .collect();

    object.append_section_data(license, LICENSE, 1);
    object.append_section_data(maps, &map, 4);

    let symbol = object.add_symbol(named(MAP, SymbolKind::Data, maps, map.len()));

    for (name, section, place) in [
        (INWARD, "cgroup_skb/ingress", 0),
        (OUTWARD, "cgroup_skb/egress", 8),
    ] {
        let written = Written::that_adds_the_length_at(place);
        let bytes = written.bytes();
        let section =
            object.add_section(Vec::new(), section.as_bytes().to_vec(), SectionKind::Text);

        object.append_section_data(section, &bytes, STEP);
        object.add_symbol(named(name, SymbolKind::Text, section, bytes.len()));

        for step in written.names_the_map {
            object.add_relocation(
                section,
                Relocation {
                    offset: step as u64 * STEP,
                    symbol,
                    addend: 0,
                    flags: RelocationFlags::Generic {
                        kind: RelocationKind::Absolute,
                        encoding: RelocationEncoding::Generic,
                        size: 64,
                    },
                },
            )?;
        }
    }

    object.write()
}

fn named(name: &str, kind: SymbolKind, section: SectionId, size: usize) -> Symbol {
    Symbol {
        name: name.as_bytes().to_vec(),
        value: 0,
        size: size as u64,
        kind,
        scope: SymbolScope::Dynamic,
        weak: false,
        section: SymbolSection::Section(section),
        flags: SymbolFlags::None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Step, Written, object_that_counts};

    #[test]
    fn every_jump_goes_forward_and_lands_within_the_program() {
        let written = Written::that_adds_the_length_at(8);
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
        assert_eq!(written.names_the_map.len(), 3);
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
