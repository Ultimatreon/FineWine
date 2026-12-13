//! Deterministic xorshift64* generator and an operand-class sampler.
//!
//! Subnormals, NaNs, infinities and near-max exponents are deliberately
//! over-represented relative to real game data: the harness exists to find the
//! edges, not to reproduce typical traffic. Same seed, same programs, same
//! verdicts — a divergence report is a repro by construction.

/// xorshift64* — small, fast, adequate statistical quality for differential
/// fuzzing (this is not cryptography).
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform-ish value below `n` (n > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    /// Pick one item.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}

/// Operand classes the sampler draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperandClass {
    /// Regular normalized values across the exponent range.
    Normal,
    /// Subnormals: the FTZ policy's hunting ground.
    Subnormal,
    /// Zeros of both signs.
    Zero,
    /// Exponents near the top: rounding-carry and overflow territory.
    NearMax,
    /// Tiny exponents: underflow into subnormals on narrow conversions.
    Tiny,
    /// Infinities.
    Infinity,
    /// NaN payloads (quiet).
    Nan,
}

/// The weighted menu. Weights say what the harness wants to see often.
pub const CLASS_MENU: &[(OperandClass, u32)] = &[
    (OperandClass::Normal, 10),
    (OperandClass::Subnormal, 3),
    (OperandClass::Zero, 1),
    (OperandClass::NearMax, 2),
    (OperandClass::Tiny, 2),
    (OperandClass::Infinity, 1),
    (OperandClass::Nan, 2),
];

pub fn sample_class(rng: &mut Rng) -> OperandClass {
    let total: u64 = CLASS_MENU.iter().map(|(_, w)| u64::from(*w)).sum();
    let mut pick = rng.below(total);
    for (class, weight) in CLASS_MENU {
        if pick < u64::from(*weight) {
            return *class;
        }
        pick -= u64::from(*weight);
    }
    OperandClass::Normal
}

/// Raw f32 bits for one class.
pub fn sample_f32_bits(rng: &mut Rng, class: OperandClass) -> u32 {
    let sign = if rng.below(2) == 0 { 0u32 } else { 1u32 << 31 };
    let mant = (rng.next_u64() & 0x7F_FFFF) as u32;
    let exp = match class {
        OperandClass::Normal => 1 + (rng.next_u64() % 126) as u32,
        OperandClass::Subnormal => 0,
        OperandClass::Zero => 0,
        OperandClass::NearMax => 120 + (rng.next_u64() % 7) as u32,
        OperandClass::Tiny => 1 + (rng.next_u64() % 8) as u32,
        OperandClass::Infinity => 0xFF,
        OperandClass::Nan => 0xFF,
    };
    let mant = match class {
        OperandClass::Zero | OperandClass::Infinity => 0,
        // a zero mantissa with exp 0 would be a zero, not a subnormal
        OperandClass::Subnormal if mant == 0 => 1,
        _ => mant,
    };
    // quiet NaN, so the payload never masquerades as signalling in the model
    let quiet = if class == OperandClass::Nan {
        0x0040_0000
    } else {
        0
    };
    sign | (exp << 23) | mant | quiet
}

pub fn sample_f32(rng: &mut Rng, class: OperandClass) -> f32 {
    f32::from_bits(sample_f32_bits(rng, class))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn classes_shape_bits() {
        let mut rng = Rng::new(7);
        for _ in 0..2000 {
            let bits = sample_f32_bits(&mut rng, OperandClass::Subnormal);
            let f = f32::from_bits(bits);
            assert!(f.is_subnormal() || f == 0.0, "{bits:#x}");
        }
        for _ in 0..2000 {
            let bits = sample_f32_bits(&mut rng, OperandClass::Nan);
            assert!(f32::from_bits(bits).is_nan());
        }
    }

    #[test]
    fn below_stays_below() {
        let mut rng = Rng::new(1);
        for _ in 0..1000 {
            assert!(rng.below(6) < 6);
        }
    }
}
