use object::{
    Architecture, BinaryFormat, Endianness, RelocationEncoding, RelocationFlags, RelocationKind,
    SectionKind, SymbolFlags, SymbolKind, SymbolScope,
    write::{Object, Relocation, Result, SectionId, Symbol, SymbolId, SymbolSection},
};

pub const RESULT: u8 = 0;
pub const FIRST: u8 = 1;
pub const SECOND: u8 = 2;
pub const THIRD: u8 = 3;
pub const FOURTH: u8 = 4;
pub const FIFTH: u8 = 5;
pub const SIXTH: u8 = 6;
pub const SEVENTH: u8 = 7;
pub const EIGHTH: u8 = 8;
pub const NINTH: u8 = 9;
pub const STACK: u8 = 10;

pub const STEP: u64 = 8;
pub const MAP_ARRAY: u32 = 2;
pub const MAP_LRU_HASH: u32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Helper {
    LooksUp = 1,
    PutsIn = 2,
    TellsTheSocket = 46,
    TellsTheGroup = 79,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub code: u8,
    pub to: u8,
    pub from: u8,
    pub offset: i16,
    pub number: i32,
}

#[derive(Debug)]
pub struct Jump {
    at: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapSpec {
    pub name: &'static str,
    pub kind: u32,
    pub key_size: u32,
    pub value_size: u32,
    pub max_entries: u32,
    pub flags: u32,
}

#[derive(Debug, Default)]
pub struct Written {
    pub steps: Vec<Step>,
    pub map_refs: Vec<(usize, &'static str)>,
}

impl Step {
    pub const fn of(code: u8, to: u8, from: u8, offset: i16, number: i32) -> Self {
        Self {
            code,
            to,
            from,
            offset,
            number,
        }
    }

    pub const fn sets(to: u8, number: i32) -> Self {
        Self::of(0xb7, to, 0, 0, number)
    }

    pub const fn sets_32(to: u8, number: u32) -> Self {
        Self::of(0xb4, to, 0, 0, number.cast_signed())
    }

    pub const fn copies(to: u8, from: u8) -> Self {
        Self::of(0xbf, to, from, 0, 0)
    }

    pub const fn adds(to: u8, number: i32) -> Self {
        Self::of(0x07, to, 0, 0, number)
    }

    pub const fn masks(to: u8, number: i32) -> Self {
        Self::of(0x57, to, 0, 0, number)
    }

    pub const fn masks_reg(to: u8, from: u8) -> Self {
        Self::of(0x5f, to, from, 0, 0)
    }

    pub const fn reads_32_bits(to: u8, from: u8, offset: i16) -> Self {
        Self::of(0x61, to, from, offset, 0)
    }

    pub const fn writes_32_bits(to: u8, offset: i16, from: u8) -> Self {
        Self::of(0x63, to, from, offset, 0)
    }

    pub const fn writes_32_bits_imm(to: u8, offset: i16, number: i32) -> Self {
        Self::of(0x62, to, 0, offset, number)
    }

    pub const fn writes(to: u8, offset: i16, from: u8) -> Self {
        Self::of(0x7b, to, from, offset, 0)
    }

    pub const fn writes_nothing(to: u8, offset: i16) -> Self {
        Self::of(0x7a, to, 0, offset, 0)
    }

    pub const fn adds_at_once_with_others(to: u8, offset: i16, from: u8) -> Self {
        Self::of(0xdb, to, from, offset, 0)
    }

    pub const fn calls(helper: Helper) -> Self {
        Self::of(0x85, 0, 0, 0, helper as i32)
    }

    pub const fn goes_on_later() -> Self {
        Self::of(0x05, 0, 0, 0, 0)
    }

    pub const fn goes_on_later_if_it_is(what: u8, number: i32) -> Self {
        Self::of(0x15, what, 0, 0, number)
    }

    pub const fn goes_on_later_unless_it_is(what: u8, number: i32) -> Self {
        Self::of(0x55, what, 0, 0, number)
    }

    pub const fn goes_on_later_if_same(left: u8, right: u8) -> Self {
        Self::of(0x1d, left, right, 0, 0)
    }

    pub const fn goes_on_later_unless_same(left: u8, right: u8) -> Self {
        Self::of(0x5d, left, right, 0, 0)
    }

    pub const fn goes_on_later_if_at_most(what: u8, number: i32) -> Self {
        Self::of(0xb5, what, 0, 0, number)
    }

    pub const fn ends() -> Self {
        Self::of(0x95, 0, 0, 0, 0)
    }

    pub fn bytes(self) -> [u8; STEP as usize] {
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
    pub fn does(&mut self, steps: impl IntoIterator<Item = Step>) {
        self.steps.extend(steps);
    }

    pub fn loads_map(&mut self, to: u8, map: &'static str) {
        const NAMES_A_MAP: u8 = 0x18;

        self.map_refs.push((self.steps.len(), map));
        self.does([Step::of(NAMES_A_MAP, to, 0, 0, 0), Step::of(0, 0, 0, 0, 0)]);
    }

    pub fn jumps(&mut self, step: Step) -> Jump {
        self.steps.push(step);
        Jump {
            at: self.steps.len() - 1,
        }
    }

    pub fn lands(&mut self, jump: &Jump) {
        let distance = self.steps.len() - jump.at - 1;

        self.steps[jump.at].offset = i16::try_from(distance).expect("jump distance fits i16");
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.steps.iter().flat_map(|step| step.bytes()).collect()
    }
}

pub struct ProgramSpec<'a> {
    pub name: &'a str,
    pub section: &'a str,
    pub written: Written,
}

pub fn build_elf(maps: &[MapSpec], programs: &[ProgramSpec<'_>]) -> Result<Vec<u8>> {
    const LICENSE: &[u8] = b"GPL\0";
    const MAP_DEF_SIZE: u64 = 20;

    let order = if cfg!(target_endian = "little") {
        Endianness::Little
    } else {
        Endianness::Big
    };
    let mut object = Object::new(BinaryFormat::Elf, Architecture::Bpf, order);

    let license = object.add_section(Vec::new(), b"license".to_vec(), SectionKind::Data);

    object.append_section_data(license, LICENSE, 1);

    let maps_section = object.add_section(Vec::new(), b"maps".to_vec(), SectionKind::Data);
    let mut map_symbols: Vec<(&'static str, SymbolId)> = Vec::with_capacity(maps.len());

    for (index, spec) in maps.iter().enumerate() {
        let raw: Vec<u8> = [
            spec.kind,
            spec.key_size,
            spec.value_size,
            spec.max_entries,
            spec.flags,
        ]
        .into_iter()
        .flat_map(u32::to_ne_bytes)
        .collect();

        object.append_section_data(maps_section, &raw, 4);

        let symbol = object.add_symbol(named(
            spec.name,
            SymbolKind::Data,
            maps_section,
            index as u64 * MAP_DEF_SIZE,
            MAP_DEF_SIZE,
        ));

        map_symbols.push((spec.name, symbol));
    }

    for program in programs {
        let bytes = program.written.bytes();
        let section = object.add_section(
            Vec::new(),
            program.section.as_bytes().to_vec(),
            SectionKind::Text,
        );

        object.append_section_data(section, &bytes, STEP);
        object.add_symbol(named(
            program.name,
            SymbolKind::Text,
            section,
            0,
            bytes.len() as u64,
        ));

        for &(step, map_name) in &program.written.map_refs {
            let symbol = map_symbols
                .iter()
                .find(|(name, _)| *name == map_name)
                .map(|(_, id)| *id)
                .expect("referenced map exists");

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

fn named(name: &str, kind: SymbolKind, section: SectionId, value: u64, size: u64) -> Symbol {
    Symbol {
        name: name.as_bytes().to_vec(),
        value,
        size,
        kind,
        scope: SymbolScope::Dynamic,
        weak: false,
        section: SymbolSection::Section(section),
        flags: SymbolFlags::None,
    }
}
