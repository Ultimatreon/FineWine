//! The conformance demo: corpus scan + differential matrix + coverage snapshot.
//!
//! Run from the crate: `cargo run --release --example conformance_demo -- --repo ../../..`
//! (the default repo path is `../../`, i.e. the FineWine checkout this crate
//! lives in). Output lands in `conformance-out/` next to the crate.

use larp_conformance::corpus;
use larp_conformance::coverage::{RunSummary, Snapshot};
use larp_conformance::differential::{self, Config};
use larp_conformance::policy::{
    AMD_STRICT_V064, AMD_STRICT_V10, FAST_MATH_ALL, NVIDIA_HOST_FLOAT, REFERENCE_ISA,
};
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let argv: Vec<String> = env::args().skip(1).collect();
    let mut repo = PathBuf::from("../../");
    let mut out_dir = PathBuf::from("conformance-out");
    let mut cases: u64 = 20_000;
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--repo" if i + 1 < argv.len() => {
                repo = PathBuf::from(&argv[i + 1]);
                i += 2;
            }
            "--out" if i + 1 < argv.len() => {
                out_dir = PathBuf::from(&argv[i + 1]);
                i += 2;
            }
            "--cases" if i + 1 < argv.len() => {
                cases = argv[i + 1].parse().unwrap_or(cases);
                i += 2;
            }
            other => {
                eprintln!("unknown flag: {other}");
                i += 1;
            }
        }
    }

    // 1. Corpus: the repo's own knowledge, remapped to a manifest.
    let corpus = match corpus::scan_repo(&repo) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("corpus scan failed ({e}); running with an empty corpus");
            corpus::Corpus::default()
        }
    };
    println!(
        "corpus: {} replacement shaders, {} disabled, {} by-hash exceptions, {} unique program keys",
        corpus.stats.replacements,
        corpus.stats.disabled,
        corpus.stats.by_hash_total,
        corpus.stats.unique_program_keys,
    );

    // 2. Differential: reference vs every candidate policy, plus a self-run
    //    sanity check that must be spotless.
    let cfg = Config {
        cases,
        steps: 10,
        lanes: 32,
        seed: 0x00C0_FFEE,
    };
    let sanity = differential::run(&REFERENCE_ISA, &REFERENCE_ISA, &cfg);
    assert_eq!(
        sanity.divergent_pairs, 0,
        "reference self-run must be clean"
    );

    // The v10 default first (what the tree computes since the swizzle flip),
    // then the v0.6.4 shape it replaced, then the knobs that cost more.
    let runs: Vec<RunSummary> = [
        &AMD_STRICT_V10,
        &AMD_STRICT_V064,
        &NVIDIA_HOST_FLOAT,
        &FAST_MATH_ALL,
    ]
    .iter()
    .map(|p| {
        let r = differential::run(&REFERENCE_ISA, p, &cfg);
        println!(
            "  policy {:<40} pass {:.4}%  op {:.4}%  worst {} ulp  NaN-mismatch {}",
            r.candidate,
            r.pass_rate(),
            r.op_pass_rate(),
            if r.max_ulp == 0 {
                "-".to_string()
            } else {
                r.max_ulp.to_string()
            },
            r.nan_mismatches,
        );
        RunSummary::from_run(&r)
    })
    .collect();

    // 3. Coverage snapshot — with the honest zero until DXIL wiring lands.
    let snapshot = Snapshot {
        corpus: corpus.stats.clone(),
        runs,
        verified_shaders: 0,
    };

    fs::create_dir_all(&out_dir).expect("create output dir");
    fs::write(out_dir.join("corpus-manifest.json"), corpus.manifest_json())
        .expect("write manifest");
    fs::write(
        out_dir.join("conformance-report.txt"),
        snapshot.render_text(),
    )
    .expect("write report");
    fs::write(out_dir.join("conformance.json"), snapshot.to_json()).expect("write json");

    println!();
    print!("{}", snapshot.render_text());
    println!(
        "written: {}/conformance-report.txt, conformance.json, corpus-manifest.json",
        out_dir.display()
    );
}
