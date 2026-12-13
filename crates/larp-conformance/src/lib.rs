//! `larp-conformance` — the provability layer for FineWine's shader translation.
//!
//! FineWine v0.6.x fixes wrong-rendering shaders *by name*: `crates/larp-shader/src/emit/by_hash/`
//! (per-hash code patches and lowering rules) and `shaders/replace/` (hand-written HLSL). That
//! works for the programs it knows, and says nothing about the ones it has not met yet. This
//! crate is the other half: it *measures* translation semantics against a reference model, so
//! "99.99% shaders" becomes a number instead of a hope.
//!
//! Three instruments, one philosophy — the console ISA is the reference, host policies are the
//! candidates, and the distance between them is counted in ULP:
//!
//! - [`ulp`] — exact unit-in-last-place distance, integer keys only. The ruler.
//! - [`ops`]/[`machine`]/[`precision`] — a reference semantics for the GFX10 ALU subset that
//!   matters most (rounding, fusion, denormals, NaN modes, `ds_swizzle` EXEC awareness — the
//!   exact semantics `by_hash/rules.rs` patches per program today), and the per-opcode
//!   tolerance table that turns "close enough" into a checkable rule.
//! - [`differential`] — the fuzzer: random programs × operand classes × partial wave masks,
//!   reference vs candidate policy, divergence histogram + worst-case repro.
//! - [`corpus`] — remaps what the repo already knows (the 100+ replacement shaders, the
//!   per-hash exceptions) into a machine-readable manifest: every hand-fix becomes a
//!   regression entry the oracle must keep passing.
//! - [`coverage`] — the metric: `verified_within_tolerance / total_unique_shaders`.
//! - [`tier`] — the small-PC half: one `TierProfile` object deriving compile workers, memory
//!   budgets, cache caps and FG provider from the tier classification FineWine already probes,
//!   emitted as the very `LARP_*` knobs the existing binary reads — no code changes required.
//!
//! Everything here is pure `std` and runs on any host, GPU or no GPU: the oracle's reference
//! path is CPU-side by construction. Wiring it against real DXIL output (`LARP_SHADER_SAVE`
//! dumps) is the integration step this crate is built to receive.
//!
//! Honesty notes: the approximation bounds in [`precision`] are model defaults, not hardware
//! captures; every entry says so and carries a calibration TODO. The reference semantics of
//! `v_rcp`/`v_rsq` are a quantized-exact model of the approximation family, to be replaced by
//! one captured hardware trace. The point of the harness is to make that calibration a
//! measurement, not a guess.

pub mod corpus;
pub mod coverage;
pub mod differential;
pub mod machine;
pub mod ops;
pub mod policy;
pub mod precision;
pub mod program;
pub mod rng;
pub mod tier;
pub mod ulp;
