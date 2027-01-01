use super::bits::Bits;

const LEAST_LOG: u32 = 5;

#[derive(Clone, Copy, Debug, Default)]
struct Step {
    bits: u32,
    from: i32,
}

#[derive(Debug)]
pub struct States {
    shares: Vec<i32>,
    log: u32,
    next: Vec<u16>,
    steps: Vec<Step>,
}

impl States {
    pub fn of_shares(shares: &[i32], log: u32) -> Self {
        let size = 1_usize << log;
        let held = lies_where(shares, size);

        let mut first = Vec::with_capacity(shares.len());
        let mut steps = Vec::with_capacity(shares.len());
        let mut taken = 0;

        for &share in shares {
            let count = share.unsigned_abs();

            first.push(taken as usize);
            steps.push(match count {
                0 => Step::default(),

                1 => Step {
                    bits: (log << 16).wrapping_sub(1 << log),
                    from: taken - 1,
                },

                _ => {
                    let most = log - (count - 1).ilog2();

                    Step {
                        bits: (most << 16).wrapping_sub(count << most),
                        from: taken - count as i32,
                    }
                }
            });
            taken += count as i32;
        }

        let mut next = vec![0; size];

        for (at, symbol) in held.into_iter().enumerate() {
            let place = &mut first[symbol];

            next[*place] = (size + at) as u16;
            *place += 1;
        }

        Self {
            shares: shares.to_vec(),
            log,
            next,
            steps,
        }
    }

    pub fn of_counts(counts: &[u32], most_log: u32) -> Option<Self> {
        let total: u32 = counts.iter().sum();
        let kinds = counts.iter().filter(|count| **count > 0).count() as u32;

        if kinds < 2 {
            return None;
        }

        let least = kinds.next_power_of_two().ilog2().max(LEAST_LOG);
        let wanted = total.ilog2().saturating_sub(1);

        let log = wanted.clamp(least.min(most_log), most_log);

        if kinds > 1 << log {
            return None;
        }

        Some(Self::of_shares(&shared_out(counts, total, 1 << log), log))
    }

    pub fn costs(&self, counts: &[u32]) -> Option<f32> {
        let mut costs = 0.0;

        for (symbol, &count) in counts.iter().enumerate().filter(|(_, count)| **count > 0) {
            let share = self.shares.get(symbol).filter(|share| **share != 0)?;

            costs += count as f32 * (self.log as f32 - (share.unsigned_abs() as f32).log2());
        }

        Some(costs)
    }

    pub fn told(&self) -> Vec<u8> {
        let mut bits = Bits::default();
        let mut left = 1_u32 << self.log;
        let mut shares = self.shares.iter().peekable();

        bits.put(self.log - LEAST_LOG, 4);

        while left > 0
            && let Some(&share) = shares.next()
        {
            let most = left + 1;
            let wide = most.ilog2() + 1;

            let spared = (1 << wide) - 1 - most;
            let value = (share + 1) as u32;

            if value < spared {
                bits.put(value, wide - 1);
            } else if value >= 1 << (wide - 1) {
                bits.put(value + spared, wide);
            } else {
                bits.put(value, wide);
            }

            left -= share.unsigned_abs();

            if share == 0 {
                let mut zeros = 0;

                while shares.next_if(|share| **share == 0).is_some() {
                    zeros += 1;
                }

                for _ in 0..zeros / 3 {
                    bits.put(3, 2);
                }

                bits.put(zeros % 3, 2);
            }
        }

        bits.filled_up()
    }

    pub fn begins_with(&self, symbol: u8) -> u32 {
        let Step { bits, .. } = self.steps[usize::from(symbol)];
        let count = bits.wrapping_add(1 << 15) >> 16;

        self.after(symbol, (count << 16).wrapping_sub(bits), count)
    }

    pub fn goes_on(&self, state: &mut u32, symbol: u8, bits: &mut Bits) {
        let count = state.wrapping_add(self.steps[usize::from(symbol)].bits) >> 16;

        bits.put(*state, count);
        *state = self.after(symbol, *state, count);
    }

    pub fn ends(&self, state: u32, bits: &mut Bits) {
        bits.put(state, self.log);
    }

    fn after(&self, symbol: u8, state: u32, count: u32) -> u32 {
        let at = (state >> count) as i32 + self.steps[usize::from(symbol)].from;

        u32::from(self.next[at as usize])
    }
}

fn lies_where(shares: &[i32], size: usize) -> Vec<usize> {
    let mut held = vec![0; size];
    let mut end = size;

    for (symbol, _) in shares.iter().enumerate().filter(|(_, share)| **share < 0) {
        end -= 1;
        held[end] = symbol;
    }

    let stride = (size >> 1) + (size >> 3) + 3;
    let mut at = 0;

    for (symbol, &share) in shares.iter().enumerate() {
        for _ in 0..share.max(0) {
            held[at] = symbol;
            at = (at + stride) & (size - 1);

            while at >= end {
                at = (at + stride) & (size - 1);
            }
        }
    }

    held
}

fn shared_out(counts: &[u32], total: u32, size: u32) -> Vec<i32> {
    let mut shares: Vec<i32> = counts
        .iter()
        .map(|&count| {
            let exact = f64::from(count) * f64::from(size) / f64::from(total);

            if count == 0 {
                0
            } else {
                (exact.round() as i32).max(1)
            }
        })
        .collect();

    let mut over = shares.iter().sum::<i32>() - size as i32;

    while over != 0 {
        let step = over.signum();
        let loss = |place: usize| {
            let share = f64::from(shares[place]);

            f64::from(counts[place]) * (share / (share - f64::from(step))).log2()
        };

        let chosen = (0..shares.len())
            .filter(|&place| shares[place] > step.max(0))
            .min_by(|&one, &other| loss(one).total_cmp(&loss(other)));

        let Some(chosen) = chosen else {
            break;
        };

        shares[chosen] -= step;
        over -= step;
    }

    shares
}
