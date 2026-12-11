# FineWine

Windows x64 **Xbox Series compatibility layer** that runs Xbox Series titles (`x86-64-v3`) natively on Windows Direct3D 12 without CPU emulation.

Forked from [`larp`](https://github.com/larpcity/larp) and [VODKA](https://github.com/skuza-oss/vodka) (GPL-3.0-or-later) with extended GPU/APU memory management, Ryzen hybrid core scheduling, multi-vendor upscaling/frame generation, D3D12 Tier-1 VRS, layered shader paths, and high-refresh pacing.

**No copyrighted game files, executables, assets, or proprietary SDK binaries are included in this repository or its releases.** Supply your own copy of a compatible Xbox Series title. Replacement HLSL shaders are original implementations documented in [`shaders/replace/README.md`](shaders/replace/README.md).

## Architecture & Extended Features

- **Native Console CPU & Thread Mapping (`larp-hle` + `larp-core`):** Xbox Series titles execute native `x86-64-v3` instructions directly on the host CPU (matching the console's Zen 2 ISA extensions without binary translation). `placement.rs` maps console logical processors (`0..13`) onto the lowest-latency L3/CCX domain, while `larp_core::cpusets` uses `GetSystemCpuSetInformation` + `SetThreadSelectedCpuSets` to keep render/submission/translator threads on performance cores (Zen 5 / P-cores) and DirectStorage decompression + background pipeline compiles on efficiency/dense cores (Zen 5c / E-cores).
- **AMD Native & APU Unified Memory Support (`LARP_AMD_MODE`, `LARP_APU_MODE`):** Auto-detects `PCI\VEN_1002` and `D3D12_FEATURE_ARCHITECTURE` (`UMA` / `CacheCoherentUMA`), skips NVAPI/Streamline/NGX initialization on non-NVIDIA hardware, combines `LOCAL` + `NON_LOCAL` DXGI budgets, caps shared-memory 16 GB APUs to `7,680 MiB` via `GlobalMemoryStatusEx` (`LARP_UMA_BUDGET_MB`) to prevent pagefile thrashing, and bypasses duplicate host RAM mirrors (`LARP_UMA_MIRROR=1` to restore).
- **Shader & Pipeline Compiler (`larp-shader` + `pipeline/` + `.fwpk` Packs):** Translates AMD GFX10/GCN console shaders to validated SM 6.6 DXIL with `warm-manifest-v1.bin` pipeline blob caching, commit/physical-RAM throttling (`< 2 GiB` guard), startup burst worker scaling (6 workers on 15–16 GB 12T+ PCs), panic-isolated DXIL translation/workers, serialized `E_OUTOFMEMORY` PSO retry, SV_Position-invariant `fast_fp` / `rsqrt` / constant wave-predicate folding, portable `.fwpk` shader & pipeline-list packs (`finewine pack export/import/merge`), semicolon-layered `LARP_SHADER_REPLACE` directories (`custom;bundled`), and opt-in NVIDIA `LARP_HOST_FLOAT=1` (`FMax`/`FMin`/`med3`/legacy mul).
- **Hardware D3D12 VRS, DRS Governor & Driver Cache Trimming (`LARP_HOST_VRS`, `LARP_DRS`, `LARP_MAX_ANISO`):** Injects `ID3D12GraphicsCommandList5::RSSetShadingRate` (`adaptive`, `auto`, `1x2`, `2x1`, `2x2`) on depth/multi-RT passes while forcing `1×1` on single-RT UI passes, closed-loop Dynamic Resolution Scaling (`LARP_DRS`, `LARP_DRS_FLOOR`) with cooldown hysteresis across discrete upscaler tiers, sampler anisotropy clamping (`auto` → `4×` on `CacheCoherentUMA`), and NVIDIA/AMD/Intel working-set driver shader-cache trimming (`LARP_DRIVER_CACHE_TRIM`) with UMA free-RAM pressure wakes.
- **Upscaling & Frame Generation (`DLSS`, `AMD FSR 3.1/4`, `Intel XeSS 3.0.2`):** Supports automatic FSR 4 → FSR 3.1.x provider fallback (`ffxOverrideVersion`, `LARP_FSR_VERSION`), `LARP_FSR_FG_ASYNC=1`, automatic `LARP_MIP_BIAS=auto-soft` (FSR/XeSS) / `auto` (DLSS), NVIDIA Streamline DLSS MFG (2×–4×), AMD FSR FG (2×), and Intel XeSS FG (2× NVIDIA/AMD, 2×–4× Intel Arc). *(Note: vendor SDKs cap generated output at 2× on FSR and up to 4× on DLSS MFG / Intel Arc XeSS.)*
- **VRAM Streaming & Low-Latency Pacing:** Raises `auto_category_target` on `>= 5.5 GiB` GPUs to `44%` with `192–768 MiB` mip retention under the `93.75%` WDDM safety ceiling; supports `20–240 FPS` / `Uncapped` frame caps, waitable swapchains (`LARP_MAX_FRAME_LATENCY`), and high-priority graphics/compute queues (`LARP_QUEUE_PRIORITY`).

## Requirements

- Windows 10 or 11 x64 and an `x86-64-v3` CPU (AVX2/BMI2/FMA3).
- Direct3D 12 GPU with Shader Model 6.6, Resource Binding Tier 3, 32-lane waves, and DXR (NVIDIA RTX 20+, AMD RX 6000+ / RDNA 2+ / Radeon 860M, or Intel Arc).
- Microsoft Direct3D 12 Agility SDK 1.620.2 plus optional verified runtimes (`DLSS`, `FSR`, `XeSS`, `Streamline`, `MFG-Unlocker`, `SDL3`) installed via the **Runtimes** tab or `scripts/get-runtimes.ps1`.

## Quick Start

1. Download the release archive and `SHA256SUMS.txt` from [Releases](https://github.com/Ultimatreon/FineWine/releases) and extract to a writable folder outside the game directory.
2. Run `finewine-launcher.exe` (keeping it beside `finewine.exe`), point it to your Xbox Series title folder, install the runtimes matching your GPU, import a `.fwpk` cache pack or run **Prepare Shaders** before first launch, or select a performance profile and press **Play**.

CLI usage:

```powershell
.\scripts\get-runtimes.ps1 -Components D3D12,FSR,SDL3
$env:LARP_FSR_PATH = Join-Path $PWD.Path 'fsr'
.\finewine.exe prepare-shaders 'F:\Games\Xbox Series Title' --pipelines
.\finewine.exe pack export 'F:\finewine-shaders.fwpk'
.\finewine.exe run 'F:\Games\Xbox Series Title\game_scarlett_master.exe' --execute --console series-s
```

## Build from Source

Requires Rust (`1.88+`, tested on `1.98.1`), Visual Studio Build Tools (C++ x64), Windows SDK (`dxc.exe`), Node.js, and `pnpm`.

```powershell
.\scripts\build-release.ps1 -TargetDir D:\finewine-target
```

Supports `-PgoGenerate` and `-PgoUse <merged.profdata>` for PGO builds.

## License & Credits

Licensed under **GPL-3.0-or-later** ([LICENSE](LICENSE)). Derived from upstream open-source Xbox Series compatibility projects:

- **[larp](https://github.com/larpcity/larp)** (`larpcity/larp`, `CNF` build) & **[VODKA](https://github.com/skuza-oss/vodka)** (`skuza` & contributors)
- **[VIctory](https://github.com/Marvisak/VIctory)** (Marvisak & contributors)
- **[XCL](https://github.com/ivall/xcl)** (ivall & contributors)
- **[Darner](https://git.gtahub.st/TrustNo1/Darner)** (TrustNo1 & contributors)
- **[Community Enhanced larp](https://github.com/gamingwithhomie/larp)**
- **[VI-Ultrawide](https://github.com/outcome/VI-Ultrawide)** (outcome)
- **[OceanDrive](https://oceanport.site/SpaYco/OceanDrive)** (SpaYco), **GIMZZY**, **DropItLikeItsHot**, **MiniXS**, **Boxon**, and **[Universal MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker)**
