//! Exact ULP distance between floating-point values, computed with integer keys
//! only: no floating-point arithmetic takes part, so the ruler itself cannot
//! wobble. Divergences in this crate are reported in these units.

/// Monotonic integer key of an `f32`'s bits: negative values are folded so the
/// key order matches numeric order across zero (the classic sign-magnitude map).
///
/// `+0.0` and `-0.0` share key `0`; two NaNs are handled before keying.
pub fn f32_key(bits: u32) -> i64 {
    let sign = (bits >> 31) & 1;
    let magnitude = i64::from(bits & 0x7FFF_FFFF);
    if sign == 0 {
        magnitude
    } else {
        -magnitude
    }
}

/// ULP distance between two `f32` values.
///
/// - `Some(0)` for equal keys: equal values, `+0.0`/`-0.0`, two NaNs, two
///   infinities of one sign.
/// - `None` when exactly one side is NaN — a NaN mismatch, reported separately
///   rather than folded into a distance.
/// - Finite-vs-infinity yields the (huge) distance between their keys, which is
///   what a tolerance check should see.
pub fn f32_ulp(a: f32, b: f32) -> Option<u32> {
    if a.is_nan() || b.is_nan() {
        if a.is_nan() && b.is_nan() {
            return Some(0);
        }
        return None;
    }
    let distance = (f32_key(a.to_bits()) - f32_key(b.to_bits())).abs();
    Some(distance.min(i64::from(u32::MAX)) as u32)
}

/// Monotonic key of an `f16`'s bits, same fold as [`f32_key`].
pub fn f16_key(bits: u16) -> i32 {
    let sign = (bits >> 15) & 1;
    let magnitude = i32::from(bits & 0x7FFF);
    if sign == 0 {
        magnitude
    } else {
        -magnitude
    }
}

/// ULP distance between two `f16` values given as raw bits.
pub fn f16_ulp_bits(a: u16, b: u16) -> Option<u32> {
    let is_nan = |x: u16| (x & 0x7C00) == 0x7C00 && (x & 0x03FF) != 0;
    if is_nan(a) || is_nan(b) {
        if is_nan(a) && is_nan(b) {
            return Some(0);
        }
        return None;
    }
    let distance = (i64::from(f16_key(a)) - i64::from(f16_key(b))).abs();
    Some(distance.min(i64::from(u32::MAX)) as u32)
}

/// How close is close enough. The whole point of this enum: a per-opcode
/// decision made once, in [`crate::precision`], instead of a global vibe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tolerance {
    /// Bit-exact, modulo the NaN-equivalence rule of [`f32_ulp`].
    Exact,
    /// At most `n` units in the last place.
    Ulps(u32),
}

impl Tolerance {
    /// The distance this tolerance accepts, for reporting.
    pub fn allows(&self) -> u32 {
        match self {
            Tolerance::Exact => 0,
            Tolerance::Ulps(n) => *n,
        }
    }
}

/// The verdict of one value pair under one tolerance.
#[derive(Clone, Copy, Debug)]
pub enum Verdict {
    Pass,
    /// `distance`: `None` marks a NaN-on-one-side-only mismatch.
    Fail {
        distance: Option<u32>,
        got_bits: u32,
        want_bits: u32,
    },
}

/// Check one candidate (`got`) against the reference (`want`) under `t`.
pub fn check_f32(got: f32, want: f32, t: Tolerance) -> Verdict {
    match f32_ulp(got, want) {
        Some(d) if d == 0 || (d != 0 && t.allows() >= d) => Verdict::Pass,
        Some(d) => Verdict::Fail {
            distance: Some(d),
            got_bits: got.to_bits(),
            want_bits: want.to_bits(),
        },
        None => Verdict::Fail {
            distance: None,
            got_bits: got.to_bits(),
            want_bits: want.to_bits(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_are_one_ulp() {
        let one = 1.0f32;
        let next = f32::from_bits(one.to_bits() + 1);
        assert_eq!(f32_ulp(one, next), Some(1));
        assert_eq!(f32_ulp(next, one), Some(1));
    }

    #[test]
    fn zeros_and_nans() {
        assert_eq!(f32_ulp(0.0, -0.0), Some(0));
        assert_eq!(f32_ulp(f32::NAN, f32::from_bits(0x7FC0_0001)), Some(0));
        assert!(f32_ulp(f32::NAN, 1.0).is_none());
        assert!(f32_ulp(1.0, f32::NAN).is_none());
    }

    #[test]
    fn sign_crossing_is_huge_but_finite() {
        let d = f32_ulp(1.0, -1.0).unwrap();
        assert!(d > 1 << 30);
    }

    #[test]
    fn tolerance_math() {
        let a = 1.0f32;
        let b = f32::from_bits(a.to_bits() + 3);
        assert!(matches!(
            check_f32(b, a, Tolerance::Exact),
            Verdict::Fail { .. }
        ));
        assert!(matches!(check_f32(b, a, Tolerance::Ulps(3)), Verdict::Pass));
        assert!(matches!(
            check_f32(b, a, Tolerance::Ulps(2)),
            Verdict::Fail { .. }
        ));
    }

    #[test]
    fn f16_keys() {
        assert_eq!(f16_ulp_bits(0x3C00, 0x3C01), Some(1)); // 1.0h vs next
        assert_eq!(f16_ulp_bits(0x0000, 0x8000), Some(0)); // ±0
        assert!(f16_ulp_bits(0x7E00, 0x3C00).is_none()); // NaN vs 1.0
    }
}
