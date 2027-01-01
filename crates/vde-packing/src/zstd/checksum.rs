const PRIMES: [u64; 5] = [
    0x9e37_79b1_85eb_ca87,
    0xc2b2_ae3d_27d4_eb4f,
    0x1656_67b1_9e37_79f9,
    0x85eb_ca77_c2b2_ae63,
    0x27d4_eb2f_1656_67c5,
];

pub fn checksum(bytes: &[u8]) -> u32 {
    let (stripes, rest) = bytes.as_chunks::<32>();

    let mut sum = if stripes.is_empty() {
        PRIMES[4]
    } else {
        summed(stripes)
    };

    sum = sum.wrapping_add(bytes.len() as u64);

    let (eights, rest) = rest.as_chunks::<8>();

    for eight in eights {
        sum ^= round(0, u64::from_le_bytes(*eight));
        sum = sum
            .rotate_left(27)
            .wrapping_mul(PRIMES[0])
            .wrapping_add(PRIMES[3]);
    }

    let (fours, rest) = rest.as_chunks::<4>();

    for four in fours {
        sum ^= u64::from(u32::from_le_bytes(*four)).wrapping_mul(PRIMES[0]);
        sum = sum
            .rotate_left(23)
            .wrapping_mul(PRIMES[1])
            .wrapping_add(PRIMES[2]);
    }

    for byte in rest {
        sum ^= u64::from(*byte).wrapping_mul(PRIMES[4]);
        sum = sum.rotate_left(11).wrapping_mul(PRIMES[0]);
    }

    sum ^= sum >> 33;
    sum = sum.wrapping_mul(PRIMES[1]);
    sum ^= sum >> 29;
    sum = sum.wrapping_mul(PRIMES[2]);
    sum ^= sum >> 32;
    sum as u32
}

fn summed(stripes: &[[u8; 32]]) -> u64 {
    const TURNS: [u32; 4] = [1, 7, 12, 18];

    let mut lanes = [
        PRIMES[0].wrapping_add(PRIMES[1]),
        PRIMES[1],
        0,
        0_u64.wrapping_sub(PRIMES[0]),
    ];

    for stripe in stripes {
        let (eights, _) = stripe.as_chunks::<8>();

        for (lane, eight) in lanes.iter_mut().zip(eights) {
            *lane = round(*lane, u64::from_le_bytes(*eight));
        }
    }

    let together = lanes.iter().zip(TURNS).fold(0_u64, |sum, (lane, turn)| {
        sum.wrapping_add(lane.rotate_left(turn))
    });

    lanes.iter().fold(together, |sum, lane| {
        (sum ^ round(0, *lane))
            .wrapping_mul(PRIMES[0])
            .wrapping_add(PRIMES[3])
    })
}

const fn round(lane: u64, eight: u64) -> u64 {
    lane.wrapping_add(eight.wrapping_mul(PRIMES[1]))
        .rotate_left(31)
        .wrapping_mul(PRIMES[0])
}

#[cfg(test)]
mod tests {
    use super::checksum;

    #[test]
    fn the_sums_are_those_of_xxh64() {
        assert_eq!(checksum(b""), 0x51d8_e999);
        assert_eq!(checksum(b"a"), 0xa98c_6e5b);
        assert_eq!(checksum(b"abc"), 0xad77_0999);
    }
}
