//! Repeatable random numbers.

/// Xoshiro256++, by David Blackman and Sebastiano Vigna. A seed gives the same
/// numbers everywhere, so the publisher and a browser get the same forecast.
pub struct Random([u64; 4]);

/// How finely [`Random::fraction`] divides 1.
pub const PARTS: u64 = 1 << 53;

impl Random {
    /// Fills the state from `SplitMix64`, as its authors advise.
    pub fn new(mut seed: u64) -> Self {
        Self(std::array::from_fn(|_| {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ z >> 31
        }))
    }

    fn next(&mut self) -> u64 {
        let s = &mut self.0;
        let answer = s[0].wrapping_add(s[3]).rotate_left(23).wrapping_add(s[0]);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        answer
    }

    /// At least 0 and less than 1.
    #[allow(clippy::cast_precision_loss)] // 53 bits fit exactly.
    pub fn fraction(&mut self) -> f64 {
        self.parts() as f64 / PARTS as f64
    }

    /// The same draw as [`Self::fraction`], in parts of [`PARTS`].
    pub fn parts(&mut self) -> u64 {
        self.next() >> 11
    }

    /// Less than `n`.
    pub fn below(&mut self, n: usize) -> usize {
        debug_assert!(n > 0);
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::Random;

    /// The authors' C code gives these for the state 1, 2, 3, 4.
    #[test]
    fn matches_the_reference() {
        let mut random = Random([1, 2, 3, 4]);
        let got: Vec<u64> = (0..4).map(|_| random.next()).collect();
        assert_eq!(
            got,
            [
                41_943_041,
                58_720_359,
                3_588_806_011_781_223,
                3_591_011_842_654_386
            ]
        );
    }

    #[test]
    fn covers_its_range_evenly() {
        let mut random = Random::new(7);
        let mut counts = [0; 5];
        for _ in 0..100_000 {
            counts[random.below(5)] += 1;
            assert!((0.0..1.0).contains(&random.fraction()));
        }
        assert!(
            counts.iter().all(|c| (19_500..20_500).contains(c)),
            "{counts:?}"
        );
    }
}
