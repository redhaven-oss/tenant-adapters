//! The seed and the step count of an oracle's run, and the random numbers that the seed gives.
//! Each adapter's oracle includes this file.

use std::fmt;

/// The seed when `TENANT_ADAPTERS_ORACLE_SEED` is unset.
const SEED: u64 = 20_261_219;
/// The steps of each random test when `TENANT_ADAPTERS_ORACLE_STEPS` is unset.
const STEPS: usize = 120;

/// A run's seed and step count, from `TENANT_ADAPTERS_ORACLE_SEED` and
/// `TENANT_ADAPTERS_ORACLE_STEPS`.
#[derive(Clone, Copy)]
pub struct Run {
    pub seed: u64,
    pub steps: usize,
}

impl Run {
    pub fn from_env() -> Self {
        let seed = std::env::var("TENANT_ADAPTERS_ORACLE_SEED")
            .ok()
            .map_or(SEED, |seed| {
                let seed = seed.trim();
                let parsed = match seed.strip_prefix("0x") {
                    Some(hex) => u64::from_str_radix(hex, 16),
                    None => seed.parse(),
                };
                parsed.unwrap_or_else(|_| {
                    panic!("TENANT_ADAPTERS_ORACLE_SEED is a number, not `{seed}`")
                })
            });
        let steps = std::env::var("TENANT_ADAPTERS_ORACLE_STEPS")
            .ok()
            .map_or(STEPS, |steps| {
                steps.trim().parse().unwrap_or_else(|_| {
                    panic!("TENANT_ADAPTERS_ORACLE_STEPS is a number, not `{steps}`")
                })
            });

        Self { seed, steps }
    }

    /// The random numbers of the test `test`. Each test gets a stream of its own.
    pub fn rng(self, test: &str) -> Rng {
        Rng::new(self.seed ^ fnv(test))
    }
}

impl fmt::Display for Run {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "TENANT_ADAPTERS_ORACLE_SEED={} TENANT_ADAPTERS_ORACLE_STEPS={}",
            self.seed, self.steps
        )
    }
}

/// `SplitMix64`: small, fast, and the same numbers on each machine.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        assert!(n > 0, "a choice needs at least one item");
        usize::try_from(self.next() % n as u64).expect("below `n` fits a usize")
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// The index of a weight in `weights`, each as likely as its weight.
    pub fn weighted(&mut self, weights: &[usize]) -> usize {
        let mut left = self.below(weights.iter().sum());
        for (index, &weight) in weights.iter().enumerate() {
            if left < weight {
                return index;
            }
            left -= weight;
        }
        unreachable!("the choice is below the sum of the weights")
    }
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}
