use crate::edid::BLOCK;

pub(crate) const USUAL_BITS: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cable {
    DisplayPort,
    Hdmi,
    Dvi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bits {
    in_the_first_block: Option<u8>,
    over_hdmi: Option<u8>,
    is_written_for: Option<Cable>,
}

impl Bits {
    pub(crate) fn said_in(base: &[u8; BLOCK], over_hdmi: Option<u8>) -> Self {
        const VERSION: usize = 18;
        const REVISION: usize = 19;
        const INPUT: usize = 20;
        const FIRST_TO_SAY: u8 = 4;
        const IS_DIGITAL: u8 = 0x80;

        let input = base[INPUT];
        let says = (base[VERSION], input & IS_DIGITAL) == (1, IS_DIGITAL)
            && base[REVISION] >= FIRST_TO_SAY;

        let said = says.then_some(input);

        Self {
            in_the_first_block: said.and_then(bits_in),
            is_written_for: said.and_then(cable_in),
            over_hdmi,
        }
    }

    pub fn over(self, cable: Cable) -> u8 {
        let is_hdmi_behind_an_adapter = match self.is_written_for {
            Some(written_for) => written_for == Cable::Hdmi,
            None => self.over_hdmi.is_some(),
        };

        let cable = match cable {
            Cable::DisplayPort if is_hdmi_behind_an_adapter => Cable::Hdmi,
            cable => cable,
        };

        match cable {
            Cable::DisplayPort => self.in_the_first_block.unwrap_or(USUAL_BITS),

            Cable::Hdmi => {
                let deep = self.over_hdmi.unwrap_or(USUAL_BITS);

                self.in_the_first_block.map_or(deep, |bits| bits.min(deep))
            }

            Cable::Dvi => USUAL_BITS,
        }
    }
}

const fn bits_in(input: u8) -> Option<u8> {
    match input >> 4 & 0b111 {
        0 | 7 => None,
        steps => Some(4 + 2 * steps),
    }
}

const fn cable_in(input: u8) -> Option<Cable> {
    match input & 0b1111 {
        1 => Some(Cable::Dvi),
        2 | 3 => Some(Cable::Hdmi),
        5 => Some(Cable::DisplayPort),
        _ => None,
    }
}
