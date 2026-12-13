//! End-to-end smoke: the crate's pieces work together, and the corpus really
//! scans the FineWine checkout this crate lives inside (`../../` from the
//! crate root during `cargo test`).

use larp_conformance::corpus;
use larp_conformance::coverage::{RunSummary, Snapshot};
use larp_conformance::differential::{self, Config};
use larp_conformance::policy::{FAST_MATH_ALL, REFERENCE_ISA};
use larp_conformance::tier::{profile_for, Shell, Vendor};

#[test]
fn snapshot_pipeline_smoke() {
    let cfg = Config {
        cases: 300,
        steps: 6,
        lanes: 32,
        seed: 7,
    };
    let r = differential::run(&REFERENCE_ISA, &FAST_MATH_ALL, &cfg);
    assert!(r.comparisons > 0);
    let snapshot = Snapshot {
        corpus: corpus::Stats::default(),
        runs: vec![RunSummary::from_run(&r)],
        verified_shaders: 0,
    };
    let text = snapshot.render_text();
    assert!(text.contains("shader_conformance = verified_within_tolerance / total_unique_shaders"));
    assert!(text.contains("verified against real translated DXIL: 0/1"));
    let json = snapshot.to_json();
    assert!(json.contains("\"verified_shaders\": 0"));
}

#[test]
fn tier_script_renders() {
    let p = profile_for(6144, 16384, true, Vendor::Amd, 12);
    let ps = p.to_env_script(Shell::PowerShell);
    assert!(ps.contains("$env:LARP_UMA_BUDGET_MB = \"7680\""));
    assert!(ps.contains("$env:LARP_HOST_WAVE = \"32\""));
    let bash = p.to_env_script(Shell::Bash);
    assert!(bash.contains("export LARP_DRIVER_CACHE_TRIM=1"));
}

#[test]
fn corpus_scans_the_real_repo() {
    let repo = std::path::Path::new("../../");
    if !repo.join("shaders").join("replace").exists() {
        eprintln!("repo not visible from this run; skipping");
        return;
    }
    let c = corpus::scan_repo(repo).expect("scan");
    assert!(
        c.stats.replacements > 100,
        "the repo ships 100+ replacements"
    );
    assert!(
        c.stats.by_hash_total >= 40,
        "by_hash tables carry dozens of entries"
    );
    assert!(c.stats.unique_program_keys > 100);
    let json = c.manifest_json();
    assert!(json.contains("\"kind\": \"replacement\""));
    assert!(json.contains("\"kind\": \"lowering_rule\""));
    // the one program with the ISA swizzle semantics shows up keyed as itself
    assert!(json.contains("cdbef7a4c5a6bfb2"));
    assert!(json.contains("\"program\": \"2da4beb386509b77\"")); // CS_AlphTransmissionPrefilterMip
}
