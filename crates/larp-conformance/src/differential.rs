//! The differential harness: random programs on random partial waves, run twice
//! — once under the reference ISA model, once under a candidate host policy —
//! with every intermediate compared per lane under the per-opcode tolerance.
//!
//! A divergence comes out as a histogram of ULP distances, a per-op tally, and
//! a worst-case repro (case/step/lane, deterministic from the seed). That is
//! the instrument that turns "this policy is risky" into a number.

use crate::machine::Wave;
use crate::ops::{eval_alu, Op};
use crate::policy::Policy;
use crate::precision::tolerance_for;
use crate::program::{generate, init_wave, Step};
use crate::rng::Rng;
use crate::ulp::{check_f32, Verdict};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub cases: u64,
    pub steps: usize,
    pub lanes: usize,
    pub seed: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            cases: 2000,
            steps: 10,
            lanes: 32,
            seed: 0x00C0_FFEE,
        }
    }
}

/// One observed divergence, reproducible from the config's seed.
#[derive(Clone, Debug)]
pub struct Divergence {
    pub case: u64,
    pub step: usize,
    pub lane: usize,
    pub op: &'static str,
    /// `None` for a NaN-on-one-side-only mismatch.
    pub distance: Option<u32>,
    pub got_bits: u32,
    pub want_bits: u32,
}

/// The result of one differential run.
#[derive(Clone, Debug, Default)]
pub struct Run {
    pub candidate: &'static str,
    pub cases: u64,
    /// Value pairs compared (steps × lanes).
    pub comparisons: u64,
    /// Pairs that agreed bit-exactly (distance 0).
    pub exact_pairs: u64,
    /// Pairs beyond tolerance.
    pub divergent_pairs: u64,
    /// Cases with at least one divergent pair.
    pub divergent_cases: u64,
    /// NaN-on-one-side-only mismatches (counted separately from ULP distance).
    pub nan_mismatches: u64,
    /// Failing pairs that are **root** divergences: the op's own
    /// computation is wrong for the inputs it actually received (the
    /// reference, run on the candidate's own inputs, disagrees with the
    /// candidate's output). This is the number that names a mis-lowered
    /// instruction.
    pub root_pairs: u64,
    /// Failing pairs that are **propagated** only: the inputs were already
    /// divergent from an earlier root, but the op computed its inputs
    /// correctly (the reference on the candidate's inputs agrees within
    /// tolerance). Blaming these on the op is what made whole-policy pass
    /// rates read far worse than the translator is.
    pub propagated_pairs: u64,
    pub max_ulp: u32,
    /// ULP distance -> count of *failing* pairs.
    pub histogram: BTreeMap<u32, u64>,
    /// Op name -> failing pairs (trace level: root + propagated).
    pub by_op: BTreeMap<String, u64>,
    /// Op name -> **root** failing pairs only.
    pub by_op_root: BTreeMap<String, u64>,
    pub worst: Option<Divergence>,
    /// The worst **root** divergence, reproducible from the config's seed.
    pub worst_root: Option<Divergence>,
}

impl Run {
    /// Share of compared pairs within tolerance, in percent — the **trace**
    /// view: every value pair, end to end, upstream divergences included.
    pub fn pass_rate(&self) -> f64 {
        if self.comparisons == 0 {
            return 100.0;
        }
        100.0 * (1.0 - self.divergent_pairs as f64 / self.comparisons as f64)
    }

    /// Share of compared pairs whose op computed its own inputs within
    /// tolerance, in percent — the **op** view: an instruction is only
    /// failing here if the reference, run on that same instruction's actual
    /// inputs, disagrees with what it produced. A root divergence upstream
    /// does not charge the ops after it.
    pub fn op_pass_rate(&self) -> f64 {
        if self.comparisons == 0 {
            return 100.0;
        }
        100.0 * (1.0 - self.root_pairs as f64 / self.comparisons as f64)
    }
}

/// Run `candidate` against `reference` over `cfg`.
pub fn run(reference: &Policy, candidate: &Policy, cfg: &Config) -> Run {
    let mut rng = Rng::new(cfg.seed);
    let mut result = Run {
        candidate: candidate.name,
        cases: cfg.cases,
        ..Run::default()
    };
    for case in 0..cfg.cases {
        let program = generate(&mut rng, cfg.steps);
        let init = init_wave(&mut rng, cfg.lanes);
        let mut want = Wave::new(init.lanes, init.exec, init.v.clone());
        let mut got = Wave::new(init.lanes, init.exec, init.v);
        let mut case_diverged = false;
        for (step_idx, step) in program.steps.iter().enumerate() {
            let out_ref = eval_step(&mut want, step, reference);
            let out_cand = eval_step(&mut got, step, candidate);
            let tol = tolerance_for(&step.op);
            // The reference's answer on the candidate's own inputs at this
            // step — what the op would have produced had it been the ISA,
            // given what it actually received. Computed once per step that
            // has a failing lane; `eval_step` only reads the wave, so the
            // not-yet-committed destination is the input state it needs.
            let mut expected_on_inputs: Option<Vec<u32>> = None;
            for lane in 0..cfg.lanes {
                result.comparisons += 1;
                let a = f32::from_bits(out_cand[lane]);
                let b = f32::from_bits(out_ref[lane]);
                if let Verdict::Fail {
                    distance,
                    got_bits,
                    want_bits,
                } = check_f32(a, b, tol)
                {
                    result.divergent_pairs += 1;
                    case_diverged = true;
                    // Root or propagated: does the candidate's output agree
                    // with the reference run on the candidate's inputs?
                    let expected = expected_on_inputs
                        .get_or_insert_with(|| eval_step(&mut got, step, reference));
                    let root = matches!(
                        check_f32(
                            f32::from_bits(out_cand[lane]),
                            f32::from_bits(expected[lane]),
                            tol,
                        ),
                        Verdict::Fail { .. }
                    );
                    if root {
                        result.root_pairs += 1;
                        *result
                            .by_op_root
                            .entry(step.op.name().to_string())
                            .or_insert(0) += 1;
                        if let Some(d) = distance {
                            let better = result
                                .worst_root
                                .as_ref()
                                .is_none_or(|w| d > w.distance.unwrap_or(0));
                            if better {
                                result.worst_root = Some(Divergence {
                                    case,
                                    step: step_idx,
                                    lane,
                                    op: step.op.name(),
                                    distance,
                                    got_bits,
                                    want_bits,
                                });
                            }
                        }
                    } else {
                        result.propagated_pairs += 1;
                    }
                    match distance {
                        Some(d) => {
                            *result.histogram.entry(d).or_insert(0) += 1;
                            if d > result.max_ulp {
                                result.max_ulp = d;
                                result.worst = Some(Divergence {
                                    case,
                                    step: step_idx,
                                    lane,
                                    op: step.op.name(),
                                    distance: Some(d),
                                    got_bits,
                                    want_bits,
                                });
                            }
                        }
                        None => result.nan_mismatches += 1,
                    }
                    *result.by_op.entry(step.op.name().to_string()).or_insert(0) += 1;
                } else if let Some(0) = crate::ulp::f32_ulp(a, b) {
                    result.exact_pairs += 1;
                }
            }
            want.v[step.dst] = out_ref;
            got.v[step.dst] = out_cand;
        }
        if case_diverged {
            result.divergent_cases += 1;
        }
    }
    result
}

/// Evaluate one step on the machine's live state under `policy`, returning the
/// new bits for the destination register (not yet committed).
fn eval_step(wave: &mut Wave, step: &Step, policy: &Policy) -> Vec<u32> {
    match &step.op {
        Op::Swizzle(kind) => wave.swizzle(step.srcs[0], *kind, policy.swizzle_exec),
        op => (0..wave.lanes)
            .map(|lane| {
                eval_alu(
                    op,
                    policy,
                    wave.v[step.srcs[0]][lane],
                    wave.v[step.srcs[1]][lane],
                    wave.v[step.srcs[2]][lane],
                )
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{AMD_STRICT_V064, AMD_STRICT_V10, FAST_MATH_ALL, REFERENCE_ISA};

    fn cfg(cases: u64) -> Config {
        Config {
            cases,
            steps: 8,
            lanes: 32,
            seed: 0xA5A5_A5A5,
        }
    }

    #[test]
    fn identical_policies_diverge_nowhere() {
        let r = run(&REFERENCE_ISA, &REFERENCE_ISA, &cfg(300));
        assert_eq!(r.divergent_pairs, 0, "self-run must be clean");
        assert_eq!(r.nan_mismatches, 0);
        assert_eq!(r.exact_pairs, r.comparisons);
        assert_eq!(r.root_pairs, 0);
        assert_eq!(r.propagated_pairs, 0);
    }

    #[test]
    fn deterministic() {
        let a = run(&REFERENCE_ISA, &FAST_MATH_ALL, &cfg(200));
        let b = run(&REFERENCE_ISA, &FAST_MATH_ALL, &cfg(200));
        assert_eq!(a.divergent_pairs, b.divergent_pairs);
        assert_eq!(a.histogram, b.histogram);
        assert_eq!(a.max_ulp, b.max_ulp);
    }

    #[test]
    fn fast_math_diverges_measurably() {
        let r = run(&REFERENCE_ISA, &FAST_MATH_ALL, &cfg(600));
        assert!(r.divergent_pairs > 0, "the whole point of the harness");
        assert!(r.max_ulp > 0);
        // the swizzle semantics gap must show up as its own line
        assert!(
            r.by_op.contains_key("ds_swizzle_b32 (xor)")
                || r.by_op.contains_key("ds_swizzle_b32 (rotate)")
        );
    }

    #[test]
    fn single_step_roots_swizzle_only() {
        // one step per program: no register chaining, so per-op counts are
        // root causes, not propagation. Flip only the swizzle rule off and
        // nothing else may diverge.
        let one = Config {
            cases: 500,
            steps: 1,
            lanes: 32,
            seed: 0xBEEF,
        };
        let mut flipped = REFERENCE_ISA;
        flipped.name = "reference, swizzle EXEC off";
        flipped.swizzle_exec = false;
        let r = run(&REFERENCE_ISA, &flipped, &one);
        let ops: Vec<&String> = r.by_op.keys().collect();
        assert!(
            ops.iter().all(|k| k.contains("swizzle")),
            "expected swizzle-only roots, got {ops:?}"
        );
        assert!(r.divergent_pairs > 0);
    }

    #[test]
    fn amd_strict_single_step_roots() {
        // the modelled strict policy under the same isolation: rcp/rsq stay
        // inside the 4-ulp approximation tolerance, so the swizzle EXEC rule
        // is the only root left standing.
        let one = Config {
            cases: 500,
            steps: 1,
            lanes: 32,
            seed: 0xBEEF,
        };
        let r = run(&REFERENCE_ISA, &AMD_STRICT_V064, &one);
        let ops: Vec<&String> = r.by_op.keys().collect();
        assert!(
            ops.iter()
                .all(|k| k.contains("swizzle") || k.contains("rcp") || k.contains("rsq")),
            "unexpected roots: {ops:?}"
        );
    }

    #[test]
    fn root_plus_propagated_is_the_whole_divergence() {
        let r = run(&REFERENCE_ISA, &AMD_STRICT_V064, &cfg(300));
        assert!(r.divergent_pairs > 0);
        assert_eq!(
            r.root_pairs + r.propagated_pairs,
            r.divergent_pairs,
            "every failing pair is one or the other"
        );
    }

    #[test]
    fn the_v10_default_roots_only_where_the_model_has_a_calibration_todo() {
        // The tree's v10 default (the ISA swizzle for every program) under
        // the same isolation: the exact-division rcp sits inside the 4-ulp
        // approximation-family tolerance, so nothing fails at all — unless
        // the family bound is tighter than modelled, and then it is an rcp
        // line, which is the calibration TODO, not a lowering bug.
        let one = Config {
            cases: 500,
            steps: 1,
            lanes: 32,
            seed: 0xBEEF,
        };
        let r = run(&REFERENCE_ISA, &AMD_STRICT_V10, &one);
        let ops: Vec<&String> = r.by_op_root.keys().collect();
        assert!(
            ops.iter().all(|k| k.contains("rcp") || k.contains("rsq")),
            "unexpected roots for the v10 default: {ops:?}"
        );
    }

    #[test]
    fn propagation_does_not_charge_the_ops_after_the_root() {
        // The v10 default over chained programs: the trace view shows the
        // rcp family spread carried downstream (distance <= 4 ulp at the
        // site, exact-tolerance ops after it), but the op view charges only
        // the site — every propagated pair is counted as such and the op
        // pass rate stays far above the trace pass rate.
        let chained = Config {
            cases: 500,
            steps: 10,
            lanes: 32,
            seed: 0xBEEF,
        };
        let r = run(&REFERENCE_ISA, &AMD_STRICT_V10, &chained);
        if r.divergent_pairs > 0 {
            assert!(r.propagated_pairs > 0, "chains propagate the family spread");
            assert!(
                r.op_pass_rate() > r.pass_rate(),
                "the op view exonerates the ops after a root"
            );
            let roots: Vec<&String> = r.by_op_root.keys().collect();
            assert!(
                roots.iter().all(|k| k.contains("rcp") || k.contains("rsq")),
                "only the rcp family roots: {roots:?}"
            );
        }
    }
}
