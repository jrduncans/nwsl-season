//! Go's logarithm and its random numbers, to the last digit, so that an evaluation
//! can be compared with Go's. After the switch, `f64::ln` and any other repeatable
//! random numbers would do.

use std::array::from_fn;
use std::sync::LazyLock;

/// The same steps as Go's `math.Log` on ARM. Each `mul_add` is where it rounds once.
#[allow(
    clippy::excessive_precision,
    clippy::many_single_char_names,
    clippy::unreadable_literal,
    reason = "as Go writes them"
)]
pub fn ln(x: f64) -> f64 {
    const LN2_HI: f64 = 6.93147180369123816490e-01;
    const LN2_LO: f64 = 1.90821492927058770002e-10;
    const L1: f64 = 6.666666666666735130e-01;
    const L2: f64 = 3.999999999940941908e-01;
    const L3: f64 = 2.857142874366239149e-01;
    const L4: f64 = 2.222219843214978396e-01;
    const L5: f64 = 1.818357216161805012e-01;
    const L6: f64 = 1.531383769920937332e-01;
    const L7: f64 = 1.479819860511658591e-01;
    assert!(x.is_normal() && x > 0.0, "ln {x}");
    // x = 2^k (1 + f), where 1 + f is between the square roots of 1/2 and 2.
    let bits = x.to_bits();
    let mut k = f64::from((bits >> 52) as i32 - 1022);
    let mut fraction = f64::from_bits(bits & !(0x7ff << 52) | 1022 << 52);
    if fraction < std::f64::consts::FRAC_1_SQRT_2 {
        fraction *= 2.0;
        k -= 1.0;
    }
    let f = fraction - 1.0;
    let s = f / (2.0 + f);
    let s2 = s * s;
    let s4 = s2 * s2;
    let odd = s4.mul_add(s4.mul_add(s4.mul_add(L7, L5), L3), L1);
    let even = s4 * s4.mul_add(s4.mul_add(L6, L4), L2);
    let r = s2.mul_add(odd, even);
    let half = 0.5 * f;
    let low = s.mul_add(half.mul_add(f, r), k * LN2_LO);
    k.mul_add(LN2_HI, f - half.mul_add(f, -low))
}

/// How many numbers `math/rand` keeps. Each new one is the sum of the ones this many
/// and `TAP` before it.
const KEPT: usize = 607;
const TAP: usize = 273;

type State = [u64; KEPT];

/// Go's `rand.New(rand.NewSource(seed))`.
pub struct Random {
    state: State,
    feed: usize,
}

impl Random {
    pub fn new(seed: i64) -> Self {
        let mixed = &*MIXED;
        let seeded = seeded(seed, 20);
        Self {
            state: from_fn(|at| seeded[at] ^ mixed[at]),
            feed: KEPT - TAP,
        }
    }

    fn next(&mut self) -> u64 {
        self.feed = self.feed.checked_sub(1).unwrap_or(KEPT - 1);
        let sum = self.state[self.feed].wrapping_add(self.state[(self.feed + TAP) % KEPT]);
        self.state[self.feed] = sum;
        sum
    }

    /// Less than `n`, as Go's `Intn` has it.
    pub fn below(&mut self, n: usize) -> usize {
        const RANGE: u64 = 1 << 31;
        let n = n as u64;
        loop {
            let number = self.next() << 1 >> 33;
            // The last few would make some answers likelier than others.
            if number < RANGE - RANGE % n {
                return usize::try_from(number % n).expect("it is less than n");
            }
        }
    }
}

/// A state from a simpler generator, with three of its numbers in each of ours.
fn seeded(seed: i64, shift: u32) -> State {
    const PRIME: u64 = (1 << 31) - 1;
    let mut x = match seed.rem_euclid(PRIME.cast_signed()) {
        0 => 89_482_311,
        seed => seed.cast_unsigned(),
    };
    let mut next = || {
        x = x * 48_271 % PRIME;
        x
    };
    for _ in 0..20 {
        next();
    }
    from_fn(|_| next() << (2 * shift) ^ next() << shift ^ next())
}

/// The state that Go mixes every seed with. Its source lists the 607 numbers. They are
/// what seed 1 leaves after 7.8 trillion steps, so this works them out instead.
static MIXED: LazyLock<State> = LazyLock::new(|| {
    const STEPS: i64 = 7_800_000_000_000;
    let start = seeded(1, 10);
    // Where the number of each step goes. Those before the first are the start.
    let place = |step: i64| {
        let kept = i64::try_from(KEPT).expect("it's small");
        let place = (kept - 1 - i64::try_from(TAP).expect("it's small") - step).rem_euclid(kept);
        usize::try_from(place).expect("it isn't negative")
    };
    let mut numbers: Vec<_> = (-607..0).map(|step| start[place(step)]).collect();
    for at in KEPT..2 * KEPT {
        numbers.push(numbers[at - KEPT].wrapping_add(numbers[at - TAP]));
    }
    let share = jump(STEPS.cast_unsigned());
    let mut state = [0; KEPT];
    for (at, step) in (STEPS - 607..STEPS).enumerate() {
        let parts = share.iter().zip(&numbers[at..]);
        state[place(step)] = parts.fold(0_u64, |sum, (share, number)| {
            sum.wrapping_add(share.wrapping_mul(*number))
        });
    }
    state
});

/// How many times each of 607 numbers in a row counts toward the one `steps` after the
/// first. That is `x^steps`, given that `x^607 = x^334 + 1`.
fn jump(steps: u64) -> Vec<u64> {
    let mut power = vec![0_u64; KEPT];
    power[0] = 1;
    for bit in (0..steps.bit_width()).rev() {
        let mut square = vec![0_u64; 2 * KEPT];
        // Doubling is one step more.
        let more = usize::from(steps >> bit & 1 == 1);
        for (i, a) in power.iter().enumerate() {
            for (j, b) in power.iter().enumerate() {
                let sum = &mut square[i + j + more];
                *sum = sum.wrapping_add(a.wrapping_mul(*b));
            }
        }
        for at in (KEPT..2 * KEPT).rev() {
            let extra = square[at];
            for to in [at - KEPT, at - TAP] {
                square[to] = square[to].wrapping_add(extra);
            }
        }
        square.truncate(KEPT);
        power = square;
    }
    power
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::approx_constant, reason = "it is where the steps change")]
    fn logarithms_have_the_last_digit_that_go_has() {
        for (x, go) in [
            (1e-15, 0xc041_44f6_9ff9_ffc4_u64),
            (0.05, 0xc007_f742_7b73_e391),
            (0.1, 0xc002_6bb1_bbb5_5515),
            (0.3, 0xbff3_4378_fcbd_a721),
            (0.45, 0xbfe9_8d60_031b_821b),
            (0.7, 0xbfd6_d3c3_24e1_3f50),
            (0.707_106_78, 0xbfd6_2e43_00c7_7ae8),
            (0.9, 0xbfba_f8e8_210a_415c),
            (1.0, 0),
        ] {
            assert_eq!(ln(x).to_bits(), go, "ln {x}");
        }
    }

    /// From Go 1.27: the first four numbers under 296, and one after 700 more.
    #[test]
    fn random_numbers_are_the_ones_that_go_has() {
        for (seed, first, later) in [
            (1, [249, 7, 111, 243], 550_194),
            (20_251_109, [51, 167, 228, 175], 45_877),
            (0, [210, 210, 233, 66], 830_517),
            (-5, [116, 99, 253, 222], 463_582),
        ] {
            let mut random = Random::new(seed);
            assert_eq!(from_fn(|_| random.below(296)), first, "seed {seed}");
            for _ in 0..700 {
                random.below(296);
            }
            assert_eq!(random.below(1 << 20), later, "seed {seed}");
        }
    }
}
