pub(crate) const ONE: u16 = 0x3c00;

const INFINITE: u16 = 0x7c00;
const FRACTION_LEFT_OUT: u32 = f32::MANTISSA_DIGITS - 11;
const EXPONENTS_APART: u32 = (127 - 15) << (f32::MANTISSA_DIGITS - 1);
const LEAST_WITH_A_LEADING_ONE: f32 = 1.0 / 16_384.0;
const STEP_BELOW_IT: f32 = 1.0 / 16_777_216.0;
const LARGEST: f32 = 65_504.0;

#[inline]
pub(crate) fn bits_of(number: f32) -> u16 {
    const STEPS_AS_THOSE_BELOW_IT: f32 = 0.5;
    const ALMOST_HALF_A_STEP: u32 = (1 << (FRACTION_LEFT_OUT - 1)) - 1;

    let number = if number > 0.0 {
        number.min(LARGEST)
    } else {
        0.0
    };

    if number < LEAST_WITH_A_LEADING_ONE {
        let steps =
            (number + STEPS_AS_THOSE_BELOW_IT).to_bits() - STEPS_AS_THOSE_BELOW_IT.to_bits();

        return steps as u16;
    }

    let bits = number.to_bits() - EXPONENTS_APART;
    let is_odd = bits >> FRACTION_LEFT_OUT & 1;

    ((bits + ALMOST_HALF_A_STEP + is_odd) >> FRACTION_LEFT_OUT) as u16
}

#[inline]
pub(crate) fn number_of(bits: u16) -> f32 {
    const LEAST_EXPONENT: u16 = 1 << 10;

    if bits < LEAST_EXPONENT {
        f32::from(bits) * STEP_BELOW_IT
    } else {
        f32::from_bits((u32::from(bits) << FRACTION_LEFT_OUT) + EXPONENTS_APART)
    }
}

#[inline]
pub(crate) const fn is_no_less_than_0(bits: u16) -> bool {
    bits < INFINITE
}

#[cfg(test)]
mod tests {
    use super::{INFINITE, LARGEST, ONE, bits_of, number_of};

    #[test]
    fn every_half_is_itself_again_and_a_number_between_two_goes_to_the_nearer() {
        for bits in 0..INFINITE - 1 {
            let (number, next) = (number_of(bits), number_of(bits + 1));

            let middle = number + (next - number) / 2.0;
            let even = bits + (bits & 1);

            assert!(next > number);
            assert_eq!(bits_of(number), bits);
            assert_eq!(bits_of(middle), even);
            assert_eq!(bits_of(middle.next_down()), bits);
            assert_eq!(bits_of(middle.next_up()), bits + 1);
        }

        assert_eq!(bits_of(1.0), ONE);
        assert_eq!(number_of(ONE), 1.0);
    }

    #[test]
    fn what_no_light_can_be_is_the_nearest_that_can() {
        assert_eq!(number_of(bits_of(1e9)), LARGEST);
        assert_eq!(number_of(bits_of(f32::INFINITY)), LARGEST);
        assert_eq!(bits_of(-1.0), 0);
        assert_eq!(bits_of(f32::NAN), 0);
    }
}
