//! `larp-tiers`: print the small-PC policy for a machine and emit it as the
//! `LARP_*` script FineWine's existing binary understands — the robust-pipeline
//! half of the conformance crate, usable today with zero changes to the layer.
//!
//! Example:
//!   larp-tiers --vram-mb 6144 --ram-mb 16384 --discrete --vendor amd --threads 12 --shell ps

use larp_conformance::tier::{profile_for, Shell, Vendor};
use std::env;

struct Args {
    vram_mb: u32,
    ram_mb: u32,
    uma: bool,
    vendor: Vendor,
    threads: u32,
    shell: Shell,
}

impl Default for Args {
    fn default() -> Self {
        Args {
            vram_mb: 6144,
            ram_mb: 16384,
            uma: false,
            vendor: Vendor::Amd,
            threads: 8,
            shell: Shell::PowerShell,
        }
    }
}

fn main() {
    let argv: Vec<String> = env::args().skip(1).collect();
    let mut args = Args::default();
    let mut i = 0;
    while i < argv.len() {
        let flag = argv[i].as_str();
        let value = argv.get(i + 1);
        let mut consumed_value = false;
        match flag {
            "--vram-mb" => {
                if let Some(v) = value {
                    if let Ok(n) = v.parse() {
                        args.vram_mb = n;
                        consumed_value = true;
                    }
                }
            }
            "--ram-mb" => {
                if let Some(v) = value {
                    if let Ok(n) = v.parse() {
                        args.ram_mb = n;
                        consumed_value = true;
                    }
                }
            }
            "--threads" => {
                if let Some(v) = value {
                    if let Ok(n) = v.parse() {
                        args.threads = n;
                        consumed_value = true;
                    }
                }
            }
            "--uma" => args.uma = true,
            "--discrete" => args.uma = false,
            "--vendor" => {
                if let Some(v) = value {
                    args.vendor = match v.as_str() {
                        "nvidia" | "nv" => Vendor::Nvidia,
                        "intel" => Vendor::Intel,
                        _ => Vendor::Amd,
                    };
                    consumed_value = true;
                }
            }
            "--shell" => {
                if let Some(v) = value {
                    args.shell = match v.as_str() {
                        "cmd" | "bat" => Shell::Cmd,
                        "bash" | "sh" => Shell::Bash,
                        _ => Shell::PowerShell,
                    };
                    consumed_value = true;
                }
            }
            other => {
                eprintln!("unknown flag: {other}");
                eprintln!(
                    "usage: larp-tiers [--vram-mb N] [--ram-mb N] [--uma|--discrete] \
                     [--vendor amd|nvidia|intel] [--threads N] [--shell ps|cmd|bash]"
                );
                std::process::exit(2);
            }
        }
        i += if consumed_value { 2 } else { 1 };
    }

    let p = profile_for(args.vram_mb, args.ram_mb, args.uma, args.vendor, args.threads);
    println!("FineWine tier profile (larp-conformance)");
    println!("  tier:                {}", p.tier.name());
    println!("  vendor:              {:?}", p.vendor);
    println!("  compile workers:     {} (24 hard ceiling)", p.compile_workers);
    println!("  hold workers:        {}", p.hold_workers);
    println!(
        "  UMA budget:          {}",
        p.uma_budget_mb.map(|m| format!("{m} MiB")).unwrap_or_else(|| "n/a (discrete)".into())
    );
    println!("  pipeline blob cache: {} MiB", p.pipeline_blob_cache_mb);
    println!("  kept mips:           {} MiB", p.kept_mips_mb);
    println!("  VRAM target:         {}%", p.vram_target_pct);
    println!("  DRS floor:           {}% (advisory)", p.drs_floor_pct);
    println!("  driver cache trim:   {}", p.driver_cache_trim);
    println!("  disk spill staging:  {} MiB (proposed knob)", p.spill_staging_mb);
    println!("  frame generation:    {}", p.fg.name());
    println!("  host wave:            {}", if p.host_wave == 0 { "auto (layer decides)".to_string() } else { p.host_wave.to_string() });
    println!();
    print!("{}", p.to_env_script(args.shell));
}
