use crate::{
    bits::Bits,
    cta, displayid,
    error::{Error, Result},
};

pub(crate) const BLOCK: usize = 128;

const HEADER: [u8; 8] = [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00];
const GAMMA: usize = 23;
const GAMMA_UNSAID: u8 = 0xff;
const CHROMATICITY: usize = 25;
const DESCRIPTORS: [usize; 4] = [54, 72, 90, 108];
const DESCRIPTOR: usize = 18;
const NAME: u8 = 0xfc;
const RANGES: u8 = 0xfd;
const CTA_EXTENSION: u8 = 0x02;
const DISPLAYID_EXTENSION: u8 = 0x70;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refreshes {
    pub least: u16,
    pub most: Option<u16>,
}

impl Refreshes {
    pub(crate) fn between(least: u16, most: u16) -> Option<Self> {
        (least > 0 && least < most).then_some(Self {
            least,
            most: Some(most),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrLight {
    pub takes_pq: bool,
    pub most_nits: Option<f64>,
    pub average_nits: Option<f64>,
    pub least_nits: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edid {
    pub name: Option<String>,
    pub gamma: Option<f64>,
    pub red_green_blue_white: [(f64, f64); 4],
    pub refreshes: Option<Refreshes>,
    pub hdr: Option<HdrLight>,
    pub bits: Bits,
}

impl Edid {
    pub fn parsed(bytes: &[u8]) -> Result<Self> {
        let (blocks, rest) = bytes.as_chunks::<BLOCK>();

        let Some((base, extensions)) = blocks.split_first().filter(|_| rest.is_empty()) else {
            return Err(Error::Length {
                length: bytes.len(),
            });
        };

        if !base.starts_with(&HEADER) {
            return Err(Error::Header);
        }

        if !adds_up(base) {
            return Err(Error::Checksum);
        }

        let mut extension = cta::Parsed::default();
        let mut in_displayid = cta::Parsed::default();
        let mut adaptive_sync = None;
        let mut limits = None;

        for block in extensions.iter().filter(|block| adds_up(block.as_slice())) {
            match block[0] {
                CTA_EXTENSION => extension = extension.or(cta::parsed(block)),

                DISPLAYID_EXTENSION => {
                    let found = displayid::parsed(block);

                    adaptive_sync = adaptive_sync.or(found.adaptive_sync);
                    limits = limits.or(found.limits);
                    in_displayid = in_displayid.or(found.cta);
                }

                _ => {}
            }
        }

        let cta::Parsed {
            hdr,
            amd,
            hdmi_forum,
            hdmi_bits,
        } = extension.or(in_displayid);

        let refreshes = described(base, RANGES)
            .and_then(refreshes_in)
            .or(amd)
            .or(hdmi_forum)
            .or(adaptive_sync)
            .or(limits);

        Ok(Self {
            name: described(base, NAME).map(name_in),
            gamma: gamma_in(base[GAMMA]),
            red_green_blue_white: chromaticities_in(base),
            refreshes,
            hdr,
            bits: Bits::said_in(base, hdmi_bits),
        })
    }
}

pub(crate) fn adds_up(bytes: &[u8]) -> bool {
    bytes.iter().copied().fold(0, u8::wrapping_add) == 0
}

fn gamma_in(stored: u8) -> Option<f64> {
    (stored != GAMMA_UNSAID).then(|| (f64::from(stored) + 100.0) / 100.0)
}

fn chromaticities_in(base: &[u8; BLOCK]) -> [(f64, f64); 4] {
    const HIGH_PARTS: usize = CHROMATICITY + 2;

    let low_parts = u16::from_be_bytes([base[CHROMATICITY], base[CHROMATICITY + 1]]);
    let coordinate = |index: usize| {
        let low = low_parts >> (14 - 2 * index) & 0b11;
        let high = u16::from(base[HIGH_PARTS + index]) << 2;

        f64::from(high | low) / 1024.0
    };

    [0, 2, 4, 6].map(|index| (coordinate(index), coordinate(index + 1)))
}

fn described(base: &[u8; BLOCK], tag: u8) -> Option<&[u8]> {
    DESCRIPTORS
        .into_iter()
        .map(|at| &base[at..at + DESCRIPTOR])
        .find(|descriptor| descriptor[..4] == [0, 0, 0, tag])
}

fn name_in(descriptor: &[u8]) -> String {
    const TEXT: usize = 5;
    const END: u8 = b'\n';

    let text: Vec<u8> = descriptor[TEXT..]
        .iter()
        .copied()
        .take_while(|letter| *letter != END)
        .collect();

    String::from_utf8_lossy(&text).trim_end().to_owned()
}

fn refreshes_in(descriptor: &[u8]) -> Option<Refreshes> {
    const OFFSET: u16 = 255;
    const MOST_IS_OFFSET: u8 = 0b10;
    const BOTH_ARE_OFFSET: u8 = 0b11;

    let offsets = descriptor[4] & BOTH_ARE_OFFSET;
    let offset_if = |is_offset: bool| if is_offset { OFFSET } else { 0 };

    let least = u16::from(descriptor[5]) + offset_if(offsets == BOTH_ARE_OFFSET);
    let most = u16::from(descriptor[6]) + offset_if(offsets & MOST_IS_OFFSET != 0);

    (least > 0 && least <= most).then_some(Refreshes {
        least,
        most: Some(most),
    })
}

#[cfg(test)]
mod tests {
    use super::{BLOCK, Edid, HEADER, HdrLight, Refreshes};
    use crate::{Cable, Error};

    const SRGB_CHROMATICITIES: [u8; 10] =
        [0xee, 0x91, 0xa3, 0x54, 0x4c, 0x99, 0x26, 0x0f, 0x50, 0x54];

    fn summed(mut block: [u8; BLOCK]) -> [u8; BLOCK] {
        let sum = block[..BLOCK - 1].iter().copied().fold(0, u8::wrapping_add);

        block[BLOCK - 1] = sum.wrapping_neg();
        block
    }

    fn section_summed(mut block: [u8; BLOCK]) -> [u8; BLOCK] {
        let checksum_at = 5 + usize::from(block[2]);

        if block[0] == 0x70 && checksum_at < BLOCK - 1 {
            let sum = block[1..checksum_at]
                .iter()
                .copied()
                .fold(0, u8::wrapping_add);

            block[checksum_at] = sum.wrapping_neg();
        }

        summed(block)
    }

    fn base_without_range() -> [u8; BLOCK] {
        let mut block = [0; BLOCK];

        block[..8].copy_from_slice(&HEADER);
        block[23] = 120;
        block[25..35].copy_from_slice(&SRGB_CHROMATICITIES);
        block[72..82].copy_from_slice(b"\0\0\0\xfc\0Test\n");

        summed(block)
    }

    fn base() -> [u8; BLOCK] {
        let mut block = base_without_range();

        block[54..61].copy_from_slice(&[0, 0, 0, 0xfd, 0b10, 48, 25]);
        block[126] = 1;

        summed(block)
    }

    fn cta_block(data_blocks: &[&[u8]]) -> [u8; BLOCK] {
        let mut block = [0; BLOCK];
        let mut at = 4;

        for data_block in data_blocks {
            block[at..at + data_block.len()].copy_from_slice(data_block);
            at += data_block.len();
        }

        block[..3].copy_from_slice(&[0x02, 3, u8::try_from(at).unwrap()]);
        summed(block)
    }

    fn cta_data_block(tag: u8, data: &[u8]) -> Vec<u8> {
        let mut block = Vec::with_capacity(1 + data.len());

        block.push((tag << 5) | u8::try_from(data.len()).unwrap());
        block.extend_from_slice(data);
        block
    }

    fn hdmi_forum_vsdb(vrr_min: u8, vrr_max: u16) -> Vec<u8> {
        let high = u8::try_from((vrr_max >> 8) & 0b11).unwrap();
        let low = u8::try_from(vrr_max & 0xff).unwrap();

        cta_data_block(
            3,
            &[
                0xd8,
                0x5d,
                0xc4,
                1,
                120,
                0x80,
                0x00,
                0x00,
                (high << 6) | (vrr_min & 0x3f),
                low,
            ],
        )
    }

    fn hdmi_forum_scdb(vrr_min: u8, vrr_max: u16) -> Vec<u8> {
        let high = u8::try_from((vrr_max >> 8) & 0b11).unwrap();
        let low = u8::try_from(vrr_max & 0xff).unwrap();

        cta_data_block(
            7,
            &[
                0x79,
                0x00,
                0x00,
                1,
                120,
                0x80,
                0x00,
                0x00,
                (high << 6) | (vrr_min & 0x3f),
                low,
            ],
        )
    }

    fn amd_vsdb_v1(least: u8, most: u8) -> Vec<u8> {
        cta_data_block(3, &[0x1a, 0x00, 0x00, 1, 1, least, most, 0])
    }

    fn amd_vsdb_v3(least: u8, most: u16) -> Vec<u8> {
        let low = u8::try_from(most & 0xff).unwrap();
        let high = u8::try_from((most >> 8) & 0b11).unwrap();
        let extra = u8::try_from((most >> 10) & 0b11).unwrap();

        let mut data = vec![
            0x1a, 0x00, 0x00, 3, 1, least, 255, 0, 0, 0, 0, 0, 0, low, high,
        ];

        if extra != 0 {
            data.extend_from_slice(&[0, 0, 0, 0, 0, extra]);
        }

        cta_data_block(3, &data)
    }

    fn displayid_block(version: u8, data_blocks: &[&[u8]]) -> [u8; BLOCK] {
        let mut block = [0; BLOCK];
        let mut at = 5;

        for data_block in data_blocks {
            block[at..at + data_block.len()].copy_from_slice(data_block);
            at += data_block.len();
        }

        let payload_length = at - 5;

        block[0] = 0x70;
        block[1] = version;
        block[2] = u8::try_from(payload_length).unwrap();
        block[3] = 0x03;
        block[4] = 0x00;

        let section_sum = block[1..at].iter().copied().fold(0, u8::wrapping_add);

        block[at] = section_sum.wrapping_neg();
        summed(block)
    }

    fn adaptive_sync_block(extra_bytes: u8, least: u8, most: u16) -> Vec<u8> {
        let stored_most = most - 1;
        let low = u8::try_from(stored_most & 0xff).unwrap();
        let high = u8::try_from((stored_most >> 8) & 0b11).unwrap();
        let descriptor_size = 6 + usize::from(extra_bytes);
        let mut block = vec![
            0x2b,
            extra_bytes << 4,
            u8::try_from(descriptor_size).unwrap(),
        ];

        block.extend_from_slice(&[0x01, 0x00, least, low, high, 0x00]);
        block.resize(3 + descriptor_size, 0);
        block
    }

    fn displayid_v1_range_block(least: u8, most: u8) -> Vec<u8> {
        let mut block = vec![0x09, 0x00, 15];

        block.extend_from_slice(&[0; 10]);
        block.push(least);
        block.push(most);
        block.extend_from_slice(&[0; 3]);
        block
    }

    fn displayid_v2_range_block(revision: u8, least: u8, most: u16) -> Vec<u8> {
        let low = u8::try_from(most & 0xff).unwrap();
        let high = u8::try_from((most >> 8) & 0b11).unwrap();
        let mut block = vec![0x25, revision, 9];

        block.extend_from_slice(&[0; 6]);
        block.push(least);
        block.push(low);
        block.push(high);
        block
    }

    fn displayid_cta_block(data_blocks: &[&[u8]]) -> Vec<u8> {
        let payload = data_blocks.concat();
        let mut block = vec![0x81, 0x00, u8::try_from(payload.len()).unwrap()];

        block.extend(payload);
        block
    }

    fn base_saying(revision: u8, input: u8) -> [u8; BLOCK] {
        let mut block = base_without_range();

        block[18..21].copy_from_slice(&[1, revision, input]);
        summed(block)
    }

    fn hdmi_vsdb(deep_colours: u8) -> Vec<u8> {
        cta_data_block(3, &[0x03, 0x0c, 0x00, 0x10, 0x00, deep_colours, 60])
    }

    fn bits_over(blocks: &[[u8; BLOCK]]) -> [u8; 3] {
        let edid = Edid::parsed(&blocks.concat()).unwrap();

        [Cable::DisplayPort, Cable::Hdmi, Cable::Dvi].map(|cable| edid.bits.over(cable))
    }

    #[test]
    fn a_display_on_displayport_takes_the_bits_a_colour_its_first_block_says() {
        const ON_DISPLAYPORT: u8 = 0x80 | 5;

        let ways = [
            (0, 8),
            (1, 6),
            (2, 8),
            (3, 10),
            (4, 12),
            (5, 14),
            (6, 16),
            (7, 8),
        ];

        for (said, bits) in ways {
            let base = base_saying(4, ON_DISPLAYPORT | said << 4);

            assert_eq!(bits_over(&[base])[0], bits, "{said}");
        }

        assert_eq!(
            bits_over(&[base_saying(4, ON_DISPLAYPORT & 0x7f | 3 << 4)])[0],
            8
        );
        assert_eq!(bits_over(&[base_saying(3, ON_DISPLAYPORT | 3 << 4)])[0], 8);
        assert_eq!(bits_over(&[base_without_range()]), [8; 3]);
    }

    #[test]
    fn over_hdmi_only_the_deep_colours_of_its_own_block_count_and_over_dvi_none() {
        const DIGITAL: u8 = 0x80;

        let over_hdmi = |deep_colours| {
            bits_over(&[
                base_saying(3, DIGITAL),
                cta_block(&[&hdmi_vsdb(deep_colours)]),
            ])
        };

        assert_eq!(over_hdmi(0b0001_1000), [10, 10, 8]);
        assert_eq!(over_hdmi(0b0011_1000), [12, 12, 8]);
        assert_eq!(over_hdmi(0b0111_0000), [16, 16, 8]);
        assert_eq!(over_hdmi(0b0000_1000), [8; 3]);
        assert_eq!(over_hdmi(0b0010_0000), [8; 3]);

        let too_short = cta_data_block(3, &[0x03, 0x0c, 0x00, 0x10, 0x00]);
        let without_a_word = bits_over(&[base_saying(3, DIGITAL), cta_block(&[&too_short])]);

        assert_eq!(without_a_word, [8; 3]);
    }

    #[test]
    fn a_display_with_both_kinds_of_cable_is_read_by_the_one_it_hangs_on() {
        const TEN: u8 = 0x80 | 3 << 4;
        const ON_HDMI: u8 = 2;
        const ON_DISPLAYPORT: u8 = 5;

        let shallow = cta_block(&[&hdmi_vsdb(0)]);
        let deep = cta_block(&[&hdmi_vsdb(0b0001_0000)]);

        assert_eq!(
            bits_over(&[base_saying(4, TEN | ON_DISPLAYPORT), shallow]),
            [10, 8, 8]
        );
        assert_eq!(
            bits_over(&[base_saying(4, TEN | ON_HDMI), shallow]),
            [8, 8, 8]
        );
        assert_eq!(
            bits_over(&[base_saying(4, TEN | ON_HDMI), deep]),
            [10, 10, 8]
        );
        assert_eq!(bits_over(&[base_saying(4, TEN | ON_HDMI)]), [8, 8, 8]);
        assert_eq!(
            bits_over(&[base_saying(4, 0x80 | 2 << 4 | ON_HDMI), deep]),
            [8, 8, 8]
        );
        assert_eq!(
            bits_over(&[base_saying(4, 0x80 | ON_HDMI), deep]),
            [10, 10, 8]
        );
    }

    #[test]
    fn deep_colours_in_a_damaged_block_are_not_believed() {
        let base = base_saying(3, 0x80);
        let sound = cta_block(&[&hdmi_vsdb(0b0001_0000)]);
        let mut flipped = sound;
        let mut lying = sound;

        flipped[40] ^= 1;
        lying[4] = (3 << 5) | 30;
        lying[2] = 12;

        assert_eq!(bits_over(&[base, sound])[1], 10);
        assert_eq!(bits_over(&[base, flipped])[1], 8);
        assert_eq!(bits_over(&[base, summed(lying)])[1], 8);
        assert_eq!(bits_over(&[base, flipped, sound])[1], 10);

        let inside = displayid_block(0x20, &[&displayid_cta_block(&[&hdmi_vsdb(0b0001_0000)])]);

        assert_eq!(bits_over(&[base, inside])[1], 10);
    }

    fn extension() -> [u8; BLOCK] {
        cta_block(&[&[0x41, 0x10], &[0xe6, 6, 0b101, 1, 96, 64, 0]])
    }

    #[test]
    fn a_display_says_its_name_colours_refresh_and_light() {
        let edid = Edid::parsed(&[base(), extension()].concat()).unwrap();
        let [red, .., white] = edid.red_green_blue_white;

        assert_eq!(edid.name.as_deref(), Some("Test"));
        assert_eq!(edid.gamma, Some(2.2));
        assert_eq!(
            edid.refreshes,
            Some(Refreshes {
                least: 48,
                most: Some(280),
            })
        );
        assert_eq!(
            edid.hdr,
            Some(HdrLight {
                takes_pq: true,
                most_nits: Some(400.0),
                average_nits: Some(200.0),
                least_nits: None,
            })
        );

        for (found, wanted) in [(red, (0.64, 0.33)), (white, (0.3127, 0.329))] {
            assert!((found.0 - wanted.0).abs() < 1e-3, "{found:?}");
            assert!((found.1 - wanted.1).abs() < 1e-3, "{found:?}");
        }
    }

    #[test]
    fn the_light_a_display_holds_on_average_is_read_apart_from_its_brightest() {
        let light = |data_block: &[u8]| {
            let edid =
                Edid::parsed(&[base_without_range(), cta_block(&[data_block])].concat()).unwrap();

            edid.hdr.map(|hdr| (hdr.most_nits, hdr.average_nits))
        };

        assert_eq!(
            light(&[0xe6, 6, 0b101, 1, 128, 96, 0]),
            Some((Some(800.0), Some(400.0)))
        );
        assert_eq!(
            light(&[0xe6, 6, 0b101, 1, 128, 0, 0]),
            Some((Some(800.0), None))
        );
        assert_eq!(light(&[0xe4, 6, 0b101, 1, 128]), Some((Some(800.0), None)));
    }

    #[test]
    fn hdmi_forum_blocks_give_split_and_unbounded_refresh_ranges() {
        let cases = [
            (
                hdmi_forum_vsdb(48, 120),
                Some(Refreshes {
                    least: 48,
                    most: Some(120),
                }),
            ),
            (
                hdmi_forum_vsdb(48, 360),
                Some(Refreshes {
                    least: 48,
                    most: Some(360),
                }),
            ),
            (
                hdmi_forum_vsdb(48, 0),
                Some(Refreshes {
                    least: 48,
                    most: None,
                }),
            ),
            (
                hdmi_forum_scdb(40, 300),
                Some(Refreshes {
                    least: 40,
                    most: Some(300),
                }),
            ),
            (
                hdmi_forum_scdb(40, 0),
                Some(Refreshes {
                    least: 40,
                    most: None,
                }),
            ),
            (hdmi_forum_vsdb(0, 120), None),
        ];

        for (data_block, wanted) in cases {
            let edid =
                Edid::parsed(&[base_without_range(), cta_block(&[&data_block])].concat()).unwrap();

            assert_eq!(edid.refreshes, wanted);
        }
    }

    #[test]
    fn amd_freesync_blocks_give_refresh_ranges_across_versions() {
        let cases = [
            (
                amd_vsdb_v1(48, 144),
                Some(Refreshes {
                    least: 48,
                    most: Some(144),
                }),
            ),
            (
                amd_vsdb_v3(48, 360),
                Some(Refreshes {
                    least: 48,
                    most: Some(360),
                }),
            ),
            (
                amd_vsdb_v3(48, 1200),
                Some(Refreshes {
                    least: 48,
                    most: Some(1200),
                }),
            ),
        ];

        for (data_block, wanted) in cases {
            let edid =
                Edid::parsed(&[base_without_range(), cta_block(&[&data_block])].concat()).unwrap();

            assert_eq!(edid.refreshes, wanted);
        }
    }

    #[test]
    fn displayid_blocks_give_adaptive_sync_and_timing_range_limits() {
        let adaptive = displayid_block(0x20, &[&adaptive_sync_block(1, 48, 360)]);
        let v1_limits = displayid_block(0x13, &[&displayid_v1_range_block(48, 144)]);
        let v2_rev0_limits = displayid_block(0x20, &[&displayid_v2_range_block(0, 48, 144)]);
        let v2_rev1_limits = displayid_block(0x20, &[&displayid_v2_range_block(1, 48, 360)]);

        assert_eq!(
            Edid::parsed(&[base_without_range(), adaptive].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 48,
                most: Some(360),
            })
        );
        assert_eq!(
            Edid::parsed(&[base_without_range(), v1_limits].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 48,
                most: Some(144),
            })
        );
        assert_eq!(
            Edid::parsed(&[base_without_range(), v2_rev0_limits].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 48,
                most: Some(144),
            })
        );
        assert_eq!(
            Edid::parsed(&[base_without_range(), v2_rev1_limits].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 48,
                most: Some(360),
            })
        );
    }

    #[test]
    fn base_block_wins_over_extensions_and_variable_refresh_blocks_win_over_limits() {
        let amd = cta_block(&[&amd_vsdb_v1(40, 144)]);
        let hdmi = cta_block(&[&hdmi_forum_vsdb(42, 165)]);
        let adaptive = displayid_block(0x20, &[&adaptive_sync_block(0, 44, 180)]);
        let limits = displayid_block(0x20, &[&displayid_v2_range_block(0, 50, 120)]);
        let unsound_amd = cta_block(&[&amd_vsdb_v1(144, 48)]);

        assert_eq!(
            Edid::parsed(&[base(), amd, hdmi, adaptive, limits].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 48,
                most: Some(280),
            })
        );
        assert_eq!(
            Edid::parsed(&[base_without_range(), limits, adaptive, hdmi, amd].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 40,
                most: Some(144),
            })
        );
        assert_eq!(
            Edid::parsed(&[base_without_range(), limits, adaptive, hdmi, unsound_amd].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 42,
                most: Some(165),
            })
        );
        assert_eq!(
            Edid::parsed(&[base_without_range(), limits, adaptive].concat())
                .unwrap()
                .refreshes,
            Some(Refreshes {
                least: 44,
                most: Some(180),
            })
        );
    }

    #[test]
    fn what_a_display_tells_in_a_cta_block_inside_displayid_2_is_read() {
        let inside =
            displayid_cta_block(&[&[0xe6, 6, 0b101, 1, 96, 64, 0], &hdmi_forum_vsdb(48, 120)]);

        let edid =
            Edid::parsed(&[base_without_range(), displayid_block(0x20, &[&inside])].concat())
                .unwrap();
        let older =
            Edid::parsed(&[base_without_range(), displayid_block(0x13, &[&inside])].concat())
                .unwrap();

        assert_eq!(
            edid.hdr,
            Some(HdrLight {
                takes_pq: true,
                most_nits: Some(400.0),
                average_nits: Some(200.0),
                least_nits: None,
            })
        );
        assert_eq!(
            edid.refreshes,
            Some(Refreshes {
                least: 48,
                most: Some(120),
            })
        );
        assert_eq!((older.hdr, older.refreshes), (None, None));
    }

    #[test]
    fn what_the_cta_extension_says_goes_before_what_a_block_inside_displayid_says() {
        let inside = displayid_block(
            0x20,
            &[&displayid_cta_block(&[
                &[0xe6, 6, 0b101, 1, 128, 0, 0],
                &amd_vsdb_v1(40, 90),
            ])],
        );
        let outside = cta_block(&[&[0xe6, 6, 0b101, 1, 96, 0, 0], &amd_vsdb_v1(48, 144)]);

        for extensions in [[inside, outside], [outside, inside]] {
            let [first, second] = extensions;

            let edid = Edid::parsed(&[base_without_range(), first, second].concat()).unwrap();

            assert_eq!(edid.hdr.and_then(|hdr| hdr.most_nits), Some(400.0));
            assert_eq!(
                edid.refreshes,
                Some(Refreshes {
                    least: 48,
                    most: Some(144),
                })
            );
        }
    }

    #[test]
    fn a_cta_block_inside_displayid_that_lies_about_its_length_is_skipped() {
        let past_the_end = displayid_cta_block(&[&[(3 << 5) | 30, 0x1a, 0x00, 0x00]]);
        let cut_short = [0x81_u8, 0x00, 40, 0x41, 0x10];

        for data_block in [past_the_end.as_slice(), &cut_short] {
            let edid = Edid::parsed(
                &[base_without_range(), displayid_block(0x20, &[data_block])].concat(),
            )
            .unwrap();

            assert_eq!((edid.hdr, edid.refreshes), (None, None));
        }
    }

    #[test]
    fn damaged_displayid_section_checksum_and_lying_lengths_are_skipped() {
        let mut bad_inner = displayid_block(0x20, &[&adaptive_sync_block(0, 48, 144)]);
        let mut lying_cta = cta_block(&[&hdmi_forum_vsdb(48, 144)]);

        bad_inner[10] ^= 1;
        bad_inner = summed(bad_inner);
        lying_cta[4] = (3 << 5) | 30;
        lying_cta = summed(lying_cta);

        assert_eq!(
            Edid::parsed(&[base_without_range(), bad_inner].concat())
                .unwrap()
                .refreshes,
            None
        );
        assert_eq!(
            Edid::parsed(&[base_without_range(), lying_cta].concat())
                .unwrap()
                .refreshes,
            None
        );
    }

    #[test]
    fn a_damaged_edid_is_refused_by_what_is_wrong_with_it() {
        let mut headless = base();
        let mut flipped = base();

        headless[0] = 1;
        flipped[40] ^= 1;

        assert_eq!(Edid::parsed(&[]), Err(Error::Length { length: 0 }));
        assert_eq!(
            Edid::parsed(&base()[..100]),
            Err(Error::Length { length: 100 })
        );
        assert_eq!(Edid::parsed(&headless), Err(Error::Header));
        assert_eq!(Edid::parsed(&flipped), Err(Error::Checksum));
    }

    #[test]
    fn no_byte_of_an_edid_can_make_the_reading_of_it_panic() {
        let cta_all = cta_block(&[
            &[0xe6, 6, 0b101, 1, 96, 64, 0],
            &amd_vsdb_v3(48, 360),
            &hdmi_forum_vsdb(48, 360),
            &hdmi_forum_scdb(48, 0),
            &hdmi_vsdb(0b0011_1000),
        ]);
        let displayid_v1 = displayid_block(0x13, &[&displayid_v1_range_block(48, 144)]);
        let displayid_v2 = displayid_block(
            0x20,
            &[
                &adaptive_sync_block(1, 48, 360),
                &displayid_v2_range_block(1, 48, 360),
            ],
        );

        let displayid_cta = displayid_block(
            0x20,
            &[&displayid_cta_block(&[
                &[0xe6, 6, 0b101, 1, 96, 64, 32],
                &amd_vsdb_v3(48, 360),
                &hdmi_forum_scdb(48, 360),
            ])],
        );

        let sound = [
            base_without_range(),
            cta_all,
            displayid_v1,
            displayid_v2,
            displayid_cta,
        ];

        for at in 0..sound.len() * BLOCK {
            for value in 0..=u8::MAX {
                let mut blocks = sound;

                blocks[at / BLOCK][at % BLOCK] = value;

                let _ = Edid::parsed(&blocks.map(summed).concat());
                let _ = Edid::parsed(&blocks.map(section_summed).concat());
            }
        }
    }
}
