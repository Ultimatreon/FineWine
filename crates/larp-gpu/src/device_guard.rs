//! Cross-vendor GPU/CPU capability probing and hardware-tier classification.
//!
//! Queries D3D12 feature tiers (`OPTIONS1`, `OPTIONS3`, `OPTIONS5`, `OPTIONS6`,
//! `OPTIONS7`, `OPTIONS12`, `ARCHITECTURE1`) and DXGI adapter memory budgets once
//! at device creation so low-VRAM laptops (`<= 6 GiB`), unified-memory APUs
//! (e.g. Radeon 860M / RDNA 3.5), Intel Arc, and discrete desktop/mobile GPUs
//! get consistent, deterministic runtime diagnostics and safe defaults without
//! relying on fragile driver heuristics later.

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{DXGI_ADAPTER_DESC1, IDXGIAdapter3, IDXGIDevice};
use windows::core::Interface;

/// GPU hardware vendor classified from PCI Vendor ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Other(u32),
}

impl Vendor {
    pub(crate) fn from_pci_id(vendor_id: u32) -> Self {
        match vendor_id {
            0x10de => Self::Nvidia,
            0x1002 => Self::Amd,
            0x8086 => Self::Intel,
            other => Self::Other(other),
        }
    }

    pub(crate) fn raw_id(self) -> u32 {
        match self {
            Self::Nvidia => 0x10de,
            Self::Amd => 0x1002,
            Self::Intel => 0x8086,
            Self::Other(id) => id,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Other(_) => "Other",
        }
    }
}

/// Memory capacity tier used to size allocator pools and startup hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VramTier {
    /// Unified memory APU sharing system RAM with the CPU.
    SharedUma,
    /// Discrete card with <= 6 GiB dedicated VRAM (or software fallback).
    Low6GbOrLess,
    /// Discrete card with > 6 GiB and < 10 GiB dedicated VRAM (typical 8 GiB).
    Mid8Gb,
    /// Discrete card with >= 10 GiB dedicated VRAM.
    High10Plus,
}

/// Probed host adapter capabilities cached once for the lifetime of the host.
#[derive(Debug, Clone)]
pub(crate) struct GpuProfile {
    pub adapter_name: String,
    pub vendor: Vendor,
    pub device_id: u32,
    pub umd_version: u64,
    pub dedicated_vram_bytes: u64,
    pub shared_system_bytes: u64,
    pub uma: bool,
    pub cache_coherent_uma: bool,
    pub tile_based_renderer: bool,
    pub tier: VramTier,
    pub wave_lane_min: u32,
    pub wave_lane_max: u32,
    pub raytracing_tier: i32,
    pub vrs_tier: i32,
    pub mesh_shader_tier: i32,
    pub casting_fully_typed_format_supported: bool,
    pub enhanced_barriers_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompatibilityNote {
    pub code: &'static str,
    pub severity: &'static str,
    pub message: String,
}

static PROBED: OnceLock<GpuProfile> = OnceLock::new();

pub(crate) fn classify_vram_tier(dedicated_vram_bytes: u64, uma: bool) -> VramTier {
    const GIB: u64 = 1024 * 1024 * 1024;
    if uma && dedicated_vram_bytes < 4 * GIB {
        return VramTier::SharedUma;
    }
    if dedicated_vram_bytes <= 6 * GIB + (512 << 20) {
        VramTier::Low6GbOrLess
    } else if dedicated_vram_bytes < 10 * GIB {
        VramTier::Mid8Gb
    } else {
        VramTier::High10Plus
    }
}

/// Whether the host executes wave64 natively without halving cross-lane ops.
#[inline]
pub(crate) fn is_wave64_native(wave_lane_max: u32) -> bool {
    wave_lane_max >= 64
}

/// Recommended pooled free-allocator limits `[DIRECT, BUNDLE_UNUSED, COMPUTE]`.
pub(crate) fn recommended_free_allocators(tier: VramTier) -> [usize; 3] {
    match tier {
        VramTier::SharedUma | VramTier::Low6GbOrLess => [12, 6, 6],
        VramTier::Mid8Gb => [16, 8, 8],
        VramTier::High10Plus => [20, 8, 10],
    }
}

/// Recommended burst startup pipeline worker budget from CPU threads, RAM, and VRAM tier.
pub(crate) fn recommended_startup_workers(
    logical_cpus: usize,
    ram_gib: Option<u64>,
    tier: VramTier,
) -> usize {
    let mem_cap = match ram_gib {
        Some(gb) if gb <= 12 => 4,
        Some(gb) if (13..=16).contains(&gb) && logical_cpus >= 12 => 6,
        Some(gb) if gb <= 16 => 4,
        Some(gb) if gb <= 24 => 6,
        Some(gb) if gb <= 32 => 8,
        Some(gb) if gb <= 64 => 16,
        Some(_) => 24,
        None => 6,
    };
    let vram_cap = match tier {
        VramTier::SharedUma => 6,
        VramTier::Low6GbOrLess | VramTier::Mid8Gb | VramTier::High10Plus => 24,
    };
    logical_cpus.clamp(2, 24).min(mem_cap).min(vram_cap).max(2)
}

pub(crate) fn diagnose_compatibility(profile: &GpuProfile) -> Vec<CompatibilityNote> {
    let mut notes = Vec::new();
    if matches!(profile.vendor, Vendor::Other(0x1414)) {
        notes.push(CompatibilityNote {
            code: "warp-software-adapter",
            severity: "warn",
            message: "Microsoft Basic Render Driver (WARP) selected; hardware GPU not active.".to_owned(),
        });
    }
    if profile.raytracing_tier < D3D12_RAYTRACING_TIER_1_0.0 {
        notes.push(CompatibilityNote {
            code: "no-dxr-tier1",
            severity: "warn",
            message: format!(
                "{} lacks D3D12 Raytracing Tier 1.0+ (tier {}): update the GPU driver (an RTX 20+ or \
                 RX 6000+ card reporting tier 0 has a broken, modified, or far too old driver — a \
                 clean reinstall fixes it); without ray tracing the title's ray-traced lighting \
                 will not run (LARP_RT=off keeps it off on purpose).",
                profile.adapter_name, profile.raytracing_tier
            ),
        });
    }
    if !profile.casting_fully_typed_format_supported {
        notes.push(CompatibilityNote {
            code: "no-relaxed-format-casting",
            severity: "info",
            message: "Driver lacks CastingFullyTypedFormatSupported; strict typed resource copies remain enabled.".to_owned(),
        });
    }
    if matches!(profile.tier, VramTier::Low6GbOrLess | VramTier::SharedUma) {
        let label = match profile.tier {
            VramTier::SharedUma => "Unified Memory APU",
            _ => "<= 6 GiB VRAM",
        };
        notes.push(CompatibilityNote {
            code: "compact-memory-tier",
            severity: "info",
            message: format!(
                "{label} profile active ({}, {} MiB dedicated): use Balanced/Performance upscaling and Hardware VRS 1x2/2x2 for headroom.",
                profile.adapter_name,
                profile.dedicated_vram_bytes >> 20,
            ),
        });
    }
    notes
}

fn check_feature<T: Default>(device: &ID3D12Device, feature: D3D12_FEATURE) -> Option<T> {
    let mut data = T::default();
    // SAFETY: `data` matches the D3D12 struct for `feature` and has exact byte size.
    let ok = unsafe {
        device.CheckFeatureSupport(feature, (&raw mut data).cast(), size_of::<T>() as u32)
    }
    .is_ok();
    ok.then_some(data)
}

fn build_profile(
    device: &ID3D12Device,
    desc: Option<&DXGI_ADAPTER_DESC1>,
    umd_version: u64,
) -> GpuProfile {
    let (adapter_name, vendor, device_id, dedicated_vram_bytes, shared_system_bytes) =
        if let Some(d) = desc {
            let name = String::from_utf16_lossy(&d.Description)
                .trim_end_matches('\0')
                .trim()
                .to_owned();
            (
                name,
                Vendor::from_pci_id(d.VendorId),
                d.DeviceId,
                d.DedicatedVideoMemory as u64,
                d.SharedSystemMemory as u64,
            )
        } else {
            ("Unknown D3D12 Adapter".to_owned(), Vendor::Other(0), 0, 0, 0)
        };

    let arch: D3D12_FEATURE_DATA_ARCHITECTURE1 =
        check_feature(device, D3D12_FEATURE_ARCHITECTURE1).unwrap_or_default();
    let o1: D3D12_FEATURE_DATA_D3D12_OPTIONS1 =
        check_feature(device, D3D12_FEATURE_D3D12_OPTIONS1).unwrap_or_default();
    let o3: D3D12_FEATURE_DATA_D3D12_OPTIONS3 =
        check_feature(device, D3D12_FEATURE_D3D12_OPTIONS3).unwrap_or_default();
    let o5: D3D12_FEATURE_DATA_D3D12_OPTIONS5 =
        check_feature(device, D3D12_FEATURE_D3D12_OPTIONS5).unwrap_or_default();
    let o6: D3D12_FEATURE_DATA_D3D12_OPTIONS6 =
        check_feature(device, D3D12_FEATURE_D3D12_OPTIONS6).unwrap_or_default();
    let o7: D3D12_FEATURE_DATA_D3D12_OPTIONS7 =
        check_feature(device, D3D12_FEATURE_D3D12_OPTIONS7).unwrap_or_default();
    let o12: D3D12_FEATURE_DATA_D3D12_OPTIONS12 =
        check_feature(device, D3D12_FEATURE_D3D12_OPTIONS12).unwrap_or_default();

    let uma = arch.UMA.as_bool();
    let cache_coherent_uma = arch.CacheCoherentUMA.as_bool();
    let tile_based_renderer = arch.TileBasedRenderer.as_bool();
    let tier = classify_vram_tier(dedicated_vram_bytes, uma);

    GpuProfile {
        adapter_name,
        vendor,
        device_id,
        umd_version,
        dedicated_vram_bytes,
        shared_system_bytes,
        uma,
        cache_coherent_uma,
        tile_based_renderer,
        tier,
        wave_lane_min: o1.WaveLaneCountMin,
        wave_lane_max: o1.WaveLaneCountMax,
        raytracing_tier: o5.RaytracingTier.0,
        vrs_tier: o6.VariableShadingRateTier.0,
        mesh_shader_tier: o7.MeshShaderTier.0,
        casting_fully_typed_format_supported: o3.CastingFullyTypedFormatSupported.as_bool(),
        enhanced_barriers_supported: o12.EnhancedBarriersSupported.as_bool(),
    }
}

/// Deterministic Windows GPU + UMD driver folder tag so PSO blobs never survive across driver updates.
pub(crate) fn windows_blob_tag(profile: &GpuProfile) -> String {
    format!(
        "blobs-win-{:04x}-{:04x}-{:016x}",
        profile.vendor.raw_id(),
        profile.device_id,
        profile.umd_version
    )
}

/// Probes the selected D3D12 device once, logs compatibility notes, and caches the profile.
pub(crate) fn probe(device: &ID3D12Device, adapter: Option<&IDXGIAdapter3>) -> &'static GpuProfile {
    PROBED.get_or_init(|| {
        // SAFETY: `GetDesc1` and `CheckInterfaceSupport` query metadata from a valid `IDXGIAdapter3`.
        let desc = adapter.and_then(|a| unsafe { a.GetDesc1() }.ok());
        let umd_version = adapter
            .and_then(|a| unsafe { a.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok())
            .unwrap_or(0) as u64;
        let profile = build_profile(device, desc.as_ref(), umd_version);
        let allocs = recommended_free_allocators(profile.tier);
        let logical_cpus = std::thread::available_parallelism().map_or(4, |n| n.get());
        let burst_workers = recommended_startup_workers(logical_cpus, None, profile.tier);
        tracing::info!(
            adapter = %profile.adapter_name,
            vendor = profile.vendor.name(),
            device_id = format_args!("{:#06x}", profile.device_id),
            tier = ?profile.tier,
            dedicated_mb = profile.dedicated_vram_bytes >> 20,
            shared_mb = profile.shared_system_bytes >> 20,
            uma = profile.uma,
            coherent_uma = profile.cache_coherent_uma,
            tbr = profile.tile_based_renderer,
            wave_min = profile.wave_lane_min,
            wave_max = profile.wave_lane_max,
            wave64_native = is_wave64_native(profile.wave_lane_max),
            dxr_tier = profile.raytracing_tier,
            vrs_tier = profile.vrs_tier,
            mesh_tier = profile.mesh_shader_tier,
            cast_fully_typed = profile.casting_fully_typed_format_supported,
            enhanced_barriers = profile.enhanced_barriers_supported,
            recommended_alloc_pool = ?allocs,
            recommended_burst_workers = burst_workers,
            "device guard: capability profile"
        );
        for note in diagnose_compatibility(&profile) {
            match note.severity {
                "warn" => tracing::warn!(code = note.code, "device guard: {}", note.message),
                _ => tracing::info!(code = note.code, "device guard: {}", note.message),
            }
        }
        profile
    })
}

#[allow(dead_code)]
pub(crate) fn current() -> Option<&'static GpuProfile> {
    PROBED.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_profile(
        name: &str,
        vendor: Vendor,
        vram_mb: u64,
        uma: bool,
        rt_tier: i32,
        vrs_tier: i32,
    ) -> GpuProfile {
        let dedicated_vram_bytes = vram_mb << 20;
        GpuProfile {
            adapter_name: name.to_owned(),
            vendor,
            device_id: 0,
            umd_version: 0x0020_0000_0001_0000,
            dedicated_vram_bytes,
            shared_system_bytes: 8192 << 20,
            uma,
            cache_coherent_uma: uma,
            tile_based_renderer: false,
            tier: classify_vram_tier(dedicated_vram_bytes, uma),
            wave_lane_min: if matches!(vendor, Vendor::Amd) { 32 } else { 32 },
            wave_lane_max: if matches!(vendor, Vendor::Amd) { 64 } else { 32 },
            raytracing_tier: rt_tier,
            vrs_tier,
            mesh_shader_tier: 10,
            casting_fully_typed_format_supported: true,
            enhanced_barriers_supported: true,
        }
    }

    #[test]
    fn pci_vendor_classification() {
        assert_eq!(Vendor::from_pci_id(0x10de), Vendor::Nvidia);
        assert_eq!(Vendor::from_pci_id(0x1002), Vendor::Amd);
        assert_eq!(Vendor::from_pci_id(0x8086), Vendor::Intel);
        assert_eq!(Vendor::from_pci_id(0x1414), Vendor::Other(0x1414));
    }

    #[test]
    fn vram_tier_classification_covers_mobile_and_uma() {
        const MIB: u64 = 1024 * 1024;
        // Radeon 860M with 512 MiB UMA carve-out
        assert_eq!(classify_vram_tier(512 * MIB, true), VramTier::SharedUma);
        // Discrete 6 GiB laptop (e.g. RTX 3060/4050/5050 mobile)
        assert_eq!(classify_vram_tier(5980 * MIB, false), VramTier::Low6GbOrLess);
        // Discrete 8 GiB laptop/desktop
        assert_eq!(classify_vram_tier(8000 * MIB, false), VramTier::Mid8Gb);
        // Discrete 12+ GiB desktop
        assert_eq!(classify_vram_tier(12288 * MIB, false), VramTier::High10Plus);
    }

    #[test]
    fn startup_workers_and_allocators_scale_safely() {
        assert_eq!(recommended_startup_workers(16, Some(15), VramTier::SharedUma), 6);
        assert_eq!(recommended_startup_workers(16, Some(32), VramTier::High10Plus), 8);
        assert_eq!(recommended_startup_workers(8, Some(8), VramTier::Low6GbOrLess), 4);
        assert_eq!(recommended_free_allocators(VramTier::SharedUma), [12, 6, 6]);
        assert_eq!(recommended_free_allocators(VramTier::High10Plus), [20, 8, 10]);
        assert!(is_wave64_native(64));
        assert!(!is_wave64_native(32));
    }

    #[test]
    fn diagnostics_surface_compact_tier_and_missing_dxr() {
        let radeon_860m = sample_profile("AMD Radeon 860M", Vendor::Amd, 512, true, 11, 2);
        let notes_amd = diagnose_compatibility(&radeon_860m);
        assert!(notes_amd.iter().any(|n| n.code == "compact-memory-tier"));
        assert!(!notes_amd.iter().any(|n| n.code == "no-dxr-tier1"));

        let legacy = sample_profile("Legacy GPU", Vendor::Nvidia, 4096, false, 0, 0);
        let notes_legacy = diagnose_compatibility(&legacy);
        assert!(notes_legacy.iter().any(|n| n.code == "no-dxr-tier1"));
        assert!(notes_legacy.iter().any(|n| n.code == "compact-memory-tier"));

        let warp = sample_profile("Microsoft Basic Render Driver", Vendor::Other(0x1414), 0, true, 0, 0);
        let notes_warp = diagnose_compatibility(&warp);
        assert!(notes_warp.iter().any(|n| n.code == "warp-software-adapter"));
    }
}
