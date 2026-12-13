//! Reference and policy semantics for the GFX10 ALU subset the harness models.
//!
//! The split that matters: `*_reference` functions are the console ISA model
//! (what a game's math expects), and the policy-driven evaluation is what a host
//! translation does under a given set of knobs (fast-math, contraction, FTZ,
//! NaN modes). The differential harness runs both and counts the distance.
//!
//! Everything here is `f32` bit-exact reasoning; where rounding decisions are
//! made they are made on bits, not on luck.

use crate::machine::SwizzleKind;
use crate::policy::{NanoMode, Policy, RecipMode};

/// The one NaN this model produces: a canonical quiet NaN. All NaN payloads
/// are equivalent under the oracle's comparison rules.
pub const CANONICAL_NAN: f32 = f32::from_bits(0x7FC0_0000);

/// One instruction of the modeled subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    AddF32,
    MulF32,
    /// `v_mad_f32`: NOT fused — the ISA rounds the multiply, then the add.
    MadF32,
    RcpF32,
    RsqF32,
    MinF32,
    MaxF32,
    Med3F32,
    /// A store-and-reload through f16: the f32-visible effect of
    /// `v_cvt_f32_f16` followed by `v_cvt_f16_f32`.
    CvtF16Roundtrip,
    /// `ds_swizzle_b32` — cross-lane, evaluated by the wave, not per lane.
    Swizzle(SwizzleKind),
}

impl Op {
    pub fn name(&self) -> &'static str {
        match self {
            Op::AddF32 => "v_add_f32",
            Op::MulF32 => "v_mul_f32",
            Op::MadF32 => "v_mad_f32",
            Op::RcpF32 => "v_rcp_f32",
            Op::RsqF32 => "v_rsq_f32",
            Op::MinF32 => "v_min_f32",
            Op::MaxF32 => "v_max_f32",
            Op::Med3F32 => "v_med3_f32",
            Op::CvtF16Roundtrip => "v_cvt_f32_f16 (roundtrip)",
            Op::Swizzle(kind) => match kind {
                SwizzleKind::Xor(_) => "ds_swizzle_b32 (xor)",
                SwizzleKind::Rotate(_) => "ds_swizzle_b32 (rotate)",
            },
        }
    }

    /// Operands read: 3 slots are always provided, unused ones ignored.
    pub fn arity(&self) -> usize {
        match self {
            Op::MadF32 | Op::Med3F32 => 3,
            Op::AddF32 | Op::MulF32 | Op::MinF32 | Op::MaxF32 => 2,
            _ => 1,
        }
    }
}

// ---------------------------------------------------------------------------
// v_mad: the classic console-vs-host divergence.
// ---------------------------------------------------------------------------

/// ISA `v_mad_f32`: multiply rounded, then add rounded — two roundings.
/// (The fused single-rounding form is `v_fma_f32`.)
pub fn mad_two_step(a: f32, b: f32, c: f32) -> f32 {
    a * b + c
}

/// Host fused form: one rounding (`fma`).
pub fn mad_fused(a: f32, b: f32, c: f32) -> f32 {
    a.mul_add(b, c)
}

// ---------------------------------------------------------------------------
// Approximation model for v_rcp / v_rsq.
// ---------------------------------------------------------------------------

/// Round `x`'s significand to `bits` significant bits (RNE), leaving the value
/// otherwise intact. This is the approximation-family model: hardware
/// approximation instructions are *some* member of this family; the harness
/// measures the spread of the family against the exactly-rounded result, which
/// is the tolerance a per-opcode table must at least allow.
pub fn quantize_mantissa(x: f32, bits: u32) -> f32 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let raw = x.to_bits();
    let exp = (raw >> 23) & 0xFF;
    if exp == 0 {
        return x; // subnormal: approximation models target the normal range
    }
    let drop = 24 - bits; // 24 significand bits including the hidden one
    if drop == 0 {
        return x;
    }
    let sign = raw & 0x8000_0000;
    let mant = raw & 0x7F_FFFF;
    let half = 1u32 << (drop - 1);
    let round = mant & ((1u32 << drop) - 1);
    let add = if round > half || (round == half && ((mant >> drop) & 1) == 1) {
        1
    } else {
        0
    };
    let mut exp = exp;
    let full = (mant >> drop) + add;
    let mut mant2 = full << drop;
    if mant2 == 0x80_0000 {
        mant2 = 0;
        exp += 1;
    }
    if exp == 0xFF {
        return f32::from_bits(sign | 0x7F80_0000);
    }
    f32::from_bits(sign | (exp << 23) | mant2)
}

/// Exactly-rounded reciprocal (IEEE division).
pub fn rcp_exact(x: f32) -> f32 {
    1.0 / x
}

/// Approximation-family reciprocal: the exactly-rounded result quantized to
/// `bits` significant bits.
pub fn rcp_approx(x: f32, bits: u32) -> f32 {
    quantize_mantissa(1.0 / x, bits)
}

/// Exactly-rounded reciprocal square root.
pub fn rsq_exact(x: f32) -> f32 {
    1.0 / x.sqrt()
}

pub fn rsq_approx(x: f32, bits: u32) -> f32 {
    quantize_mantissa(1.0 / x.sqrt(), bits)
}

// ---------------------------------------------------------------------------
// NaN modes for min / max / med3.
// ---------------------------------------------------------------------------

/// `v_min_f32` under one NaN mode.
pub fn min_f32(a: f32, b: f32, mode: NanoMode) -> f32 {
    match mode {
        NanoMode::CanonicalPropagate => {
            if a.is_nan() || b.is_nan() {
                CANONICAL_NAN
            } else {
                a.min(b)
            }
        }
        NanoMode::NonNanWins => {
            // Rust's f32::min already returns the non-NaN operand
            a.min(b)
        }
    }
}

pub fn max_f32(a: f32, b: f32, mode: NanoMode) -> f32 {
    match mode {
        NanoMode::CanonicalPropagate => {
            if a.is_nan() || b.is_nan() {
                CANONICAL_NAN
            } else {
                a.max(b)
            }
        }
        NanoMode::NonNanWins => a.max(b),
    }
}

/// `v_med3_f32`. `CanonicalPropagate` is the ISA model: any NaN in, canonical
/// NaN out. `NonNanWins` models a host lowering through min/max chains where
/// NaN operands simply disappear from the result: the median of what remains.
pub fn med3_f32(a: f32, b: f32, c: f32, mode: NanoMode) -> f32 {
    if mode == NanoMode::CanonicalPropagate {
        if a.is_nan() || b.is_nan() || c.is_nan() {
            return CANONICAL_NAN;
        }
        return median3(a, b, c);
    }
    let clean: Vec<f32> = [a, b, c].iter().copied().filter(|x| !x.is_nan()).collect();
    match clean.len() {
        0 => CANONICAL_NAN,
        1 => clean[0],
        2 => median2(clean[0], clean[1]),
        _ => median3(clean[0], clean[1], clean[2]),
    }
}

fn median3(a: f32, b: f32, c: f32) -> f32 {
    let (_, mid, _) = sort3(a, b, c);
    mid
}

fn median2(a: f32, b: f32) -> f32 {
    // no true median of two: the model takes the min — the point is the
    // NaN's disappearance from the result, not which of the pair survives
    a.min(b)
}

fn sort3(a: f32, b: f32, c: f32) -> (f32, f32, f32) {
    let pair = if a <= b { (a, b) } else { (b, a) };
    if c < pair.0 {
        (c, pair.0, pair.1)
    } else if c < pair.1 {
        let mid = c;
        (pair.0, mid, pair.1)
    } else {
        (pair.0, pair.1, c)
    }
}

// ---------------------------------------------------------------------------
// f16 conversions (bit-exact).
// ---------------------------------------------------------------------------

/// `v_cvt_f32_f16` expansion: f16 bits to the exact f32.
pub fn f16_to_f32_bits(h: u16) -> u32 {
    let sign = u32::from(h & 0x8000) << 16;
    let exp = u32::from((h >> 10) & 0x1F);
    let mant = u32::from(h & 0x03FF);
    if exp == 0x1F {
        if mant == 0 {
            return sign | 0x7F80_0000;
        }
        return sign | 0x7FC0_0000; // canonical quiet NaN
    }
    if exp == 0 {
        if mant == 0 {
            return sign; // ±0
        }
        // f16 subnormals are normal f32s: value = mant × 2^-24
        let b = 9 - (mant.leading_zeros() - 22); // highest set bit index, [0,9]
        let exp32 = 103 + b; // 127 + (b - 24)
        let mant32 = (mant - (1 << b)) << (23 - b);
        return sign | (exp32 << 23) | mant32;
    }
    sign | ((exp + 112) << 23) | (mant << 13)
}

pub fn f16_to_f32(h: u16) -> f32 {
    f32::from_bits(f16_to_f32_bits(h))
}

/// `v_cvt_f16_f32` (round-to-nearest-even) as f16 bits.
pub fn f32_to_f16_rne(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mant = bits & 0x7F_FFFF;

    if exp == 0xFF {
        return if mant == 0 {
            sign | 0x7C00
        } else {
            sign | 0x7E00
        };
    }
    if exp == 0 {
        // every f32 subnormal is far below half of the smallest f16 subnormal
        return sign;
    }
    let x_exp = exp - 127; // real exponent
    if x_exp > 15 {
        return sign | 0x7C00; // beyond the rounding edge of the largest normal
    }
    if x_exp >= -14 {
        // normal f16 result
        let m10 = mant >> 13;
        let round = mant & 0x1FFF;
        let half = 0x1000u32;
        let mut e = x_exp + 15;
        let mut m = m10;
        if round > half || (round == half && (m & 1) == 1) {
            m += 1;
        }
        if m == 0x400 {
            // rounded past the largest normal; the exact tie at 65520 keeps
            // the largest finite value, anything beyond overflows to infinity
            if round == half && m10 == 0x3FF {
                return sign | 0x7BFF;
            }
            e += 1;
            m = 0;
        }
        if e >= 31 {
            return sign | 0x7C00;
        }
        return sign | ((e as u16) << 10) | m as u16;
    }
    // subnormal f16 result: value = significand × 2^(x_exp - 23)
    let significand = 0x800_000u32 + mant;
    let shift = (-x_exp - 1) as u32; // 14 .. 125
    if shift > 24 {
        return sign; // deep underflow: rounds to zero
    }
    let fm = significand >> shift;
    let round = significand & ((1u32 << shift) - 1);
    let half = 1u32 << (shift - 1);
    let mut fm = fm;
    if round > half || (round == half && (fm & 1) == 1) {
        fm += 1;
    }
    if fm == 0x400 {
        return sign | 0x0400; // rounded up to the smallest normal
    }
    sign | fm as u16
}

/// Flush-to-zero variant of the f16 store: subnormal inputs go to ±0 and
/// subnormal f16 results are flushed on the way back out.
pub fn f16_roundtrip_ftz(x: f32) -> f32 {
    if x.is_subnormal() {
        return if x.is_sign_negative() { -0.0 } else { 0.0 };
    }
    let h = f32_to_f16_rne(x);
    if (h & 0x7C00) == 0 && (h & 0x03FF) != 0 {
        return if x.is_sign_negative() { -0.0 } else { 0.0 };
    }
    f16_to_f32(h)
}

// ---------------------------------------------------------------------------
// Policy-driven evaluation (what the translated program computes).
// ---------------------------------------------------------------------------

/// Evaluate one non-swizzle op per lane under `policy`. Inputs are the raw
/// register bits; the return is the raw output bits.
pub fn eval_alu(op: &Op, policy: &Policy, a_bits: u32, b_bits: u32, c_bits: u32) -> u32 {
    let flush = |x: f32| -> f32 {
        if policy.flush_denormals && x.is_subnormal() {
            if x.is_sign_negative() {
                -0.0
            } else {
                0.0
            }
        } else {
            x
        }
    };
    let a = flush(f32::from_bits(a_bits));
    let b = flush(f32::from_bits(b_bits));
    let c = flush(f32::from_bits(c_bits));
    let out = match op {
        Op::AddF32 => a + b,
        Op::MulF32 => a * b,
        Op::MadF32 => {
            if policy.fma_contraction {
                mad_fused(a, b, c)
            } else {
                mad_two_step(a, b, c)
            }
        }
        Op::RcpF32 => match policy.rcp {
            RecipMode::ExactDiv => rcp_exact(a),
            RecipMode::ApproxMant(k) => rcp_approx(a, k),
        },
        Op::RsqF32 => {
            if a < 0.0 {
                CANONICAL_NAN
            } else {
                match policy.rsq {
                    RecipMode::ExactDiv => rsq_exact(a),
                    RecipMode::ApproxMant(k) => rsq_approx(a, k),
                }
            }
        }
        Op::MinF32 => min_f32(a, b, policy.minmax_nan),
        Op::MaxF32 => max_f32(a, b, policy.minmax_nan),
        Op::Med3F32 => med3_f32(a, b, c, policy.minmax_nan),
        Op::CvtF16Roundtrip => {
            if policy.flush_denormals {
                f16_roundtrip_ftz(a)
            } else {
                f16_to_f32(f32_to_f16_rne(a))
            }
        }
        Op::Swizzle(_) => a, // evaluated by the wave, never per lane
    };
    let out = flush(out);
    out.to_bits()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_known_vectors() {
        assert_eq!(f32_to_f16_rne(1.0), 0x3C00);
        assert_eq!(f32_to_f16_rne(-1.0), 0xBC00);
        assert_eq!(f32_to_f16_rne(65504.0), 0x7BFF);
        assert_eq!(f32_to_f16_rne(65520.0), 0x7BFF); // the exact tie keeps max finite
        assert_eq!(f32_to_f16_rne(65521.0), 0x7C00);
        assert_eq!(f32_to_f16_rne(1.0e30), 0x7C00);
        assert_eq!(f32_to_f16_rne(0.0), 0x0000);
        assert_eq!(f32_to_f16_rne(-0.0), 0x8000);
        assert_eq!(f32_to_f16_rne(f32::MIN_POSITIVE * 1e-30), 0x0000); // deep underflow
                                                                       // 1.5 units of the smallest subnormal is a tie: rounds to even → 2
        let unit = f16_to_f32(0x0001); // 2^-24
        assert_eq!(f32_to_f16_rne(unit * 1.5), 0x0002);
        assert_eq!(f32_to_f16_rne(unit * 0.75), 0x0001);
        assert_eq!(f32_to_f16_rne(unit), 0x0001);
        assert_eq!(f32_to_f16_rne(f32::NAN), 0x7E00);
        assert_eq!(f32_to_f16_rne(f32::INFINITY), 0x7C00);
        assert_eq!(f16_to_f32(0x3555), 0.33325195f32); // spot value
        assert_eq!(f16_to_f32_bits(0x8000), 0x8000_0000u32); // -0
        assert_eq!(f16_to_f32_bits(0x0001), 0x3380_0000u32); // 2^-24
        assert_eq!(f16_to_f32(0x7BFF), 65504.0);
        assert_eq!(f16_to_f32_bits(0x7C00), 0x7F80_0000);
    }

    #[test]
    fn f16_roundtrip_exhaustive() {
        // every representable non-NaN f16 survives an f32 detour bit-exactly
        for h in 0u16..=0xFFFF {
            if (h & 0x7C00) == 0x7C00 && (h & 0x03FF) != 0 {
                continue; // NaN: payload intentionally canonicalised
            }
            let x = f16_to_f32(h);
            assert_eq!(f32_to_f16_rne(x), h, "h={h:#06x}");
        }
    }

    #[test]
    fn quantize_keeps_leading_bits() {
        let x = 1.0f32 + 2.0 / 8388608.0; // 1 + 2 ulp
        let q = quantize_mantissa(x, 22);
        let d = crate::ulp::f32_ulp(x, q).unwrap();
        assert!(d <= 4, "d={d}");
        // powers of two survive untouched (their significand is already short)
        assert_eq!(quantize_mantissa(4.0, 22), 4.0);
    }

    #[test]
    fn mad_two_step_vs_fused() {
        // the two forms must genuinely differ somewhere in the normal range —
        // searched deterministically instead of hand-picking a fragile case
        use crate::rng::Rng;
        let mut rng = Rng::new(0x1234_5678);
        let normal = |rng: &mut Rng| f32::from_bits(0x3F80_0000 | (rng.next_u64() >> 41) as u32);
        let mut found = 0usize;
        for _ in 0..200_000u64 {
            let a = normal(&mut rng);
            let b = normal(&mut rng);
            let c = normal(&mut rng);
            if mad_two_step(a, b, c).to_bits() != mad_fused(a, b, c).to_bits() {
                found += 1;
            }
        }
        assert!(
            found > 0,
            "the two forms must differ somewhere in this range"
        );
    }

    #[test]
    fn nan_modes_differ() {
        let nan = f32::NAN;
        assert!(min_f32(nan, 1.0, NanoMode::CanonicalPropagate).is_nan());
        assert_eq!(min_f32(nan, 1.0, NanoMode::NonNanWins), 1.0);
        assert!(med3_f32(1.0, nan, 3.0, NanoMode::CanonicalPropagate).is_nan());
        // NaN disappears in the non-NaN-wins median: median of {1, 3}
        let m = med3_f32(1.0, nan, 3.0, NanoMode::NonNanWins);
        assert_eq!(m, median2_impl(1.0, 3.0));
    }

    fn median2_impl(a: f32, b: f32) -> f32 {
        a.min(b)
    }
}
