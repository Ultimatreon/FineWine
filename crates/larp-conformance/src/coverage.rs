//! The coverage metric: the whole reason this crate exists.
//!
//! `shader_conformance := verified_within_tolerance / total_unique_shaders`
//!
//! "Verified" means the oracle ran the real translated DXIL for that shader
//! against the reference model and every value pair came in within the
//! per-opcode tolerance. Until the DXIL wiring lands, verified is honestly
//! zero and the number says so — no vibes, no rounding up.

use crate::corpus::Stats;
use crate::differential::Run;

#[derive(Clone, Debug)]
pub struct RunSummary {
    pub candidate: &'static str,
    pub cases: u64,
    pub comparisons: u64,
    pub exact_pairs: u64,
    pub divergent_pairs: u64,
    pub divergent_cases: u64,
    pub nan_mismatches: u64,
    pub max_ulp: u32,
    /// Failing pairs whose op's own computation diverged for its actual
    /// inputs (the root view; see `differential::Run::root_pairs`).
    pub root_pairs: u64,
    /// Failing pairs whose inputs were already divergent but whose op
    /// computed them correctly (the propagation view).
    pub propagated_pairs: u64,
}

impl RunSummary {
    pub fn from_run(r: &Run) -> Self {
        RunSummary {
            candidate: r.candidate,
            cases: r.cases,
            comparisons: r.comparisons,
            exact_pairs: r.exact_pairs,
            divergent_pairs: r.divergent_pairs,
            divergent_cases: r.divergent_cases,
            nan_mismatches: r.nan_mismatches,
            max_ulp: r.max_ulp,
            root_pairs: r.root_pairs,
            propagated_pairs: r.propagated_pairs,
        }
    }

    /// Share of compared pairs within tolerance, in percent — the **trace**
    /// view (upstream divergences charge every op after them).
    pub fn pass_rate(&self) -> f64 {
        if self.comparisons == 0 {
            return 100.0;
        }
        100.0 * (1.0 - self.divergent_pairs as f64 / self.comparisons as f64)
    }

    /// Share of compared pairs whose op computed its own inputs within
    /// tolerance — the **op** view: an upstream root does not charge the
    /// ops after it. This is the number to quote as translation conformance.
    pub fn op_pass_rate(&self) -> f64 {
        if self.comparisons == 0 {
            return 100.0;
        }
        100.0 * (1.0 - self.root_pairs as f64 / self.comparisons as f64)
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub corpus: Stats,
    pub runs: Vec<RunSummary>,
    /// Shaders verified against real translated DXIL: zero until the oracle
    /// is wired to `LARP_SHADER_SAVE` dumps — and the report says exactly that.
    pub verified_shaders: u64,
}

impl Snapshot {
    pub fn conformance_pct(&self) -> f64 {
        let total = self.corpus.unique_program_keys.max(1) as u64;
        100.0 * self.verified_shaders as f64 / total as f64
    }

    pub fn render_text(&self) -> String {
        let mut s = String::new();
        s.push_str("== FineWine conformance snapshot ==\n\n");
        s.push_str(
            "definition: shader_conformance = verified_within_tolerance / total_unique_shaders\n\n",
        );

        s.push_str("-- corpus (what the repo already knows, now machine-readable) --\n");
        s.push_str(&format!(
            "  replacement shaders: {} (+{} supporting files)\n  disabled shaders:    {}\n  by-hash exceptions:  {} across {} tables\n  unique program keys: {}\n\n",
            self.corpus.replacements,
            self.corpus.supporting_files,
            self.corpus.disabled,
            self.corpus.by_hash_total,
            self.corpus.by_hash.len(),
            self.corpus.unique_program_keys,
        ));

        s.push_str("-- differential (reference ISA model vs candidate policies) --\n");
        s.push_str("  policy                       cases      pass      op-pass  root   propagated  worst  NaN-mis\n");
        for r in &self.runs {
            s.push_str(&format!(
                "  {:<28} {:>6} {:>8.3}% {:>8.3}% {:>6} {:>11} {:>5} ulp {:>7}\n",
                r.candidate,
                r.cases,
                r.pass_rate(),
                r.op_pass_rate(),
                r.root_pairs,
                r.propagated_pairs,
                if r.max_ulp == 0 {
                    "-".to_string()
                } else {
                    r.max_ulp.to_string()
                },
                r.nan_mismatches,
            ));
        }
        s.push_str(
            "  (pass = share of compared value pairs within per-opcode tolerance, end to end;\n",
        );
        s.push_str(
            "   op-pass = the same share charging only ops whose own computation diverged\n",
        );
        s.push_str(
            "   for their actual inputs — an upstream root does not bill the ops after it)\n\n",
        );

        s.push_str("-- coverage --\n");
        s.push_str(&format!(
            "  verified against real translated DXIL: {}/{} known program keys ({:.3}%)\n",
            self.verified_shaders,
            self.corpus.unique_program_keys.max(1),
            self.conformance_pct(),
        ));
        s.push_str("  next step: wire the oracle to LARP_SHADER_SAVE DXIL dumps + the differential\n  capture, and this number starts climbing instead of staying at zero.\n");
        s
    }

    /// Hand-rolled JSON (the crate is dependency-free by design).
    pub fn to_json(&self) -> String {
        let mut s = String::from("{\n  \"runs\": [\n");
        for (i, r) in self.runs.iter().enumerate() {
            s.push_str(&format!(
                "    {{\"candidate\": \"{}\", \"cases\": {}, \"comparisons\": {}, \"exact_pairs\": {}, \"divergent_pairs\": {}, \"divergent_cases\": {}, \"nan_mismatches\": {}, \"max_ulp\": {}, \"root_pairs\": {}, \"propagated_pairs\": {}, \"pass_rate_pct\": {:.4}, \"op_pass_rate_pct\": {:.4}}}{}\n",
                r.candidate, r.cases, r.comparisons, r.exact_pairs, r.divergent_pairs, r.divergent_cases, r.nan_mismatches, r.max_ulp, r.root_pairs, r.propagated_pairs, r.pass_rate(), r.op_pass_rate(),
                if i + 1 < self.runs.len() { "," } else { "" },
            ));
        }
        s.push_str("  ],\n");
        s.push_str(&format!(
            "  \"corpus\": {{\"replacements\": {}, \"supporting_files\": {}, \"disabled\": {}, \"by_hash_total\": {}, \"unique_program_keys\": {}}},\n",
            self.corpus.replacements, self.corpus.supporting_files, self.corpus.disabled, self.corpus.by_hash_total, self.corpus.unique_program_keys,
        ));
        s.push_str(&format!(
            "  \"verified_shaders\": {},\n  \"total_unique_shaders\": {},\n  \"conformance_pct\": {:.5}\n}}\n",
            self.verified_shaders, self.corpus.unique_program_keys.max(1), self.conformance_pct(),
        ));
        s
    }
}
