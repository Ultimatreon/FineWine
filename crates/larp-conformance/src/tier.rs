//! The tier profile engine: one object that derives the whole small-PC policy
//! from the classification FineWine already probes (`SharedUma`,
//! `Low6GbOrLess`, `Mid8Gb`, `High10Plus`), and emits it as the very `LARP_*`
//! knobs the existing binary reads — so the win lands without touching a line
//! of the layer.
//!
//! Constants traced to the repo's own docs are marked with where they come
//! from; our own conservative defaults are marked as ours; nothing is
//! presented as theirs that is not.

/// GPU vendor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
}

/// The tier classification, as the repo's v0.6.2 capability guard defines it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VramTier {
    SharedUma,
    Low6GbOrLess,
    Mid8Gb,
    High10Plus,
}

impl VramTier {
    pub fn classify(vram_mb: u32, uma: bool) -> VramTier {
        if uma {
            return VramTier::SharedUma;
        }
        if vram_mb <= 6144 {
            VramTier::Low6GbOrLess
        } else if vram_mb <= 8192 {
            VramTier::Mid8Gb
        } else {
            VramTier::High10Plus
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            VramTier::SharedUma => "SharedUma",
            VramTier::Low6GbOrLess => "Low6GbOrLess",
            VramTier::Mid8Gb => "Mid8Gb",
            VramTier::High10Plus => "High10Plus",
        }
    }
}

/// Frame-generation provider chain choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FgProvider {
    /// NVIDIA Streamline DLSS MFG (skipped on non-NVIDIA adapters — v0.6.4).
    DlssMfg,
    /// FSR 4 with the documented FSR 3.1.x fallback.
    Fsr4,
    /// Intel XeSS.
    Xess,
    Native,
}

impl FgProvider {
    pub fn name(&self) -> &'static str {
        match self {
            FgProvider::DlssMfg => "DLSS MFG",
            FgProvider::Fsr4 => "FSR 4 (falls back to 3.1.x)",
            FgProvider::Xess => "XeSS FG",
            FgProvider::Native => "native",
        }
    }
}

/// The whole small-PC policy in one place.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub tier: VramTier,
    pub vendor: Vendor,
    /// Pipeline compile workers (the repo's hard ceiling is 24).
    pub compile_workers: u32,
    /// Hold workers while the title waits on the first pipelines.
    pub hold_workers: u32,
    /// `LARP_UMA_BUDGET_MB`: MiB of RAM the layer may budget on UMA systems.
    pub uma_budget_mb: Option<u32>,
    /// `LARP_PIPELINE_BLOBS_MEMORY_MB`: pipeline blob cache cap.
    pub pipeline_blob_cache_mb: u32,
    /// `LARP_KEPT_MIPS_MB`: mip retention (the repo's documented range is
    /// 192–768 MiB).
    pub kept_mips_mb: u32,
    /// The auto-category VRAM target as a percent (44% is the repo's
    /// documented raise on ≥5.5 GiB cards; below that is our placeholder —
    /// calibrate from a trace).
    pub vram_target_pct: u32,
    pub drs_floor_pct: u32,
    pub driver_cache_trim: bool,
    /// Compile-queue disk spill (proposed future knob; reported, not emitted).
    pub spill_staging_mb: u32,
    pub fg: FgProvider,
    /// 32 or 64; 0 = leave the layer's auto wave selection alone.
    pub host_wave: u32,
}

/// Derive the profile. Every constant's provenance is stated inline.
pub fn profile_for(vram_mb: u32, ram_mb: u32, uma: bool, vendor: Vendor, threads: u32) -> Profile {
    let tier = VramTier::classify(vram_mb, uma);

    // Compile workers.
    // - SharedUma, 15–16 GB RAM, 12+ threads: 6 startup-burst workers — the
    //   repo's documented scaling (v0.6.2), hold workers 4 — the repo's
    //   documented ≤16 GB AMD guard (v0.6.3).
    // - Low6GbOrLess: 2. The repo says "bounded" on 8–12 GB laptops without
    //   publishing a number — 2 is OUR default, not theirs.
    // - Mid8Gb: 4, High10Plus: 8 — ours, under the repo's 24 hard ceiling.
    let (compile, hold) = match tier {
        VramTier::SharedUma => (
            if ram_mb >= 15360 && threads >= 12 {
                6
            } else {
                4
            },
            4,
        ),
        VramTier::Low6GbOrLess => (2, 2),
        VramTier::Mid8Gb => (4, 2),
        VramTier::High10Plus => (8, 4),
    };

    // 7,680 MiB is the repo's documented cap for 16 GB APUs; below that, ours
    // (45% of RAM, conservative under the repo's pagefile-thrashing rationale).
    let uma_budget = if uma {
        if ram_mb >= 15360 {
            Some(7680)
        } else {
            Some(ram_mb * 45 / 100)
        }
    } else {
        None
    };

    // 44% target on ≥5.5 GiB cards: the repo's documented raise. 33% below:
    // ours, a placeholder for their un-raised default.
    let vram_target = if vram_mb >= 5632 { 44 } else { 33 };

    // Mip retention within the repo's documented 192–768 MiB range.
    let kept_mips = match tier {
        VramTier::High10Plus => 768,
        VramTier::Mid8Gb => 384,
        _ => 192,
    };

    // Blob cache caps: ours (the knob `LARP_PIPELINE_BLOBS_MEMORY_MB` exists).
    let blob_cache = match tier {
        VramTier::High10Plus => 4096,
        VramTier::Mid8Gb => 2048,
        _ => 1024,
    };

    // Frame generation by vendor, per the repo's provider chain.
    let fg = match vendor {
        Vendor::Nvidia => FgProvider::DlssMfg,
        Vendor::Amd => FgProvider::Fsr4,
        Vendor::Intel => FgProvider::Xess,
    };

    // v0.6.4: RDNA defaults to Wave32 lowering — emit it; other vendors keep
    // the layer's auto.
    let host_wave = if vendor == Vendor::Amd { 32 } else { 0 };

    Profile {
        tier,
        vendor,
        compile_workers: compile,
        hold_workers: hold,
        uma_budget_mb: uma_budget,
        pipeline_blob_cache_mb: blob_cache,
        kept_mips_mb: kept_mips,
        vram_target_pct: vram_target,
        drs_floor_pct: 50, // ours; the knob exists (LARP_DRS_FLOOR)
        driver_cache_trim: true,
        spill_staging_mb: 512, // proposed; no knob yet
        fg,
        host_wave,
    }
}

impl Profile {
    /// The profile as `LARP_*` environment variables.
    ///
    /// Only knobs whose names are verified in the tree are emitted, and only
    /// ones whose value format is unambiguous from the name (MiB, worker
    /// counts, wave size, boolean trim). Knobs whose value grammar is
    /// unknown (DRS floor, FG provider) are printed as advisories instead of
    /// being guessed at.
    pub fn to_env(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Some(mb) = self.uma_budget_mb {
            out.push(("LARP_UMA_BUDGET_MB".into(), mb.to_string()));
        }
        out.push((
            "LARP_PIPELINE_WORKERS".into(),
            self.compile_workers.to_string(),
        ));
        out.push((
            "LARP_PIPELINE_BLOBS_MEMORY_MB".into(),
            self.pipeline_blob_cache_mb.to_string(),
        ));
        out.push(("LARP_KEPT_MIPS_MB".into(), self.kept_mips_mb.to_string()));
        if self.driver_cache_trim {
            out.push(("LARP_DRIVER_CACHE_TRIM".into(), "1".into()));
        }
        if self.host_wave != 0 {
            out.push(("LARP_HOST_WAVE".into(), self.host_wave.to_string()));
        }
        out
    }

    /// Apply one `LARP_*` variable onto the profile (for round-tripping what
    /// `to_env` emits, and for the launcher to fold user overrides in).
    pub fn apply_env(&mut self, key: &str, value: &str) -> bool {
        let num = || value.parse::<u32>().ok();
        match key {
            "LARP_UMA_BUDGET_MB" => {
                if let Some(n) = num() {
                    self.uma_budget_mb = Some(n);
                    return true;
                }
            }
            "LARP_PIPELINE_WORKERS" => {
                if let Some(n) = num() {
                    self.compile_workers = n.min(24); // the repo's hard ceiling
                    return true;
                }
            }
            "LARP_PIPELINE_BLOBS_MEMORY_MB" => {
                if let Some(n) = num() {
                    self.pipeline_blob_cache_mb = n;
                    return true;
                }
            }
            "LARP_KEPT_MIPS_MB" => {
                if let Some(n) = num() {
                    self.kept_mips_mb = n;
                    return true;
                }
            }
            "LARP_DRIVER_CACHE_TRIM" => {
                self.driver_cache_trim = value.trim() == "1" || value.eq_ignore_ascii_case("true");
                return true;
            }
            "LARP_HOST_WAVE" => match num() {
                Some(32) | Some(64) => {
                    self.host_wave = num().unwrap();
                    return true;
                }
                _ => {}
            },
            _ => {}
        }
        false
    }
}

/// Script flavors for [`Profile::to_env_script`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    PowerShell,
    Cmd,
    Bash,
}

impl Profile {
    pub fn to_env_script(&self, shell: Shell) -> String {
        let advisory = format!(
            "# advisories (value grammar to confirm against larp-hle settings):\n#   vram target {}%, DRS floor {}%, FG {}, spill staging {} MiB (future knob)\n",
            self.vram_target_pct, self.drs_floor_pct, self.fg.name(), self.spill_staging_mb,
        );
        let mut s = String::from(
            "# FineWine tier profile (larp-conformance) — set before launching finewine\n",
        );
        s.push_str(&format!(
            "# tier {} / vendor {:?}\n",
            self.tier.name(),
            self.vendor
        ));
        for (k, v) in self.to_env() {
            match shell {
                Shell::PowerShell => s.push_str(&format!("$env:{k} = \"{v}\"\n")),
                Shell::Cmd => s.push_str(&format!("set {k}={v}\n")),
                Shell::Bash => s.push_str(&format!("export {k}={v}\n")),
            }
        }
        s.push_str(&advisory);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixteen_gb_apu_gets_the_documented_budget() {
        let p = profile_for(1024, 16384, true, Vendor::Amd, 12);
        assert_eq!(p.uma_budget_mb, Some(7680)); // the repo's documented cap
        assert_eq!(p.compile_workers, 6); // the repo's documented burst scale
        assert_eq!(p.hold_workers, 4); // the repo's ≤16 GB AMD guard
        assert_eq!(p.host_wave, 32); // v0.6.4's RDNA default
        assert_eq!(p.fg, FgProvider::Fsr4);
    }

    #[test]
    fn high_tier_card_gets_the_documented_vram_target() {
        let p = profile_for(10240, 32768, false, Vendor::Nvidia, 16);
        assert_eq!(p.vram_target_pct, 44); // documented on ≥5.5 GiB
        assert_eq!(p.kept_mips_mb, 768); // top of the documented range
        assert_eq!(p.fg, FgProvider::DlssMfg);
    }

    #[test]
    fn small_card_is_conservative() {
        let p = profile_for(4096, 8192, false, Vendor::Intel, 8);
        assert_eq!(p.tier, VramTier::Low6GbOrLess);
        assert_eq!(p.compile_workers, 2);
        assert_eq!(p.pipeline_blob_cache_mb, 1024);
        assert_eq!(p.host_wave, 0); // leave the layer's auto alone on non-AMD
    }

    #[test]
    fn env_round_trip() {
        let p = profile_for(8192, 32768, false, Vendor::Amd, 16);
        let mut q = profile_for(6144, 8192, false, Vendor::Intel, 4);
        for (k, v) in p.to_env() {
            assert!(q.apply_env(&k, &v), "knob {k} should apply");
        }
        assert_eq!(q.uma_budget_mb, p.uma_budget_mb);
        assert_eq!(q.compile_workers, p.compile_workers);
        assert_eq!(q.pipeline_blob_cache_mb, p.pipeline_blob_cache_mb);
        assert_eq!(q.kept_mips_mb, p.kept_mips_mb);
        assert_eq!(q.driver_cache_trim, p.driver_cache_trim);
        assert_eq!(q.host_wave, 32);
    }

    #[test]
    fn worker_ceiling_is_respected() {
        let mut p = profile_for(12288, 32768, false, Vendor::Nvidia, 16);
        assert!(p.apply_env("LARP_PIPELINE_WORKERS", "99"));
        assert_eq!(p.compile_workers, 24);
    }
}
