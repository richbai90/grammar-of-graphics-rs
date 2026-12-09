/// Position adjustments (paper §3.1.4), applied to scaled positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PositionKind {
    #[default]
    Identity,
    /// Stack overlapping bars on top of each other.
    Stack,
    /// Place overlapping bars side by side.
    Dodge,
    /// Add small random offsets to reduce overplotting.
    Jitter,
}

impl PositionKind {
    pub fn name(self) -> &'static str {
        match self {
            PositionKind::Identity => "identity",
            PositionKind::Stack => "stack",
            PositionKind::Dodge => "dodge",
            PositionKind::Jitter => "jitter",
        }
    }
}

/// Small self-contained xorshift64* generator for jitter (keeps `rand` a
/// dev-only dependency; jitter does not need cryptographic quality).
#[derive(Debug, Clone)]
pub struct JitterRng(u64);

impl JitterRng {
    pub fn new(seed: u64) -> Self {
        JitterRng(seed.max(1))
    }

    /// Uniform in [0, 1).
    pub fn next_unit(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_identity() {
        assert_eq!(PositionKind::default(), PositionKind::Identity);
    }
}
