//! The per-opcode tolerance table: what "close enough" means, decided once per
//! instruction instead of per mood. This is the table a v0.7 translator should
//! consult so that strictness is a property of the opcode, not of the GPU the
//! program happened to land on.

use crate::ops::Op;
use crate::ulp::Tolerance;

/// Tolerance for one opcode: the reference and the translation must be this
/// close, or the divergence is a finding.
///
/// The `Ulps` entries are model defaults — the spread of the approximation
/// family — and carry a calibration TODO: replace the number with the bound
/// captured from one hardware run, and the table becomes a contract.
pub fn tolerance_for(op: &Op) -> Tolerance {
    match op {
        // IEEE round-to-nearest on both sides: any distance is a translation bug.
        Op::AddF32 | Op::MulF32 => Tolerance::Exact,
        // V_MAD is two-step in the ISA; only contraction diverges, and that
        // divergence is what this table exists to catch — not excuse.
        Op::MadF32 => Tolerance::Exact,
        // Approximation-family instructions: model default until a hardware
        // capture pins the real bound. 4 ULP safely covers a 22-bit
        // approximation family (2^(24-22) = 4 ULP worst case).
        Op::RcpF32 | Op::RsqF32 => Tolerance::Ulps(4),
        // Exact values; the interesting failures here are NaN-mode mismatches.
        Op::MinF32 | Op::MaxF32 | Op::Med3F32 => Tolerance::Exact,
        // Bit-exact conversions (round-to-nearest-even is deterministic).
        Op::CvtF16Roundtrip => Tolerance::Exact,
        // Cross-lane reads must be EXEC-aware: the whole `swizzle_exec` story.
        Op::Swizzle(_) => Tolerance::Exact,
    }
}

/// Why the tolerance is what it is — printed in reports so a number is never
/// unexplained.
pub fn rationale(op: &Op) -> &'static str {
    match op {
        Op::AddF32 | Op::MulF32 => "IEEE RNE both sides; any divergence is a translation bug",
        Op::MadF32 => "ISA v_mad rounds twice; contraction shows up as distance",
        Op::RcpF32 | Op::RsqF32 => "approximation family (model default; calibrate on hardware)",
        Op::MinF32 | Op::MaxF32 | Op::Med3F32 => "exact; NaN-mode mismatches are the finding",
        Op::CvtF16Roundtrip => "RNE conversion is deterministic; FTZ shows up as distance",
        Op::Swizzle(_) => "ds_swizzle must read inactive lanes as zero (the swizzle_exec rule)",
    }
}
