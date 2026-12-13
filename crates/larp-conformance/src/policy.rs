//! Host-side policy models: what a translated program computes under a given
//! set of translator knobs. One of these is the reference (the console ISA
//! model); the others are candidates the differential harness measures.

/// How `v_rcp_f32` / `v_rsq_f32` came out of the translation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipMode {
    /// Emitted as an exactly-rounded division / square root.
    ExactDiv,
    /// Emitted as the approximation family quantized to `n` significant bits
    /// (the model of a hardware approximation intrinsic).
    ApproxMant(u32),
}

/// NaN behavior of min / max / med3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NanoMode {
    /// ISA model: any NaN operand yields a canonical NaN.
    CanonicalPropagate,
    /// Host min/max chains (`FMax`/`FMin`, the `LARP_HOST_FLOAT=1` shape):
    /// the non-NaN operand wins, and in a median the NaN simply disappears.
    NonNanWins,
}

/// One translation policy, end to end.
#[derive(Clone, Copy, Debug)]
pub struct Policy {
    pub name: &'static str,
    /// `v_mad` contracted into a single-rounding FMA.
    pub fma_contraction: bool,
    /// Denormal inputs and outputs flushed to signed zero.
    pub flush_denormals: bool,
    pub rcp: RecipMode,
    pub rsq: RecipMode,
    pub minmax_nan: NanoMode,
    /// `ds_swizzle_b32` reads inactive source lanes as zero (the ISA's
    /// `thread_valid` rule) instead of the register's raw contents.
    pub swizzle_exec: bool,
}

/// The reference: the console ISA model.
///
/// - `v_mad` is two-step (round the multiply, then round the add);
/// - denormals are preserved;
/// - `v_rcp`/`v_rsq` are approximation-family instructions (modeled at 22
///   significant bits — a default to calibrate against one hardware capture,
///   not a claimed hardware constant);
/// - NaN propagates canonically;
/// - `ds_swizzle` is EXEC-aware.
pub const REFERENCE_ISA: Policy = Policy {
    name: "reference: console ISA model",
    fma_contraction: false,
    flush_denormals: false,
    rcp: RecipMode::ApproxMant(22),
    rsq: RecipMode::ApproxMant(22),
    minmax_nan: NanoMode::CanonicalPropagate,
    swizzle_exec: true,
};

/// Model of the AMD default since v10.0.3: strict DXIL, and the ISA's
/// EXEC-aware `ds_swizzle` for every program — the tree now defaults
/// `swizzle_exec: true` (`by_hash/rules.rs`'s `ISA`), with per-hash entries
/// narrowing it off where a host proved a problem. The one lever the v0.6.4
/// default left off is on in the tree; this policy is what it actually
/// computes now.
///
/// Calibration TODO: which of `ExactDiv`/`ApproxMant` the AMD build actually
/// emits for `v_rcp` is to be read off one `LARP_SHADER_SAVE` DXIL dump.
pub const AMD_STRICT_V10: Policy = Policy {
    name: "amd strict (v10.0.3 tree default, modelled)",
    fma_contraction: false,
    flush_denormals: false,
    rcp: RecipMode::ExactDiv,
    rsq: RecipMode::ExactDiv,
    minmax_nan: NanoMode::CanonicalPropagate,
    swizzle_exec: true,
};

/// Model of FineWine v0.6.4's AMD default: strict DXIL, fast-math flags kept
/// away from the host compiler — kept for what the old `swizzle_exec: false`
/// general lowering cost (the differential shows it: ~22 points of pass rate
/// under the same seed; every NaN mismatch it produced is gone with the flip).
///
/// Calibration TODO: which of `ExactDiv`/`ApproxMant` the AMD build actually
/// emits for `v_rcp` is to be read off one `LARP_SHADER_SAVE` DXIL dump; the
/// `swizzle_exec: false` half is a fact of the v0.6.4 general lowering (only
/// one shipped program got the ISA semantics, via `by_hash/rules.rs`).
pub const AMD_STRICT_V064: Policy = Policy {
    name: "amd strict (v0.6.4 shape, modelled)",
    fma_contraction: false,
    flush_denormals: false,
    rcp: RecipMode::ExactDiv,
    rsq: RecipMode::ExactDiv,
    minmax_nan: NanoMode::CanonicalPropagate,
    swizzle_exec: false,
};

/// Model of `LARP_HOST_FLOAT=1` on NVIDIA: host FMax/FMin/med3/legacy-mul
/// shapes — contraction on, NaN modes host-style.
pub const NVIDIA_HOST_FLOAT: Policy = Policy {
    name: "nvidia host float (LARP_HOST_FLOAT=1, modelled)",
    fma_contraction: true,
    flush_denormals: false,
    rcp: RecipMode::ExactDiv,
    rsq: RecipMode::ExactDiv,
    minmax_nan: NanoMode::NonNanWins,
    swizzle_exec: false,
};

/// The worst case on the menu: every fast-math lever at once. Exists to put
/// an upper bound on what "just enable fast-math" costs in divergence.
pub const FAST_MATH_ALL: Policy = Policy {
    name: "fast-math all levers",
    fma_contraction: true,
    flush_denormals: true,
    rcp: RecipMode::ApproxMant(22),
    rsq: RecipMode::ApproxMant(22),
    minmax_nan: NanoMode::NonNanWins,
    swizzle_exec: false,
};
